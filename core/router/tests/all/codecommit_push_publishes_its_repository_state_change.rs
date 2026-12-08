// SPDX-License-Identifier: CC0-1.0

//! A `git push` that moves a reference reaches an EventBridge rule's Amazon SQS target —
//! through the WHOLE mounted service set, the one `core/router/src/lib.rs` assembles for
//! the binary.
//!
//! The RULE under test: **a CodeCommit write that is ACCEPTED and leaves a branch
//! reference pointing somewhere new publishes one event onto the account's DEFAULT
//! EventBridge bus, whatever FACE of the service made it — the control plane's commit
//! operations and the git transport's push alike — as `source` `aws.codecommit` with
//! `detail-type` `CodeCommit Repository State Change`, carrying the repository's ARN as
//! the only entry of `resources` and a `detail` that names the class of the write
//! (`referenceCreated` for a reference the repository did not hold, `referenceUpdated` for
//! one that moved, `referenceDeleted` for one it no longer holds), the reference both as
//! the BARE name the API takes and as the fully qualified ref a git client sees,
//! `referenceType` `branch`, the commit the reference now points at and the commit it
//! pointed at before where it had one. A write the service REFUSES moves no reference, so
//! it publishes nothing, and a write that moves no BRANCH — a tag — publishes nothing
//! either.**
//!
//! Source for the envelope: the CodeCommit EventBridge events, which the Smithy model does
//! not describe — it models the control plane only. So every value asserted here is
//! asserted against what this run's own calls reported: the commit ids come from the
//! `PutFile` answers the pushes then move references to, and the repository's ARN and name
//! from `CreateRepository`.
//!
//! [`crate::codecommit_reference_write_publishes_a_repository_state_change`] owns the same
//! rule for the control plane's write faces. This suite is the one that pins it for the
//! GIT TRANSPORT, which is served through a synchronous framework hook that is handed no
//! callback of its own: a push that moved a reference and published nothing is exactly the
//! silent half of the rule, and it is observable only with CodeCommit, IAM (which mints
//! the git credential the push authenticates with), EventBridge and Amazon SQS all
//! mounted, so the suite lives here rather than in any one of them.
//!
//! The rows differ along exactly what the rule generalises over: the CLASS of the push (a
//! branch created, a branch moved, a branch removed), the kind of reference written (a
//! branch, a tag) and whether the push is accepted at all.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::{authorization, router};
use crate::query_wire::{element, form_encode};

/// The Region the whole wiring lives in: the repository, the bus, the rule and its queue.
const REGION: &str = "us-west-2";

/// CodeCommit's `X-Amz-Target` prefix and its signing name.
const CODECOMMIT_TARGET_PREFIX: &str = "CodeCommit_20150413";
const CODECOMMIT_SIGNING_NAME: &str = "codecommit";

/// IAM's signing name and awsQuery API version, and the service principal a CodeCommit
/// HTTPS git credential is minted for.
const IAM_SIGNING_NAME: &str = "iam";
const IAM_API_VERSION: &str = "2010-05-08";
const GIT_CREDENTIAL_SERVICE: &str = "codecommit.amazonaws.com";

/// What the envelope says about itself, spelled out here rather than imported from the
/// service crate, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.codecommit";
const REPOSITORY_STATE_CHANGE: &str = "CodeCommit Repository State Change";

/// The `detail.event` of each class of reference write.
const REFERENCE_CREATED: &str = "referenceCreated";
const REFERENCE_UPDATED: &str = "referenceUpdated";
const REFERENCE_DELETED: &str = "referenceDeleted";

/// The `detail.referenceType` of a reference under `refs/heads/`.
const REFERENCE_TYPE_BRANCH: &str = "branch";

/// The prefixes that qualify a branch and a tag name as git references.
const REFS_HEADS: &str = "refs/heads/";
const REFS_TAGS: &str = "refs/tags/";

/// git's null object name: what a ref update carries for a reference that points at
/// nothing, which is what a push asks a deletion with and what the event of a REMOVED
/// reference names as the commit it points at now.
const NULL_COMMIT: &str = "0000000000000000000000000000000000000000";

/// The service principal EventBridge delivers to a queue target as, which is what that
/// queue's own resource policy has to allow.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// The branch the control plane's own commits are written on, the branch the pushes write,
/// and the tag one row pushes.
const WORK: &str = "work";
const RELEASE: &str = "release";
const TAG: &str = "v1";

/// How many times a leg looks at a queue before calling an envelope undelivered, and the
/// long poll each look makes.
///
/// The loop ends as soon as the envelopes are there, so a fast machine never spends the
/// budget and a loaded one is not failed by it.
const POLLS: usize = 30;
const WAIT_TIME_SECONDS: u32 = 1;

/// One `X-Amz-Target` RPC call, with whatever status it answered.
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

/// The same call, which must answer 200.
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

/// One CodeCommit call that must answer 200.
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

/// One EventBridge call that must answer 200.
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

/// One Amazon SQS call that must answer 200.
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

/// One IAM call (`awsQuery`) that must answer 200, as its XML text.
async fn iam(router: &MultiServiceRouter, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{IAM_SIGNING_NAME}.amazonaws.com"))
        .header("authorization", authorization(IAM_SIGNING_NAME, REGION))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from IAM {action}, got {status} with {text}"
    );
    text
}

/// The `Authorization` a git client sends: the HTTPS git credential IAM minted, presented
/// as HTTP Basic credentials.
///
/// Minted through IAM's own API for a fresh user the account grants both git actions, so
/// the push below authenticates with a pair the account really issued rather than one this
/// suite made up.
async fn given_git_credentials(router: &MultiServiceRouter, case: &str, user: &str) -> String {
    iam(router, case, "CreateUser", &[("UserName", user)]).await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["codecommit:GitPull", "codecommit:GitPush"],
            "Resource": "*",
        }],
    })
    .to_string();
    iam(
        router,
        case,
        "PutUserPolicy",
        &[
            ("UserName", user),
            ("PolicyName", "git-access"),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    let created = iam(
        router,
        case,
        "CreateServiceSpecificCredential",
        &[("UserName", user), ("ServiceName", GIT_CREDENTIAL_SERVICE)],
    )
    .await;
    let name = element(&created, "ServiceUserName");
    let password = element(&created, "ServicePassword");
    format!(
        "Basic {}",
        aws_smithy_types::base64::encode(format!("{name}:{password}").as_bytes())
    )
}

/// One pkt-line carrying `payload`: four hex length digits, the length counting themselves.
fn pkt(payload: &str) -> Vec<u8> {
    let mut out = format!("{:04x}", payload.len() + 4).into_bytes();
    out.extend_from_slice(payload.as_bytes());
    out
}

/// A push asking to move `reference` from `old` to `new`, presented with `credentials`
/// exactly as a git client presents them: no SigV4, no `X-Amz-Target`, the `Host` of the
/// clone URL the client was handed.
///
/// It carries NO packfile: every object it names was written through the control plane
/// already, which is what a push of objects the remote holds sends.
async fn push(
    router: &MultiServiceRouter,
    clone_url: &str,
    credentials: &str,
    old: &str,
    new: &str,
    reference: &str,
) -> (u16, String) {
    let mut body = pkt(&format!("{old} {new} {reference}\0report-status"));
    body.extend_from_slice(b"0000");
    let host = clone_url
        .split_once("://")
        .map_or(clone_url, |(_scheme, authority)| authority)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("{clone_url}/git-receive-pack"))
        .header("host", host)
        .header("user-agent", "git/2.43.0")
        .header("authorization", credentials)
        .header("content-type", "application/x-git-receive-pack-request")
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Every envelope waiting on the queue at `url`, deleting what it hands over so a later
/// look reads only what arrived since.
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

/// Poll the queue at `url` until `wanted` envelopes have arrived or the looks run out.
///
/// The leg waits for the ENVELOPES rather than for a span: one not delivered yet is looked
/// for again, and one that is never delivered leaves the collection short, which is what
/// the caller asserts on.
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

/// The repository every row pushes to, the queue its events are read off and the git
/// credential the pushes present.
struct Wiring {
    repository: String,
    repository_arn: String,
    clone_url: String,
    queue_url: String,
    credentials: String,
    /// The two commits the control plane wrote on [`WORK`], oldest first: what the pushes
    /// then point references at.
    first: String,
    second: String,
}

/// A repository with two commits on [`WORK`], a queue carrying the grant a rule's target
/// needs, an ENABLED rule pinned to that repository's ARN with the queue as its only
/// target, and a git credential the account issued.
///
/// The control plane's own two commits publish their own envelopes; they are drained here,
/// so what each row then reads off the queue is what its PUSH published.
async fn given_wiring(router: &MultiServiceRouter, case: &str, name: &str) -> Wiring {
    let created = codecommit(
        router,
        case,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    let metadata = &created["repositoryMetadata"];
    let repository_arn = metadata["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no repositoryMetadata.Arn in {created}"))
        .to_string();
    let clone_url = metadata["cloneUrlHttp"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no repositoryMetadata.cloneUrlHttp in {created}"))
        .to_string();

    let queue = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let queue_url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {queue}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &queue_url, "AttributeNames": ["QueueArn"] }),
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
        &json!({ "QueueUrl": &queue_url, "Attributes": { "Policy": policy } }),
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

    let credentials = given_git_credentials(router, case, name).await;

    let first = put_file(router, case, name, None, "seed\n").await;
    let second = put_file(router, case, name, Some(&first), "the next commit\n").await;
    // The control plane's own envelopes, so each row reads only what its push published.
    let control = delivered(router, case, &queue_url, 2).await;
    assert_eq!(
        control.len(),
        2,
        "case {case:?}: the control plane's two commits must publish two envelopes, got \
         {control:?}"
    );

    Wiring {
        repository: name.to_string(),
        repository_arn,
        clone_url,
        queue_url,
        credentials,
        first,
        second,
    }
}

/// A `PutFile` on [`WORK`] that must be accepted; answers the commit id it reported.
async fn put_file(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    parent: Option<&str>,
    content: &str,
) -> String {
    let mut body = json!({
        "repositoryName": repository,
        "branchName": WORK,
        "filePath": "README.md",
        "fileContent": ::aws_smithy_types::base64::encode(content.as_bytes()),
        "commitMessage": "a revision",
    });
    if let Some(parent) = parent {
        body["parentCommitId"] = json!(parent);
    }
    let written = codecommit(router, case, "PutFile", &body).await;
    written["commitId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no commitId in {written}"))
        .to_string()
}

/// What the envelope of one accepted push must say, read off this run's own calls.
struct Published<'a> {
    repository: &'a str,
    repository_arn: &'a str,
    /// The class of the write, the commit the reference points at now, and the commit it
    /// pointed at before where it had one.
    event: &'a str,
    commit_id: &'a str,
    old_commit_id: Option<&'a str>,
}

/// Assert the envelope's own members and the `detail` members this suite reads.
fn assert_envelope(case: &str, envelope: &Value, published: &Published<'_>) {
    for (member, expected) in [
        ("source", EVENT_SOURCE),
        ("detail-type", REPOSITORY_STATE_CHANGE),
        ("region", REGION),
    ] {
        assert_eq!(
            envelope[member].as_str(),
            Some(expected),
            "case {case:?}: {member} must be {expected:?}, got {envelope}"
        );
    }
    assert_eq!(
        envelope["resources"],
        json!([published.repository_arn]),
        "case {case:?}: the repository ARN must be the one resource, got {envelope}"
    );
    let detail = &envelope["detail"];
    for (member, expected) in [
        ("event", published.event.to_string()),
        ("referenceType", REFERENCE_TYPE_BRANCH.to_string()),
        ("referenceName", RELEASE.to_string()),
        ("referenceFullName", format!("{REFS_HEADS}{RELEASE}")),
        ("commitId", published.commit_id.to_string()),
        ("repositoryName", published.repository.to_string()),
    ] {
        assert_eq!(
            detail[member].as_str(),
            Some(expected.as_str()),
            "case {case:?}: detail.{member} must be {expected:?}, got {envelope}"
        );
    }
    assert_eq!(
        detail["oldCommitId"].as_str(),
        published.old_commit_id,
        "case {case:?}: detail.oldCommitId must be {:?}, got {envelope}",
        published.old_commit_id
    );
    // A push authenticates with git credentials rather than with a caller's own, so the
    // write is attributed to nobody and the member is left out rather than published
    // empty.
    assert!(
        detail.get("callerUserArn").is_none(),
        "case {case:?}: a push names no caller identity, got {envelope}"
    );
}

/// RULE: an accepted push that leaves a BRANCH pointing somewhere new publishes the one
/// envelope that write owes — the class of the write, the reference in both of its forms,
/// the commit it points at now and the one it pointed at before — and a push that writes
/// no branch, or that the service refuses, publishes nothing.
#[tokio::test]
async fn a_push_that_moves_a_reference_publishes_its_repository_state_change() {
    let router = router();
    let case = "a push over the git transport";
    let wiring = given_wiring(&router, case, "push-publishes-its-state-change").await;

    // The branch the push CREATES: the repository did not hold `release` before.
    let created_case = "a push that creates a branch";
    let (status, report) = push(
        &router,
        &wiring.clone_url,
        &wiring.credentials,
        NULL_COMMIT,
        &wiring.first,
        &format!("{REFS_HEADS}{RELEASE}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {created_case:?}: the push must be accepted, got {status} with {report}"
    );
    assert!(
        report.contains(&format!("ok {REFS_HEADS}{RELEASE}")),
        "case {created_case:?}: the status report must accept the ref, got {report:?}"
    );
    let arrived = delivered(&router, created_case, &wiring.queue_url, 1).await;
    assert_eq!(
        arrived.len(),
        1,
        "case {created_case:?}: the push must publish exactly one envelope, got {arrived:?}"
    );
    assert_envelope(
        created_case,
        &arrived[0],
        &Published {
            repository: &wiring.repository,
            repository_arn: &wiring.repository_arn,
            event: REFERENCE_CREATED,
            commit_id: &wiring.first,
            old_commit_id: None,
        },
    );

    // The same branch MOVED: a reference the repository already held, so the envelope
    // names the commit it pointed at before.
    let updated_case = "a push that moves a branch it already held";
    let (status, report) = push(
        &router,
        &wiring.clone_url,
        &wiring.credentials,
        &wiring.first,
        &wiring.second,
        &format!("{REFS_HEADS}{RELEASE}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {updated_case:?}: the push must be accepted, got {status} with {report}"
    );
    let arrived = delivered(&router, updated_case, &wiring.queue_url, 1).await;
    assert_eq!(
        arrived.len(),
        1,
        "case {updated_case:?}: the push must publish exactly one envelope, got {arrived:?}"
    );
    assert_envelope(
        updated_case,
        &arrived[0],
        &Published {
            repository: &wiring.repository,
            repository_arn: &wiring.repository_arn,
            event: REFERENCE_UPDATED,
            commit_id: &wiring.second,
            old_commit_id: Some(&wiring.first),
        },
    );

    // A push the service REFUSES: the `old` it names is not where the reference stands,
    // so git's own "fetch first" — and nothing is published for it.
    let refused_case = "a push naming an old value the reference has moved past";
    let (status, report) = push(
        &router,
        &wiring.clone_url,
        &wiring.credentials,
        &wiring.first,
        &wiring.first,
        &format!("{REFS_HEADS}{RELEASE}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {refused_case:?}: the status report is the answer, got {status} with {report}"
    );
    assert!(
        report.contains(&format!("ng {REFS_HEADS}{RELEASE}")),
        "case {refused_case:?}: the status report must refuse the ref, got {report:?}"
    );
    let nothing = drain(&router, refused_case, &wiring.queue_url).await;
    assert!(
        nothing.is_empty(),
        "case {refused_case:?}: a refused push must publish nothing, got {nothing:?}"
    );

    // A TAG: a reference the control plane does not read and no `referenceType` names, so
    // the push writes it and publishes nothing.
    let tag_case = "a push that writes a tag";
    let (status, report) = push(
        &router,
        &wiring.clone_url,
        &wiring.credentials,
        NULL_COMMIT,
        &wiring.second,
        &format!("{REFS_TAGS}{TAG}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {tag_case:?}: the push must be accepted, got {status} with {report}"
    );
    assert!(
        report.contains(&format!("ok {REFS_TAGS}{TAG}")),
        "case {tag_case:?}: the status report must accept the ref, got {report:?}"
    );
    let nothing = drain(&router, tag_case, &wiring.queue_url).await;
    assert!(
        nothing.is_empty(),
        "case {tag_case:?}: a tag write publishes no branch event, got {nothing:?}"
    );

    // The branch REMOVED: the reference the repository no longer holds, published as the
    // null object name it points at now beside the commit it held.
    let deleted_case = "a push that removes a branch";
    let (status, report) = push(
        &router,
        &wiring.clone_url,
        &wiring.credentials,
        &wiring.second,
        NULL_COMMIT,
        &format!("{REFS_HEADS}{RELEASE}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {deleted_case:?}: the push must be accepted, got {status} with {report}"
    );
    let arrived = delivered(&router, deleted_case, &wiring.queue_url, 1).await;
    assert_eq!(
        arrived.len(),
        1,
        "case {deleted_case:?}: the push must publish exactly one envelope, got {arrived:?}"
    );
    assert_envelope(
        deleted_case,
        &arrived[0],
        &Published {
            repository: &wiring.repository,
            repository_arn: &wiring.repository_arn,
            event: REFERENCE_DELETED,
            commit_id: NULL_COMMIT,
            old_commit_id: Some(&wiring.second),
        },
    );

    // And the branch really is gone: the event is backed by what a later read reports.
    let (status, read) = rpc_answered(
        &router,
        CODECOMMIT_SIGNING_NAME,
        CODECOMMIT_TARGET_PREFIX,
        "application/x-amz-json-1.1",
        "GetBranch",
        &json!({ "repositoryName": &wiring.repository, "branchName": RELEASE }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {deleted_case:?}: the removed branch must not be readable, got {status} with \
         {read}"
    );
}
