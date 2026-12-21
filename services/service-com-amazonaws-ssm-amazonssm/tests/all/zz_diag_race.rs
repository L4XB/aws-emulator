// SPDX-License-Identifier: CC0-1.0

//! TWO WORKERS ON ONE QUEUE: what a message one node's worker is holding is to the worker on the
//! OTHER node, driven end to end with Systems Manager, Amazon EC2, IAM and Amazon SQS on one
//! engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: a receive a program in a guest makes is a REAL receive, so the message it
//! took is "not returned during the visibility timeout" to anybody else — a second consumer
//! long-polling the same queue is handed nothing while the first holds it, the queue reports it
//! as in flight rather than available, and the hold ends the instant the timeout is set to zero
//! on the handle that receive answered, after which the SAME message is the one the second
//! consumer is handed.
//!
//! WHY IT MATTERS: this is the ordinary shape of several machines draining one queue, and the
//! whole reason a client can ship the same worker to every one of them: whichever of them takes a
//! message, no other is working on it. A second consumer handed the same message would have every
//! job done twice; one never handed a released message would have the queue stall.
//!
//! The per-pass bound on what such a loop may spend of this host's clock is the shared rule's own
//! ([`super::guest_queue_poll_allowance`]); what this suite owns is the PARTITION between the two
//! workers, which no single node's suite can show.
//!
//! Nothing here sleeps for a span and nothing asserts on elapsed time: each invocation is looked
//! at again until it reaches a terminal status, and the release is an explicit call rather than a
//! timeout waited out.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finished, send};

/// The visibility timeout the queue is created with: long enough that the hold is ended by the
/// release this suite makes rather than by the clock reaching the end of it, whatever the host
/// takes over the invocations in between.
const VISIBILITY_TIMEOUT: &str = "900";

/// The wait each pass of a worker asks the service for, which is the longest a receive may ask
/// for ("Valid values: 1 to 20", `ReceiveMessage$WaitTimeSeconds`).
const LONGEST_POLL: u32 = 20;

/// The body the one message of this suite carries.
const BODY: &str = "{\"job\":\"the-contended-job\"}";

/// Launch one instance that becomes a managed node and answer its id, running as a role that may
/// work this suite's queue.
async fn worker(emulator: &Emulator, case: &str, role: &str) -> String {
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "guest-queue-race"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["sqs:ReceiveMessage", "sqs:DeleteMessage"],
                            "Resource": "arn:aws:sqs:*:*:*",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    instance
}

/// The program each worker runs: ONE pass over the queue, asking for the longest wait a receive
/// may ask for, reporting what it was handed — the body and the receipt handle, which is what
/// lets the client end the hold on the very message this pass took.
fn one_pass(url: &str) -> Vec<String> {
    let mut lines = vec!["set -e".to_string(), "python3 - <<'PY'".to_string()];
    lines.extend([
        "import json".to_string(),
        "import boto3".to_string(),
        format!("QUEUE = {url:?}"),
        format!("WAIT = {LONGEST_POLL}"),
        "client = boto3.client('sqs')".to_string(),
        "answered = client.receive_message(".to_string(),
        "    QueueUrl=QUEUE, WaitTimeSeconds=WAIT, MaxNumberOfMessages=1)".to_string(),
        "messages = answered.get('Messages', [])".to_string(),
        "print(json.dumps({".to_string(),
        "    'bodies': [message['Body'] for message in messages],".to_string(),
        "    'handles': [message['ReceiptHandle'] for message in messages],".to_string(),
        "}))".to_string(),
    ]);
    lines.push("PY".to_string());
    lines
}

/// Send one pass to `instance`, wait for the invocation to reach a terminal status with nothing
/// but the clock running, and answer the document the program printed.
async fn pass(emulator: &Emulator, case: &str, instance: &str, url: &str) -> Value {
    let script = one_pass(url);
    let commands: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &commands).await;
    let answered = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
        ),
        (Some("Success"), Some(0)),
        "case {case:?}: expected the worker's pass to have run, got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let line = written
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the worker's own JSON line, got {written:?}: {error}")
    })
}

/// The bodies a report names.
fn bodies(report: &Value) -> Vec<String> {
    report["bodies"]
        .as_array()
        .map(|bodies| {
            bodies
                .iter()
                .map(|body| body.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The two depth counters a client reads the partition off: how many messages the queue reports
/// as available and how many as in flight.
async fn depths(emulator: &Emulator, case: &str, url: &str) -> (Option<String>, Option<String>) {
    let answered = emulator
        .sqs(
            case,
            "GetQueueAttributes",
            &json!({"QueueUrl": url, "AttributeNames": [
                "ApproximateNumberOfMessages", "ApproximateNumberOfMessagesNotVisible"]}),
        )
        .await;
    (
        answered["Attributes"]["ApproximateNumberOfMessages"]
            .as_str()
            .map(str::to_string),
        answered["Attributes"]["ApproximateNumberOfMessagesNotVisible"]
            .as_str()
            .map(str::to_string),
    )
}

/// RULE: the message one node's worker holds is invisible to the other node's worker for its
/// visibility timeout, and the real handle at timeout zero makes the SAME message the one the
/// other worker is handed.
#[tokio::test]
async fn a_message_one_guest_worker_holds_is_the_other_workers_only_once_released() {
    let case = "two workers on one queue";
    let emulator = Emulator::new();
    let first = worker(&emulator, case, "guest-queue-race-first-role").await;
    let second = worker(&emulator, case, "guest-queue-race-second-role").await;
    let created = emulator
        .sqs(
            case,
            "CreateQueue",
            &json!({"QueueName": "guest-queue-race-queue",
                    "Attributes": {"VisibilityTimeout": VISIBILITY_TIMEOUT}}),
        )
        .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must answer a URL: {created}"))
        .to_string();
    emulator
        .sqs(
            case,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": BODY}),
        )
        .await;

    // The first worker takes the one message the queue held.
    let held = pass(&emulator, case, &first, &url).await;
    assert_eq!(
        bodies(&held),
        vec![BODY.to_string()],
        "case {case:?}: expected the first worker to have taken the message, got {held}"
    );
    let handle = held["handles"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the pass must report its handle: {held}"))
        .to_string();

    // ... so the queue reports it as in flight rather than available ...
    assert_eq!(
        depths(&emulator, case, &url).await,
        (Some("0".to_string()), Some("1".to_string())),
        "case {case:?}: expected the held message to be reported in flight"
    );

    // ... and the other node's worker, long-polling the same queue, is handed nothing.
    let empty = pass(&emulator, case, &second, &url).await;
    assert_eq!(
        bodies(&empty),
        Vec::<String>::new(),
        "case {case:?}: expected the second worker to be handed nothing while the first holds \
         the message, got {empty}"
    );

    // A handle that is no handle releases nothing, and the wording its refusal carries is Amazon
    // SQS's own, so it is tested in that service's own crate rather than a second time here.

    // The real handle at timeout zero ends the hold, and the SAME message is the one the other
    // node's worker is handed next.
    emulator
        .sqs(
            case,
            "ChangeMessageVisibility",
            &json!({"QueueUrl": url, "ReceiptHandle": handle, "VisibilityTimeout": 0}),
        )
        .await;
    let released = pass(&emulator, case, &second, &url).await;
    assert_eq!(
        bodies(&released),
        vec![BODY.to_string()],
        "case {case:?}: expected the released message to be handed to the second worker, got \
         {released}"
    );
}
