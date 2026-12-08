// SPDX-License-Identifier: CC0-1.0

//! The WHOLE sequence a consumer of CodeCommit's repository state-change events observes
//! around a write refused for a stale parent — through the WHOLE mounted service set, the
//! one `core/router/src/lib.rs` assembles for the binary.
//!
//! The RULE under test: **on ONE wiring — a rule on the account's default bus whose
//! `EventPattern` pins `source`, `detail-type` and the repository's ARN in `resources`,
//! with an SQS queue as its only target — each ACCEPTED write that leaves the branch
//! pointing somewhere new delivers exactly one envelope naming the class of that write
//! (`referenceCreated` for the write that creates the branch, `referenceUpdated` for one
//! that moves it), the reference both as the BARE name the API takes and as the fully
//! qualified ref a git client sees, and the commit id that same call's own answer
//! reported; the write REFUSED for a `parentCommitId` the branch has moved past delivers
//! none, leaves the tip and the path it named as they were, and leaves the queue with
//! nothing on it — `ApproximateNumberOfMessages` `0` — and the next accepted write on the
//! same wiring delivers its own.**
//!
//! Source for the envelope: the CodeCommit EventBridge events, which the Smithy model does
//! not describe — it models the control plane only. So every value asserted here is one
//! this run's own calls reported: each commit id comes from its own write's answer and the
//! repository's ARN from `CreateRepository`.
//!
//! The sibling suites own the rule's parts over tables of their own:
//! [`crate::codecommit_reference_write_publishes_a_repository_state_change`] owns which
//! envelope each write FACE publishes, and
//! [`crate::codecommit_refused_stale_parent_write_changes_nothing`] owns what a refused
//! write leaves over each face that names `parentCommitId`. What only this suite pins is
//! the SEQUENCE a consumer observes end to end on a single wiring — the
//! created-then-updated discrimination, the silence of the refusal between them, the
//! queue's own reported depth after it, and the accepted write that follows — because a
//! consumer that reacts to pushes reads those in order off one queue and none of them in
//! isolation.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::{authorization, router};

const REGION: &str = "us-west-2";
const CODECOMMIT_TARGET_PREFIX: &str = "CodeCommit_20150413";
const CODECOMMIT_SIGNING_NAME: &str = "codecommit";
const EVENT_SOURCE: &str = "aws.codecommit";
const REPOSITORY_STATE_CHANGE: &str = "CodeCommit Repository State Change";
const REFERENCE_CREATED: &str = "referenceCreated";
const REFERENCE_UPDATED: &str = "referenceUpdated";
const REFS_HEADS: &str = "refs/heads/";
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const BRANCH: &str = "main";
const SEED_FILE: &str = "seed.txt";
const REFUSED_FILE: &str = "refused.txt";
const POLLS: usize = 30;
const WAIT_TIME_SECONDS: u32 = 1;

async fn rpc_answered(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    content_type: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name, REGION))
        .header("content-type", content_type)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

async fn rpc(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    target_prefix: &str,
    content_type: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = rpc_answered(
        router,
        signing_name,
        target_prefix,
        content_type,
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {signing_name} {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

async fn codecommit(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(
        router,
        case,
        CODECOMMIT_SIGNING_NAME,
        CODECOMMIT_TARGET_PREFIX,
        "application/x-amz-json-1.1",
        operation,
        body,
    )
    .await
}

async fn codecommit_answered(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc_answered(
        router,
        CODECOMMIT_SIGNING_NAME,
        CODECOMMIT_TARGET_PREFIX,
        "application/x-amz-json-1.1",
        operation,
        body,
    )
    .await
}

async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        router,
        case,
        "events",
        "AWSEvents",
        "application/x-amz-json-1.1",
        operation,
        body,
    )
    .await
}

async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        router,
        case,
        "sqs",
        "AmazonSQS",
        "application/x-amz-json-1.0",
        operation,
        body,
    )
    .await
}

async fn given_wiring(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = codecommit(
        router,
        case,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    let repository_arn = created["repositoryMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no repositoryMetadata.Arn in {created}"))
        .to_string();
    let queue = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {queue}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": EVENTS_PRINCIPAL },
            "Action": "sqs:SendMessage",
            "Resource": &queue_arn,
        }],
    })
    .to_string();
    sqs(
        router,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": &url, "Attributes": { "Policy": policy } }),
    )
    .await;
    let pattern = json!({
        "source": [EVENT_SOURCE],
        "detail-type": [REPOSITORY_STATE_CHANGE],
        "resources": [&repository_arn],
    });
    events(
        router,
        case,
        "PutRule",
        &json!({ "Name": name, "State": "ENABLED", "EventPattern": pattern.to_string() }),
    )
    .await;
    let targets = events(
        router,
        case,
        "PutTargets",
        &json!({
            "Rule": name,
            "Targets": [{ "Id": format!("{name}-target"), "Arn": &queue_arn }],
        }),
    )
    .await;
    assert_eq!(
        targets["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets reported a failed entry: {targets}"
    );
    (repository_arn, url)
}

async fn drain(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": WAIT_TIME_SECONDS,
        }),
    )
    .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut envelopes = Vec::with_capacity(messages.len());
    for message in &messages {
        let body = message["Body"].as_str().unwrap_or_default();
        envelopes.push(serde_json::from_str::<Value>(body).unwrap_or_else(|error| {
            panic!("case {case:?}: the message body is not an event envelope ({error}): {body}")
        }));
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                router,
                case,
                "DeleteMessage",
                &json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            )
            .await;
        }
    }
    envelopes
}

async fn delivered(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: usize,
) -> Vec<Value> {
    let mut arrived: Vec<Value> = Vec::new();
    for _ in 0..POLLS {
        if arrived.len() >= wanted {
            break;
        }
        arrived.extend(drain(router, case, url).await);
    }
    arrived
}

async fn put_file_answered(
    router: &MultiServiceRouter,
    repository: &str,
    path: &str,
    parent: Option<&str>,
    content: &str,
) -> (u16, Value) {
    let mut body = json!({
        "repositoryName": repository,
        "branchName": BRANCH,
        "filePath": path,
        "fileContent": ::aws_smithy_types::base64::encode(content.as_bytes()),
        "commitMessage": "a revision",
    });
    if let Some(parent) = parent {
        body["parentCommitId"] = json!(parent);
    }
    codecommit_answered(router, "PutFile", &body).await
}

fn assert_event(
    case: &str,
    envelope: &Value,
    repository_arn: &str,
    event: &str,
    commit_id: &str,
) {
    assert_eq!(
        envelope["source"].as_str(),
        Some(EVENT_SOURCE),
        "case {case:?}: source, got {envelope}"
    );
    assert_eq!(
        envelope["detail-type"].as_str(),
        Some(REPOSITORY_STATE_CHANGE),
        "case {case:?}: detail-type, got {envelope}"
    );
    assert_eq!(
        envelope["resources"],
        json!([repository_arn]),
        "case {case:?}: resources, got {envelope}"
    );
    let detail = &envelope["detail"];
    for (member, expected) in [
        ("event", event.to_string()),
        ("referenceName", BRANCH.to_string()),
        ("referenceFullName", format!("{REFS_HEADS}{BRANCH}")),
        ("commitId", commit_id.to_string()),
    ] {
        assert_eq!(
            detail[member].as_str(),
            Some(expected.as_str()),
            "case {case:?}: detail.{member} must be {expected:?}, got {envelope}"
        );
    }
}

/// RULE: on one wiring, each accepted write delivers exactly the envelope it owes, the
/// refused write delivers none and leaves the branch, the path and the queue as they were,
/// and the accepted write after it delivers its own.
#[tokio::test]
async fn the_recorded_sequence_around_a_stale_parent_refusal() {
    let router = router();
    let case = "the recorded sequence";
    let name = "stale-parent-whole-sequence";
    let (repository_arn, url) = given_wiring(&router, case, name).await;

    // 1. the branch-creating write
    let (status, written) = put_file_answered(&router, name, SEED_FILE, None, "seed\n").await;
    assert_eq!(status, 200, "case {case:?}: PutFile #1 got {status} {written}");
    let first = written["commitId"].as_str().unwrap_or_default().to_string();
    let arrived = delivered(&router, case, &url, 1).await;
    assert_eq!(
        arrived.len(),
        1,
        "case {case:?}: the branch-creating write must publish one event, got {arrived:?}"
    );
    assert_event(case, &arrived[0], &repository_arn, REFERENCE_CREATED, &first);

    // 2. the fast-forward
    let (status, written) =
        put_file_answered(&router, name, SEED_FILE, Some(&first), "second\n").await;
    assert_eq!(status, 200, "case {case:?}: PutFile #2 got {status} {written}");
    let second = written["commitId"].as_str().unwrap_or_default().to_string();
    let arrived = delivered(&router, case, &url, 1).await;
    assert_eq!(
        arrived.len(),
        1,
        "case {case:?}: the fast-forward must publish one event, got {arrived:?}"
    );
    assert_event(
        case,
        &arrived[0],
        &repository_arn,
        REFERENCE_UPDATED,
        &second,
    );

    // 3. the refused write
    let (status, refused) =
        put_file_answered(&router, name, REFUSED_FILE, Some(&first), "refused\n").await;
    assert_eq!(
        status, 400,
        "case {case:?}: a stale parent must be refused, got {status} with {refused}"
    );

    // 4. nothing moved
    let branch = codecommit(
        &router,
        case,
        "GetBranch",
        &json!({ "repositoryName": name, "branchName": BRANCH }),
    )
    .await;
    assert_eq!(
        branch["branch"]["commitId"].as_str(),
        Some(second.as_str()),
        "case {case:?}: the branch must still point at the tip, got {branch}"
    );
    let (status, read) = codecommit_answered(
        &router,
        "GetFile",
        &json!({
            "repositoryName": name,
            "commitSpecifier": BRANCH,
            "filePath": REFUSED_FILE,
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the refused path must not exist, got {status} with {read}"
    );
    assert_eq!(
        read["message"].as_str(),
        Some(format!("Could not find path {REFUSED_FILE}").as_str()),
        "case {case:?}: the read must name the path it looked for, got {read}"
    );

    // 5. the queue holds nothing further
    let nothing = drain(&router, case, &url).await;
    assert!(
        nothing.is_empty(),
        "case {case:?}: the refused write must publish nothing, got {nothing:?}"
    );
    let depth = sqs(
        &router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &url, "AttributeNames": ["ApproximateNumberOfMessages"] }),
    )
    .await;
    assert_eq!(
        depth["Attributes"]["ApproximateNumberOfMessages"].as_str(),
        Some("0"),
        "case {case:?}: the queue must report an empty depth, got {depth}"
    );

    // 6. the identical write against the current tip
    let (status, written) =
        put_file_answered(&router, name, REFUSED_FILE, Some(&second), "refused\n").await;
    assert_eq!(status, 200, "case {case:?}: PutFile #4 got {status} {written}");
    let third = written["commitId"].as_str().unwrap_or_default().to_string();
    let arrived = delivered(&router, case, &url, 1).await;
    assert_eq!(
        arrived.len(),
        1,
        "case {case:?}: the accepted write must publish one event, got {arrived:?}"
    );
    assert_event(case, &arrived[0], &repository_arn, REFERENCE_UPDATED, &third);
}
