// SPDX-License-Identifier: CC0-1.0

//! What a configuration recorder records once recording RESUMES, on the emulator a client
//! STARTS: the built binary, on its own port, reached over TLS with SigV4-signed calls.
//!
//! The rule under test: **Config records no configuration change made while the
//! configuration recorder was stopped, and from the instant recording resumes it records
//! every state it observes a resource of a recorded type change into** — so the first
//! change made after the restart is recorded as that resource's next configuration item,
//! carrying the resource's name, the configuration document the change left behind and a
//! capture time after the restart, while NO item records the state the stopped window left
//! the resource in. That holds whether Config had already recorded the resource before the
//! stop or had never seen it, and whichever property of it the two changes touch.
//!
//! The suite lives here because no single crate can see the path: Amazon SQS owns the queue
//! whose change is recorded, IAM holds the recorder's role, Amazon S3 holds the delivery
//! bucket Config reads before it takes the channel, and Config records. It drives the
//! STARTED binary rather than a router assembled in the test process, because that is the
//! configuration a client is in: credentials are verified, each call arrives over its own
//! TLS connection, the queue url a client holds is the one the endpoint it dialled reports,
//! and the recorder reads Amazon SQS over the in-process callback, which addresses Amazon
//! SQS' own endpoint host. The sibling suite
//! [`crate::config_recorder_restart_on_a_started_emulator`] pins ONE row of this rule — a
//! queue created while the recorder was stopped and untouched until the restart; the rows
//! here add the resource Config had ALREADY recorded and whose state the stopped window
//! CHANGED, which is the leg a reader of the history is waiting for after a maintenance
//! pause, and span the attribute the two changes touch.
//!
//! Nothing here waits for a span to pass: every wait polls its own condition under a
//! generous deadline, and the instants asserted on are the emulator's own (the recorder's
//! `lastStartTime` against the item's `configurationItemCaptureTime`), never the test host's
//! clock.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::query_wire::{element, form_encode};

/// The resource type Config records an Amazon SQS queue under, a
/// `com.amazonaws.configservice#ResourceType` value.
const QUEUE_RESOURCE_TYPE: &str = "AWS::SQS::Queue";

/// The service principal Config assumes the recorder's role as.
const CONFIG_PRINCIPAL: &str = "config.amazonaws.com";

/// IAM's awsQuery API version, from that crate's `OPERATIONS.md` wire-protocol section.
const IAM_VERSION: &str = "2010-05-08";

/// The `RecorderStatus` a processed recording event reaches
/// (`smithy_query(query="shape", shape="RecorderStatus")`, whose values are `Pending`,
/// `Success`, `Failure` and `NotApplicable`).
const RECORDER_STATUS_SUCCESS: &str = "Success";

/// How long a poll waits for work the clock owes — a recording pass, a status move — and
/// how often it looks. Every wait here ends on its CONDITION; the budget is generous, so a
/// loaded host spends none of it and a wedged emulator fails instead of hanging.
const BUDGET: Duration = Duration::from_secs(60);
/// See [`BUDGET`].
const LOOK: Duration = Duration::from_millis(200);

/// One signed call DIALLED at this emulator's own address, which is also the `Host` it
/// carries: the position a client configured with an endpoint url is in.
fn dialled(
    emulator: &Started,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, String) {
    emulator
        .call_at(
            &emulator.authority(),
            signing_name,
            method,
            path,
            headers,
            body,
        )
        .unwrap_or_else(|error| panic!("the emulator answers: {error}"))
}

/// One `X-Amz-Target` RPC call, dialled as [`dialled`] describes.
fn rpc(
    emulator: &Started,
    signing_name: &str,
    target: &str,
    json_version: &str,
    request: &Value,
) -> (u16, String) {
    dialled(
        emulator,
        signing_name,
        "POST",
        "/",
        &[
            (
                "content-type",
                &format!("application/x-amz-json-{json_version}"),
            ),
            ("x-amz-target", target),
        ],
        request.to_string().into_bytes(),
    )
}

/// One Config operation over its awsJson1_1 wire, with the status it answered.
fn config_call(emulator: &Started, operation: &str, request: &Value) -> (u16, String) {
    rpc(
        emulator,
        "config",
        &format!("StarlingDoveService.{operation}"),
        "1.1",
        request,
    )
}

/// One Config operation, required to answer 200.
fn config(emulator: &Started, operation: &str, request: &Value) -> Value {
    let (status, body) = config_call(emulator, operation, request);
    assert_eq!(
        status, 200,
        "{operation} must be served, got {status} with {body}"
    );
    serde_json::from_str(&body).unwrap_or(Value::Null)
}

/// One Amazon SQS operation over its awsJson1_0 wire, required to answer 200.
fn sqs(emulator: &Started, operation: &str, request: &Value) -> Value {
    let (status, body) = rpc(
        emulator,
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "1.0",
        request,
    );
    assert_eq!(
        status, 200,
        "{operation} must be served, got {status} with {body}"
    );
    serde_json::from_str(&body).unwrap_or(Value::Null)
}

/// The configuration items Config holds for `queue_url`, newest first, beside the status
/// and body the read answered — empty while Config holds no item for the queue, which is
/// the refusal (`ResourceNotDiscoveredException`) the read answers until a pass has seen
/// it.
fn history(emulator: &Started, queue_url: &str) -> (u16, String, Vec<Value>) {
    let (status, body) = config_call(
        emulator,
        "GetResourceConfigHistory",
        &json!({ "resourceType": QUEUE_RESOURCE_TYPE, "resourceId": queue_url }),
    );
    let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let items = parsed["configurationItems"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    (status, body, items)
}

/// The recorded `configuration` document of `item`, decoded from the JSON string the member
/// carries.
fn configuration(case: &str, item: &Value) -> Value {
    let encoded = item["configuration"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a recorded configuration, got {item}"));
    serde_json::from_str(encoded).unwrap_or_else(|error| {
        panic!("case {case:?}: a recorded configuration must be JSON, got {error} for {encoded}")
    })
}

/// The value `item` records for the queue attribute `attribute`.
fn recorded(case: &str, item: &Value, attribute: &str) -> Value {
    configuration(case, item)[attribute].clone()
}

/// The trust policy that lets Config assume the recorder's role.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": CONFIG_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The bucket policy AWS documents for a Config delivery channel's bucket: the
/// permissions check, the existence check and the delivery grant.
fn delivery_bucket_policy(bucket: &str, account: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "AWSConfigBucketPermissionsCheck",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": ["s3:GetBucketAcl"],
                "Resource": format!("arn:aws:s3:::{bucket}"),
                "Condition": { "StringEquals": { "AWS:SourceAccount": account } },
            },
            {
                "Sid": "AWSConfigBucketExistenceCheck",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": ["s3:ListBucket"],
                "Resource": format!("arn:aws:s3:::{bucket}"),
                "Condition": { "StringEquals": { "AWS:SourceAccount": account } },
            },
            {
                "Sid": "AWSConfigBucketDelivery",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{bucket}/*"),
                "Condition": {
                    "StringEquals": {
                        "s3:x-amz-acl": "bucket-owner-full-control",
                        "AWS:SourceAccount": account,
                    },
                },
            },
        ],
    })
    .to_string()
}

/// The recorder's status as Config reports it.
fn recorder_status(emulator: &Started, recorder: &str) -> Value {
    config(
        emulator,
        "DescribeConfigurationRecorderStatus",
        &json!({ "ConfigurationRecorderNames": [recorder] }),
    )["ConfigurationRecordersStatus"][0]
        .clone()
}

/// Wait until the recorder reports `recording`, and answer the status that said so.
fn await_recording(case: &str, emulator: &Started, recorder: &str, wanted: bool) -> Value {
    let deadline = Instant::now() + BUDGET;
    loop {
        let status = recorder_status(emulator, recorder);
        if status["recording"] == json!(wanted) {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected recording {wanted}, got {status}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK);
    }
}

/// The epoch-seconds instant `member` of `reported` carries.
fn instant(case: &str, reported: &Value, member: &str) -> f64 {
    reported[member].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an instant at {member}, got {reported}")
    })
}

/// Provision the recorder the documented way — the role IAM holds, the delivery bucket
/// Amazon S3 holds and the policy on it, the recorder, the channel — and start it.
fn recording(emulator: &Started, recorder: &str, bucket: &str) {
    let account = engine::emulator_account_id();
    let role = "resumed-recorder-role";
    let mut body = format!("Action=CreateRole&Version={IAM_VERSION}");
    for (name, value) in [
        ("RoleName", role),
        ("AssumeRolePolicyDocument", &trust_policy()),
    ] {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let (status, created) = dialled(
        emulator,
        "iam",
        "POST",
        "/",
        &[("content-type", "application/x-www-form-urlencoded")],
        body.into_bytes(),
    );
    assert_eq!(
        status, 200,
        "setup CreateRole must succeed, got {status} with {created}"
    );
    let role_arn = element(&created, "Arn");

    let (status, answered) = dialled(
        emulator,
        "s3",
        "PUT",
        &format!("/{bucket}"),
        &[("content-type", "application/xml")],
        Vec::new(),
    );
    assert_eq!(
        status, 200,
        "setup CreateBucket must succeed, got {status} with {answered}"
    );
    let (status, answered) = dialled(
        emulator,
        "s3",
        "PUT",
        &format!("/{bucket}?policy"),
        &[("content-type", "application/xml")],
        delivery_bucket_policy(bucket, account).into_bytes(),
    );
    assert!(
        (200..300).contains(&status),
        "setup PutBucketPolicy must succeed, got {status} with {answered}"
    );

    config(
        emulator,
        "PutConfigurationRecorder",
        &json!({
            "ConfigurationRecorder": {
                "name": recorder,
                "roleARN": role_arn,
                "recordingGroup": {
                    "allSupported": true,
                    "includeGlobalResourceTypes": false,
                },
            },
        }),
    );
    config(
        emulator,
        "PutDeliveryChannel",
        &json!({ "DeliveryChannel": { "s3BucketName": bucket } }),
    );
    config(
        emulator,
        "StartConfigurationRecorder",
        &json!({ "ConfigurationRecorderName": recorder }),
    );
    await_recording("the bring-up", emulator, recorder, true);
}

/// Create a queue through Amazon SQS' own API and answer the url it reports for it, which
/// is the id a configuration item records for it.
fn create_queue(emulator: &Started, name: &str, attributes: &Value) -> String {
    let created = sqs(
        emulator,
        "CreateQueue",
        &json!({ "QueueName": name, "Attributes": attributes }),
    );
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue must answer a QueueUrl, got {created}"))
        .to_string()
}

/// Change one attribute of a queue through Amazon SQS' own API.
fn set_attribute(emulator: &Started, queue_url: &str, attribute: &str, value: &str) {
    sqs(
        emulator,
        "SetQueueAttributes",
        &json!({ "QueueUrl": queue_url, "Attributes": { attribute: value } }),
    );
}

/// Read `queue_url`'s history until its newest item records `wanted` for `attribute`, and
/// answer every item it then holds.
fn await_recorded_change(
    case: &str,
    emulator: &Started,
    queue_url: &str,
    attribute: &str,
    wanted: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, body, items) = history(emulator, queue_url);
        let newest = items.first().cloned().unwrap_or(Value::Null);
        if newest
            .get("configuration")
            .and_then(Value::as_str)
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .map(|document| document[attribute] == json!(wanted))
            .unwrap_or_default()
        {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the newest configuration item of {queue_url} to record \
             {attribute} {wanted:?}, last answer {status} with {body}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK);
    }
}

/// One stop-and-restart cycle: what the stopped window did to one queue, and the change the
/// resumed recorder then has to record.
struct Resumption {
    /// What this row is about, named in every assertion.
    case: &'static str,
    /// The queue's name, which is also the last segment of its url and the `resourceName`
    /// its configuration item carries.
    queue: &'static str,
    /// The attribute the two changes touch — a `com.amazonaws.sqs#QueueAttributeName` value
    /// a queue carries as part of its configuration — and the value the queue was CREATED
    /// with, or `None` for a queue that comes into existence while the recorder is stopped.
    attribute: &'static str,
    /// See [`Resumption::attribute`].
    created_with: Option<&'static str>,
    /// The value the STOPPED window leaves the queue carrying. No configuration item may
    /// ever record it.
    while_stopped: &'static str,
    /// The value the queue is changed to once the recorder is recording again, which is the
    /// state its next configuration item records.
    then_changed: &'static str,
}

/// The rows: what the recorder missed while it was stopped — a change to a queue it had
/// already recorded, and a queue that came into existence — each then changed in that SAME
/// attribute once recording resumed, so the value no item may record is one the later change
/// did not leave behind either. They differ along the ATTRIBUTE the changes touch, so what
/// is asserted is the rule rather than one attribute's values.
fn resumptions() -> [Resumption; 3] {
    [
        Resumption {
            case: "the visibility timeout of a recorded queue changed while it was stopped",
            queue: "resumed-visibility",
            attribute: "VisibilityTimeout",
            created_with: Some("137"),
            while_stopped: "141",
            then_changed: "151",
        },
        Resumption {
            case: "the retention period of a recorded queue changed while it was stopped",
            queue: "resumed-retention",
            attribute: "MessageRetentionPeriod",
            created_with: Some("600"),
            while_stopped: "900",
            then_changed: "1200",
        },
        Resumption {
            case: "a queue that came into existence while the recorder was stopped",
            queue: "resumed-created-while-stopped",
            attribute: "DelaySeconds",
            created_with: None,
            while_stopped: "9",
            then_changed: "7",
        },
    ]
}

#[test]
fn a_resumed_recorder_records_the_change_it_observes_and_no_backfill() {
    let emulator = Started::start();
    let recorder = "resumed-recorder";
    recording(&emulator, recorder, "resumed-recorder-delivery");

    for row in resumptions() {
        let Resumption {
            case,
            queue,
            attribute,
            created_with,
            while_stopped,
            then_changed,
        } = row;

        // A queue Config had already recorded is created and observed while the recorder is
        // still running; one it had not comes into existence while it is stopped. The item a
        // running recorder owes for it is what the first read reports.
        let mut queue_url = String::new();
        let mut held = 0;
        if let Some(created_with) = created_with {
            queue_url = create_queue(&emulator, queue, &json!({ attribute: created_with }));
            let items = await_recorded_change(case, &emulator, &queue_url, attribute, created_with);
            assert_eq!(
                items.len(),
                1,
                "case {case:?}: a queue a running recorder discovered holds its discovery \
                 item and nothing else, got {items:?}"
            );
            held = 1;
        }

        config(
            &emulator,
            "StopConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": recorder }),
        );
        await_recording(case, &emulator, recorder, false);

        // What the STOPPED window does. Config observes nothing while it is not recording,
        // so this is the state no configuration item may ever record.
        if created_with.is_some() {
            set_attribute(&emulator, &queue_url, attribute, while_stopped);
        } else {
            queue_url = create_queue(&emulator, queue, &json!({ attribute: while_stopped }));
        }
        let (status, body, items) = history(&emulator, &queue_url);
        assert_eq!(
            items.len(),
            held,
            "case {case:?}: a stopped recorder records nothing, got {status} with {body}"
        );
        assert_eq!(
            status,
            if held == 0 { 400 } else { 200 },
            "case {case:?}: a queue Config holds no item for is refused rather than answered \
             with an empty history, got {status} with {body}"
        );

        // Recording resumes. The state the stopped window left behind is still not Config's
        // to record: resuming backfills nothing.
        config(
            &emulator,
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": recorder }),
        );
        let restarted = await_recording(case, &emulator, recorder, true);
        let restarted_at = instant(case, &restarted, "lastStartTime");
        let (_, body, items) = history(&emulator, &queue_url);
        assert_eq!(
            items.len(),
            held,
            "case {case:?}: a restart backfills no item for the stopped window, got {body}"
        );

        // And from the restart on, what the recorder OBSERVES is recorded: the change is the
        // resource's next configuration item.
        set_attribute(&emulator, &queue_url, attribute, then_changed);
        let items = await_recorded_change(case, &emulator, &queue_url, attribute, then_changed);
        assert_eq!(
            items.len(),
            held + 1,
            "case {case:?}: the change the resumed recorder observed is one further item, \
             with no backfill of the stopped window, got {items:?}"
        );
        let newest = items.first().cloned().unwrap_or(Value::Null);
        assert_eq!(
            newest["resourceName"],
            json!(queue),
            "case {case:?}: the item names the queue it records, got {newest}"
        );
        assert_eq!(
            newest["resourceId"],
            json!(&queue_url),
            "case {case:?}: the item records the queue by the url its own service reports, \
             got {newest}"
        );
        let captured_at = instant(case, &newest, "configurationItemCaptureTime");
        assert!(
            captured_at > restarted_at,
            "case {case:?}: the item recording the change was captured after the restart at \
             {restarted_at}, got {captured_at}"
        );
        for item in &items {
            assert_ne!(
                recorded(case, item, attribute),
                json!(while_stopped),
                "case {case:?}: no configuration item records what changed while the recorder \
                 was stopped, got {item}"
            );
        }
        if held == 1 {
            assert_eq!(
                recorded(case, &items[1], attribute),
                json!(created_with.unwrap_or_default()),
                "case {case:?}: the older item keeps the state it was recorded with, got {:?}",
                items[1]
            );
        }

        // The recorder that recorded it reports itself recording, with the status of the
        // recording event it processed.
        let reported = recorder_status(&emulator, recorder);
        assert_eq!(
            reported["recording"],
            json!(true),
            "case {case:?}: the resumed recorder is recording, got {reported}"
        );
        assert_eq!(
            reported["lastStatus"],
            json!(RECORDER_STATUS_SUCCESS),
            "case {case:?}: a recorder that has processed a recording event reports it, got \
             {reported}"
        );
    }
}
