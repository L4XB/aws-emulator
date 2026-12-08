// SPDX-License-Identifier: CC0-1.0

//! The refusal `PutSubscriptionFilter` answers a test delivery nothing ALLOWED is the one a GRANT
//! resolves.
//!
//! RULE: the put probes the wiring it configures by test-delivering one record to `destinationArn`
//! under `roleArn` ("an IAM role that grants CloudWatch Logs permissions to deliver ingested log
//! events to the destination stream"), and a delivery role carrying no permissions document at all
//! grants that write nothing, so the service that owns the destination refuses it by default deny:
//! the put is refused HTTP 400 `InvalidParameterException` with the delivery this service could not
//! make followed by that service's own authorization answer — the session the write is made as, the
//! action it is authorized under, the destination resource the request named, and the deny naming
//! the action nothing granted. That answer is what a client ACTS on: the identical put, once a
//! document granting the destination service's write IS in force on the role, is served, the filter
//! is reported back, and the stream really does take the record the put validated it with and then
//! the envelope of an ingested batch.
//!
//! So a client wiring a log pipeline against a role it has only just created is told which
//! principal needs which action on which resource, rather than being sent to a stream that was
//! never the problem. Which refusal each configuration earns is graded by
//! `logs_subscription_probe_refusal_wording.rs`, and the stream-state sentence — the refusal a
//! destination whose own stream could not take the record earns — by
//! `logs_subscription_probe_stream_state_sentence.rs`; this suite grades that the refusal is
//! resolved by a grant and that what follows it is a real delivery.
//!
//! The rows differ along what the rule generalises over: the FORM the resolving grant takes — where
//! the document is held (an inline policy embedded in the role, a customer-managed policy attached
//! to it) and how its `Action` and `Resource` elements cover the write (the write itself on the
//! destination stream, every action of that service on every resource) — since what the put reads
//! is the permissions in force on the role, not the shape of the document carrying them.
//!
//! This suite needs CloudWatch Logs, IAM and Kinesis on one engine (CloudWatch Logs reaches IAM and
//! the destination over the in-process callback), which is why it lives here rather than in the
//! CloudWatch Logs crate. Its harness, its refusal wordings and its account-level ARN forms are
//! `logs_subscription_filter_test_delivery_authorization.rs`'s, so this suite and that rule's own
//! two suites cannot drift apart.

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    shard_id, SHARD_ITERATOR_TYPE_TRIM_HORIZON,
};

use super::logs_subscription_filter_test_delivery_authorization::{
    error_code, identity_policy, no_identity_policy_allows, policy_arn, role_arn, stream_arn, trust,
    undeliverable, Emulator, INVALID_PARAMETER, PUT_RECORD,
};

/// The filter every row configures, the pattern it carries (the empty pattern selects every event
/// of a batch) and the log stream its batch is ingested into.
const FILTER: &str = "to-stream";
const PATTERN: &str = "";
const LOG_STREAM: &str = "instance-one";

/// The line each row ingests once its configuration is served, which the pattern above selects.
const LINE: &str = "ERROR disk full";

/// Every action of the destination's own service, on every resource: the widest form a client's
/// grant takes. `kinesis:*` is that service's own IAM namespace wildcard.
const EVERY_KINESIS_ACTION: &str = "kinesis:*";
const EVERY_RESOURCE: &str = "*";

/// Where the document that resolves the refusal is held. Both are identity-based policies in force
/// on the role: one embedded in it, one created separately and attached to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Inline,
    Attached,
}

/// One row: the form the grant takes that must resolve the row's refusal.
struct Row {
    case: &'static str,
    /// The row's own suffix: its stream, role, managed policy and log group are named from it, so
    /// no row collides with another.
    name: &'static str,
    held: Held,
    /// The statement the grant carries: the action it allows and the resource it names.
    action: &'static str,
    /// Whether that statement names the row's own destination stream or every resource.
    own_stream: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an inline policy allowing the write on the destination stream",
            name: "inline-write",
            held: Held::Inline,
            action: PUT_RECORD,
            own_stream: true,
        },
        Row {
            case: "an inline policy allowing every action of that service on every resource",
            name: "inline-wildcard",
            held: Held::Inline,
            action: EVERY_KINESIS_ACTION,
            own_stream: false,
        },
        Row {
            case: "an attached managed policy allowing the write on the destination stream",
            name: "attached-write",
            held: Held::Attached,
            action: PUT_RECORD,
            own_stream: true,
        },
    ]
}

/// The Kinesis data stream a row delivers to, and the log group its filter is put on.
fn stream_of(name: &str) -> String {
    format!("stream-{name}")
}
fn group_of(name: &str) -> String {
    format!("/aws/emulator/{name}")
}

/// The PARTITION KEY of every record the one-shard stream `name` holds, from its oldest retained
/// one — read through Kinesis's own shard reader, so what is asserted is what the destination
/// really took.
///
/// The key is what tells the two writes of one row apart without decompressing anything: the test
/// message a put validates a destination with is keyed on the log group it validates the filter
/// for, and an envelope of log data grouped by log stream on the log stream it came from ("By
/// default, log data is grouped by log stream").
async fn delivered_keys(aws: &Emulator, case: &str, name: &str) -> Vec<String> {
    let iterator = aws
        .kinesis_ok(
            case,
            "GetShardIterator",
            &json!({
                "StreamName": name,
                "ShardId": shard_id(0),
                "ShardIteratorType": SHARD_ITERATOR_TYPE_TRIM_HORIZON,
            }),
        )
        .await["ShardIterator"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: GetShardIterator reports an iterator"))
        .to_string();
    aws.kinesis_ok(
        case,
        "GetRecords",
        &json!({"ShardIterator": iterator, "Limit": 100}),
    )
    .await["Records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|record| {
            record["PartitionKey"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a record carries a PartitionKey"))
                .to_string()
        })
        .collect()
}

/// RULE: a put whose delivery role carries no permissions document is refused with the
/// authorization answer of the service that owns the destination — the session, the action and the
/// resource a grant has to cover, storing no filter and writing no record — and the identical put
/// is served once a document granting the write is in force, after which the destination holds the
/// record the put validated it with and the envelope of an ingested batch.
#[tokio::test]
async fn the_refusal_nothing_allows_is_resolved_by_a_grant_in_any_form() {
    let aws = Emulator::new();
    let rows = rows();

    // Every row's destination exists and can take a record before any put is made, so nothing a row
    // is answered with can be explained by the state of its stream. The creates are made together
    // and waited for afterwards, so one span covers them all, and each wait ends as soon as the
    // stream itself reports it can take a record.
    for row in &rows {
        aws.kinesis_ok(
            row.case,
            "CreateStream",
            &json!({"StreamName": stream_of(row.name), "ShardCount": 1}),
        )
        .await;
    }
    for row in &rows {
        let reported = aws.await_active_stream(row.case, &stream_of(row.name)).await;
        assert_eq!(
            reported,
            stream_arn(&stream_of(row.name)),
            "case {:?}: the stream's own ARN is derived from its name, got {reported}",
            row.case
        );
    }

    for row in &rows {
        let case = row.case;
        let group = group_of(row.name);
        let destination = stream_arn(&stream_of(row.name));
        let role = role_arn(row.name);

        // The role as a client has just created it: trusted by this service, carrying no
        // permissions document at all, so nothing readable grants the write.
        aws.iam_ok(
            case,
            "CreateRole",
            &[
                ("RoleName", row.name.to_string()),
                ("AssumeRolePolicyDocument", trust()),
            ],
        )
        .await;
        aws.logs_ok(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;
        aws.logs_ok(
            case,
            "CreateLogStream",
            &json!({"logGroupName": &group, "logStreamName": LOG_STREAM}),
        )
        .await;

        let put = json!({
            "logGroupName": &group,
            "filterName": FILTER,
            "filterPattern": PATTERN,
            "destinationArn": &destination,
            "roleArn": &role,
        });

        // Nothing allows the test delivery, so the refusal is the destination service's own
        // authorization answer, closed by the deny that names the action nothing granted.
        let expected = undeliverable(
            "Kinesis",
            row.name,
            PUT_RECORD,
            &destination,
            &no_identity_policy_allows(PUT_RECORD),
        );
        let (status, body) = aws.logs("PutSubscriptionFilter", &put).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                body["message"].as_str().unwrap_or_default(),
            ),
            (400, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected 400 {INVALID_PARAMETER} {expected:?}, got {status} {body}"
        );
        // And it names what a client has to go and grant: the session the write would be made as,
        // the action the destination's service authorizes it under, and the resource it names.
        let message = body["message"].as_str().unwrap_or_default();
        for named in [row.name, destination.as_str(), PUT_RECORD] {
            assert!(
                message.contains(named),
                "case {case:?}: the authorization answer names what the grant must cover, yet it \
                 carries no {named:?}: {message:?}"
            );
        }
        let held = aws.held_filters(case, &group).await;
        assert!(
            held.is_empty(),
            "case {case:?}: the refused put stores no filter, got {held:?}"
        );
        let keys = delivered_keys(&aws, case, &stream_of(row.name)).await;
        assert!(
            keys.is_empty(),
            "case {case:?}: the refused put writes no record to the destination, got {keys:?}"
        );

        // The grant that refusal sends the client to, in this row's own form.
        let resource = if row.own_stream {
            destination.clone()
        } else {
            EVERY_RESOURCE.to_string()
        };
        let document = identity_policy(&[("Allow", row.action, resource)]);
        match row.held {
            Held::Inline => {
                aws.iam_ok(
                    case,
                    "PutRolePolicy",
                    &[
                        ("RoleName", row.name.to_string()),
                        ("PolicyName", "delivery".to_string()),
                        ("PolicyDocument", document),
                    ],
                )
                .await;
            }
            Held::Attached => {
                aws.iam_ok(
                    case,
                    "CreatePolicy",
                    &[
                        ("PolicyName", row.name.to_string()),
                        ("PolicyDocument", document),
                    ],
                )
                .await;
                aws.iam_ok(
                    case,
                    "AttachRolePolicy",
                    &[
                        ("RoleName", row.name.to_string()),
                        ("PolicyArn", policy_arn(row.name)),
                    ],
                )
                .await;
            }
        }

        // The identical put is now served, and the group reports the configuration it was handed.
        let (status, body) = aws.logs("PutSubscriptionFilter", &put).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the granted put to be served, got {status} {body}"
        );
        let held: Vec<Value> = aws.held_filters(case, &group).await;
        assert_eq!(
            (
                held.len(),
                held.first()
                    .and_then(|filter| filter["filterName"].as_str()),
                held.first()
                    .and_then(|filter| filter["destinationArn"].as_str()),
                held.first().and_then(|filter| filter["roleArn"].as_str()),
            ),
            (
                1,
                Some(FILTER),
                Some(destination.as_str()),
                Some(role.as_str())
            ),
            "case {case:?}: the group holds the filter the put configured, got {held:?}"
        );

        // And the delivery is real: the stream holds the record the put validated the destination
        // with, keyed on the log group, and then the envelope of one ingested batch, keyed on the
        // log stream its events came from.
        aws.logs_ok(
            case,
            "PutLogEvents",
            &json!({
                "logGroupName": &group,
                "logStreamName": LOG_STREAM,
                "logEvents": [{"timestamp": an_hour_ago(), "message": LINE}],
            }),
        )
        .await;
        let keys = delivered_keys(&aws, case, &stream_of(row.name)).await;
        let owed = vec![group.clone(), LOG_STREAM.to_string()];
        assert_eq!(
            keys, owed,
            "case {case:?}: expected the stream to hold the test message and the envelope keyed \
             {owed:?}, got {keys:?}"
        );
    }
}

/// One in-window event timestamp: the ingestion window reaches 14 days back, so an hour ago is
/// comfortably inside it.
fn an_hour_ago() -> i64 {
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_millis(),
    )
    .expect("the epoch milliseconds fit in an i64");
    now - 60 * 60 * 1_000
}
