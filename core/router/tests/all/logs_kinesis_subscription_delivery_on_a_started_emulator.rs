// SPDX-License-Identifier: CC0-1.0

//! A CloudWatch Logs subscription filter with a Kinesis data stream destination, driven against
//! the emulator a client STARTS — the built binary, on its own port, with request authentication
//! on, over TLS with SigV4-signed calls — rather than against a router assembled inside the test
//! process.
//!
//! RULE: real-time delivery of ingested events is outside the subset of features a log group
//! class other than Standard supports ("the `Standard` log class supports all CloudWatch Logs
//! features", `CreateLogGroup$logGroupClass`), so `PutSubscriptionFilter` on a Standard-class
//! group is served and every batch ingested into it is delivered to the filter's destination
//! under the role the filter names, while the identical put on a group of any other class is
//! refused with that class's fixed sentence, stores no filter, and leaves the destination with
//! nothing of that group on it however much is ingested into it.
//!
//! What is new HERE, beside the CloudWatch Logs crate's own in-process suites for that rule
//! (`subscription_filter_log_class_delivery`, `subscription_delivery_signed_requests`), is the
//! WIRING a client drives: one Kinesis stream created and waited for by the CONDITION that it
//! reports itself usable, one IAM role created and granted the stream write, the two log groups
//! side by side, and the destination read back with `GetShardIterator`/`GetRecords` — every call
//! signed and answered by the started binary, which is the shape the flow this suite was derived
//! from has. So the whole wiring settling — the stream reaching its usable status, the put being
//! served, the delivery arriving — is observed end to end, and a leg of it that stopped settling
//! fails this suite instead of being reported as a client's wait that never returns.
//!
//! The absence of a delivery for the refused group is read BEHIND A BARRIER the destination DID
//! take (a second envelope of the served group, ingested after the refused group's batch), so it
//! cannot pass by reading the stream too early.
//!
//! This file held the husk of exactly such a driving, retired as a second driving of a rule three
//! siblings pin in process. It is driven again because what is reported about this wiring is not
//! that a response of it is wrong but that the wiring does not SETTLE for a client that drives it
//! — a claim only a driving of the started binary can hold, and one no in-process suite reaches.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};

/// The awsJson wire CloudWatch Logs and Kinesis speak, and the `X-Amz-Target` prefixes of the
/// two services driven over it.
const JSON_1_1: &str = "application/x-amz-json-1.1";
const LOGS_PREFIX: &str = "Logs_20140328";
const KINESIS_PREFIX: &str = "Kinesis_20131202";

/// The IAM query wire's version, as a client's form body carries it.
const IAM_VERSION: &str = "2010-05-08";

/// How long a wait for a condition the emulator owes — a stream reporting itself usable, the
/// records a delivery owes — is given, and how often it looks again. The deadline is generous on
/// purpose: what is under test is that the condition HOLDS, never how fast the host reaches it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The resources this wiring is made of.
const STREAM: &str = "subscription-sink";
const ROLE: &str = "CWLtoKinesis";
const STANDARD_GROUP: &str = "/aws/emulator/standard-class";
const INFREQUENT_GROUP: &str = "/aws/emulator/infrequent-class";
const FILTER: &str = "to-kinesis";

/// The log stream each group's batch is ingested into. The two are named APART on purpose: an
/// envelope of ingested events is keyed on the log stream it came from ("By default, log data is
/// grouped by log stream"), so a record wrongly delivered for the refused group carries a key no
/// record of the served group can carry, and the read below tells them apart without
/// decompressing anything.
const STANDARD_LOG_STREAM: &str = "ingestion-standard";
const INFREQUENT_LOG_STREAM: &str = "ingestion-infrequent";

/// The class a group that supports no real-time delivery is created in, and the class a create
/// naming none holds ("if you omit this parameter, the default of `STANDARD` is used").
/// Source: `CreateLogGroup$logGroupClass`.
const INFREQUENT_ACCESS_CLASS: &str = "INFREQUENT_ACCESS";

/// The status a stream takes a record in. Source: `StreamDescription$StreamStatus`.
const STREAM_ACTIVE: &str = "ACTIVE";

/// The refusal the put of a filter on a group of a class the feature is unavailable on carries:
/// its code, and its sentence, which is fixed text for the class — no part of it comes from the
/// request. `PutSubscriptionFilter` models no log-class error, so this pair is recorded
/// behaviour.
const CLASS_REFUSAL_CODE: &str = "ValidationException";
const CLASS_REFUSAL_MESSAGE: &str = "This operation is only supported on the Standard log class.";

/// The trust document a delivery role carries, and the action a delivery to a data stream is
/// authorized under. Source: `PutSubscriptionFilter$roleArn` ("an IAM role that grants
/// CloudWatch Logs permissions to deliver ingested log events to the destination stream") and
/// `PutDestination$roleArn`, which names the call: "the Amazon Kinesis PutRecord operation".
const TRUST: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Principal\":{\"Service\":\"logs.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}";
const DELIVERY_ACTION: &str = "kinesis:PutRecord";

/// One call of `service` over that wire, answered with its status and parsed body.
fn call(aws: &Started, service: &str, operation: &str, body: &Value) -> (u16, Value) {
    let prefix = if service == "logs" {
        LOGS_PREFIX
    } else {
        KINESIS_PREFIX
    };
    let (status, text) = aws.rpc(
        service,
        &format!("{prefix}.{operation}"),
        JSON_1_1,
        body,
    );
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// One such call that must be SERVED, answered with its body. A call that was not carries the
/// emulator's own log, which is where work it could not do says so.
fn served(aws: &Started, service: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = call(aws, service, operation, body);
    assert_eq!(
        status,
        200,
        "{service} {operation} must be served, got {status} {answered}; the emulator's log:\n{}",
        aws.log()
    );
    answered
}

/// One IAM action that must be served.
fn iam(aws: &Started, action: &str, parameters: &[(&str, &str)]) {
    let (status, answered) = aws.form_call("iam", IAM_VERSION, action, parameters);
    assert_eq!(
        status, 200,
        "iam {action} must be served, got {status} {answered}"
    );
}

/// The partition key of every record the one-shard stream holds, from its oldest retained one.
///
/// The key is what tells the writes apart without decompressing anything: a put's health check
/// is keyed on the log group it validated the filter for, and an envelope of ingested events on
/// the log stream they came from ("By default, log data is grouped by log stream").
fn delivered_keys(aws: &Started, shard: &str) -> Vec<String> {
    let iterator = served(
        aws,
        "kinesis",
        "GetShardIterator",
        &json!({
            "StreamName": STREAM,
            "ShardId": shard,
            "ShardIteratorType": "TRIM_HORIZON",
        }),
    )["ShardIterator"]
        .as_str()
        .expect("GetShardIterator reports an iterator")
        .to_string();
    let answer = served(
        aws,
        "kinesis",
        "GetRecords",
        &json!({"ShardIterator": iterator, "Limit": 100}),
    );
    answer["Records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|record| {
            record["PartitionKey"]
                .as_str()
                .expect("a delivered record carries a partition key")
                .to_string()
        })
        .collect()
}

/// Wait until the destination holds a record keyed on `barrier`, answering every key it then
/// holds. The CONDITION is what is waited for rather than a span of the clock.
fn await_delivered(aws: &Started, shard: &str, barrier: &str) -> Vec<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let keys = delivered_keys(aws, shard);
        if keys.iter().any(|key| key == barrier) {
            return keys;
        }
        assert!(
            Instant::now() < deadline,
            "expected a record keyed on {barrier:?} on the destination, got {keys:?}; the \
             emulator's log:\n{}",
            aws.log()
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// The ARN of the destination stream, in the Region every call here is signed for.
fn stream_arn() -> String {
    format!(
        "arn:aws:kinesis:{REGION}:{}:stream/{STREAM}",
        engine::emulator_account_id()
    )
}

/// The ARN of the delivery role. An IAM ARN carries no Region.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE}", engine::emulator_account_id())
}

/// The put that configures the filter on `group` against that stream, under that role.
fn put(group: &str) -> Value {
    json!({
        "logGroupName": group,
        "filterName": FILTER,
        "filterPattern": "",
        "destinationArn": stream_arn(),
        "roleArn": role_arn(),
    })
}

/// One `PutLogEvents` batch carrying `message` into `stream` of `group`, stamped now — an
/// in-window instant, the ingestion window not being what this suite is about.
fn batch(group: &str, stream: &str, message: &str) -> Value {
    let timestamp = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_millis(),
    )
    .expect("the epoch milliseconds fit in an i64");
    json!({
        "logGroupName": group,
        "logStreamName": stream,
        "logEvents": [{"timestamp": timestamp, "message": message}],
    })
}

#[test]
fn a_standard_group_streams_to_kinesis_while_an_infrequent_access_group_is_refused() {
    let aws = Started::start();

    // The destination, waited for by the CONDITION that it reports itself usable and names the
    // shard a consumer reads — a create arms a transition the emulator's clock owes, and this
    // looks again until the stream reports it has been made.
    served(
        &aws,
        "kinesis",
        "CreateStream",
        &json!({"StreamName": STREAM, "ShardCount": 1}),
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let shard = loop {
        let described = served(
            &aws,
            "kinesis",
            "DescribeStream",
            &json!({"StreamName": STREAM}),
        );
        let description = &described["StreamDescription"];
        let status = description["StreamStatus"].as_str().unwrap_or_default();
        let shard = description["Shards"][0]["ShardId"]
            .as_str()
            .unwrap_or_default();
        if status == STREAM_ACTIVE && !shard.is_empty() {
            assert_eq!(
                description["StreamARN"].as_str(),
                Some(stream_arn().as_str()),
                "the stream reports the ARN its destination is named by, got {described}"
            );
            break shard.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "expected the stream to reach {STREAM_ACTIVE} with a shard, got {described}; the \
             emulator's log:\n{}",
            aws.log()
        );
        std::thread::sleep(LOOK_AGAIN);
    };

    // The delivery role, granted the one write a delivery to that stream is made under.
    iam(
        &aws,
        "CreateRole",
        &[("RoleName", ROLE), ("AssumeRolePolicyDocument", TRUST)],
    );
    let grant = format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":\"{DELIVERY_ACTION}\",\"Resource\":\"{}\"}}]}}",
        stream_arn()
    );
    iam(
        &aws,
        "PutRolePolicy",
        &[
            ("RoleName", ROLE),
            ("PolicyName", "delivery"),
            ("PolicyDocument", grant.as_str()),
        ],
    );

    // The two groups — the one whose class the create leaves at the documented default, and its
    // twin in the class that supports no such delivery — and the log stream each group's batch is
    // ingested into, named apart so the destination's records can be told apart by their key.
    for (group, class, stream) in [
        (STANDARD_GROUP, None, STANDARD_LOG_STREAM),
        (
            INFREQUENT_GROUP,
            Some(INFREQUENT_ACCESS_CLASS),
            INFREQUENT_LOG_STREAM,
        ),
    ] {
        let mut create = json!({"logGroupName": group});
        if let Some(class) = class {
            create["logGroupClass"] = json!(class);
        }
        served(&aws, "logs", "CreateLogGroup", &create);
        served(
            &aws,
            "logs",
            "CreateLogStream",
            &json!({"logGroupName": group, "logStreamName": stream}),
        );
    }

    // The put on the group of the full-feature class is served, reads back, and its health check
    // reaches the destination: the wiring a client made is live.
    served(&aws, "logs", "PutSubscriptionFilter", &put(STANDARD_GROUP));
    let reported = served(
        &aws,
        "logs",
        "DescribeSubscriptionFilters",
        &json!({"logGroupName": STANDARD_GROUP}),
    );
    assert_eq!(
        reported["subscriptionFilters"][0]["filterName"].as_str(),
        Some(FILTER),
        "the stored filter reads back, got {reported}"
    );

    // The identical put on the twin is refused with the class's fixed sentence and stores
    // nothing.
    let (status, answered) = call(&aws, "logs", "PutSubscriptionFilter", &put(INFREQUENT_GROUP));
    assert_eq!(
        status, 400,
        "the put on the {INFREQUENT_ACCESS_CLASS} class is refused, got {status} {answered}"
    );
    assert_eq!(
        (
            answered["__type"]
                .as_str()
                .unwrap_or_default()
                .rsplit(['#', '/'])
                .next()
                .unwrap_or_default(),
            answered["message"].as_str(),
        ),
        (CLASS_REFUSAL_CODE, Some(CLASS_REFUSAL_MESSAGE)),
        "expected {CLASS_REFUSAL_CODE} {CLASS_REFUSAL_MESSAGE:?}, got {answered}"
    );
    // That nothing of that put was stored is read where it shows — on the destination it named,
    // which takes neither its health check nor an envelope of anything ingested into the group.
    //
    // What each group then delivers. The refused group's batch is ingested FIRST and the served
    // group's after it, so the served envelope is a barrier: once it is on the stream, a delivery
    // the refused group owed would already have been made.
    served(
        &aws,
        "logs",
        "PutLogEvents",
        &batch(INFREQUENT_GROUP, INFREQUENT_LOG_STREAM, "infrequent marker"),
    );
    served(
        &aws,
        "logs",
        "PutLogEvents",
        &batch(STANDARD_GROUP, STANDARD_LOG_STREAM, "standard marker"),
    );

    // The health check the served put wrote, keyed on the group it validated the filter for, and
    // the envelope of the served group's batch, keyed on the log stream it came from — and
    // nothing else: no record of the refused group reached the destination, which is read once
    // the served envelope (the barrier) is there, so the absence is a fact rather than a read
    // taken too early.
    let keys = await_delivered(&aws, &shard, STANDARD_LOG_STREAM);
    assert_eq!(
        keys,
        vec![
            STANDARD_GROUP.to_string(),
            STANDARD_LOG_STREAM.to_string()
        ],
        "expected the served put's health check and its group's one envelope on the \
         destination, got {keys:?}; the emulator's log:\n{}",
        aws.log()
    );
}
