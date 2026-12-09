// SPDX-License-Identifier: CC0-1.0

//! What a SEND SAYS when it refuses — the wording of each refusal class `SendCommand` models,
//! over tables rather than over the one request a recording happened to make.
//!
//! RULE under test: a refusal carries the error code, the HTTP status and the MESSAGE the
//! service words for THAT class on THAT operation — so a send's document-resolution refusals
//! (a name the endpoint resolves nothing for, a version the resolved document does not hold)
//! carry no message member at all, a send's refusal of a repeated node id carries the fixed
//! sentence for that class, and the refusals a send words about a document it DID resolve carry
//! their own fixed text. The same error class on another operation is worded the way the
//! service words it there: the CANCEL of a command names the node id that was repeated.
//!
//! Every call goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol").
//!
//! The node inventory is seeded through the service's own state, because a node enters it only
//! by REGISTERING and no public API of this service registers one (the sibling `run_command`,
//! `command_history` and `command_cancellation` suites seed it the same way).
//!
//! The rows span what the rule generalises over: which refusal class, which member of the
//! request was at fault, the shape of the repetition, which document and version were named,
//! and which operation resolved the list of node ids.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{
    commands, ComAmazonawsSsmAmazonssmState, ManagedNodeRecord, RESOURCE_TYPE_EC2_INSTANCE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request signs for, deliberately not the emulator's default so a call
/// served here proves the Region came from the request's SigV4 credential scope.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "AmazonSSM";

/// A registered, online EC2 node running Linux.
const LINUX: &str = "i-0abc1234";

/// A second registered, online EC2 node running Linux.
const OTHER: &str = "i-0abc5678";

/// A well-formed node id no node is registered under.
const UNREGISTERED: &str = "i-0dead999";

/// A command document Systems Manager publishes that declares no step precondition, so it runs
/// on every platform, and whose every parameter has a default — so a send of it is refused for
/// what the rows are about and nothing else.
const AGENT: &str = "AWS-UpdateSSMAgent";

/// A second published document, to pin that a refusal about a version does not depend on which
/// document was named.
const SHELL: &str = "AWS-RunShellScript";

/// A router with just this service mounted, and the engine it was mounted on.
fn service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what these tests are about; the router still reads the SigV4
    // credential scope below, which is where the Region comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Call `operation` signed for [`REGION`], returning `(status, body)`.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call_in_region(router, REGION, operation, body).await
}

/// Call `operation` signed for `region`, returning `(status, body)` — so a refusal that words
/// the Region can be read for more than one of them.
async fn call_in_region(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{region}/ssm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    // The error shape travels in `__type`; fold in the header the framework also sets so one
    // accessor reads either.
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The wire error code of a failure body (`__type`, without its namespace).
fn error_code(body: &Value) -> String {
    let rendered = body["__type"].as_str().unwrap_or("<no __type>");
    rendered
        .split('#')
        .next_back()
        .unwrap_or(rendered)
        .to_string()
}

/// The refusal message of a failure body under either casing this service words one in, or
/// `None` where the refusal carries no message member at all.
fn error_message(body: &Value) -> Option<String> {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .map(str::to_string)
}

/// One registered, online node of [`REGION`].
fn register(engine: &Arc<engine::InMemoryEngine>, id: &str) {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut record = ManagedNodeRecord::registering(id, RESOURCE_TYPE_EC2_INSTANCE, at);
    record.properties.platform_type = Some("Linux".to_string());
    record.properties.ping_status = Some("Online".to_string());
    record.tags = BTreeMap::new();
    assert!(
        engine
            .state::<ComAmazonawsSsmAmazonssmState>()
            .lock()
            .insert_managed_node(REGION, record),
        "a seeded node must carry the node id it is stored under"
    );
}

/// RULE: a send that names the same managed node more than once is refused
/// `DuplicateInstanceId` with the fixed sentence that class carries on this operation,
/// whatever the shape of the repetition — while the CANCEL of a command words the same class
/// with the id that was repeated.
#[tokio::test]
async fn a_send_naming_a_node_twice_is_refused_with_the_sends_own_sentence() {
    let (router, engine) = service();
    register(&engine, LINUX);
    register(&engine, OTHER);

    // A command to cancel, so the cancel rows resolve a command of this endpoint.
    let (status, sent) = call(
        &router,
        "SendCommand",
        &json!({"DocumentName": AGENT, "InstanceIds": [LINUX]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the send that mints the command to cancel must be served, got {status} with {sent:?}"
    );
    let command_id = sent["Command"]["CommandId"]
        .as_str()
        .expect("the send must mint a command id")
        .to_string();

    // (case, the operation, the request, the message the refusal carries)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a send naming one node twice",
            "SendCommand",
            json!({"DocumentName": AGENT, "InstanceIds": [LINUX, LINUX]}),
            commands::DUPLICATE_INSTANCE_IDS_NOT_ALLOWED.to_string(),
        ),
        (
            "a send whose repeat sits beside another node",
            "SendCommand",
            json!({"DocumentName": AGENT, "InstanceIds": [OTHER, LINUX, OTHER]}),
            commands::DUPLICATE_INSTANCE_IDS_NOT_ALLOWED.to_string(),
        ),
        (
            "a send naming one node three times",
            "SendCommand",
            json!({
                "DocumentName": SHELL,
                "InstanceIds": [LINUX, LINUX, LINUX],
                "Parameters": {"commands": ["echo repeated"]},
            }),
            commands::DUPLICATE_INSTANCE_IDS_NOT_ALLOWED.to_string(),
        ),
        (
            "a send whose repeated id is of an unregistered node",
            "SendCommand",
            json!({"DocumentName": AGENT, "InstanceIds": [UNREGISTERED, UNREGISTERED]}),
            commands::DUPLICATE_INSTANCE_IDS_NOT_ALLOWED.to_string(),
        ),
        (
            "a cancel naming one node twice",
            "CancelCommand",
            json!({"CommandId": command_id, "InstanceIds": [LINUX, LINUX]}),
            commands::duplicate_instance_id(LINUX),
        ),
        (
            "a cancel whose repeat sits beside another node",
            "CancelCommand",
            json!({"CommandId": command_id, "InstanceIds": [LINUX, OTHER, LINUX]}),
            commands::duplicate_instance_id(LINUX),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, parsed) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {parsed:?}"
        );
        assert_eq!(
            error_code(&parsed),
            "DuplicateInstanceId",
            "case {case:?}: expected DuplicateInstanceId, got {parsed:?}"
        );
        let message = error_message(&parsed);
        assert_eq!(
            message.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE: a notification block is refused `InvalidNotificationConfig` with the sentence the
/// service words for what is wrong with it — the member it needs for a block that asks for
/// notifications and names no topic, and the ARN SHAPE the member requires for one whose
/// `NotificationArn` names anything other than a topic of Amazon Simple Notification Service,
/// whichever other service that ARN belongs to. The shape sentence carries the Region of the
/// endpoint the call was signed for and keeps its account and topic placeholders literal.
#[tokio::test]
async fn a_notification_block_that_names_no_topic_is_refused_for_the_block() {
    let (router, engine) = service();
    register(&engine, LINUX);

    /// What the service answers a block that enables notifications without a topic.
    const REQUIRED: &str = "NotificationArn is a required parameter to enable notification.";

    // What it answers one whose ARN names no Amazon SNS topic: the shape the member requires,
    // in the Region the call reached, with the account and topic left as the placeholders the
    // sentence spells them as.
    let not_valid =
        format!("NotificationArn is invalid, should be arn:aws:sns:{REGION}:<accountId>:<topic>.");

    // (case, the notification block, the message the refusal carries). The rows differ along
    // what the rule generalises over: which half of the block asks for notifications, and which
    // other service's ARN was named as the topic.
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "the events to be notified of, with no topic",
            json!({"NotificationEvents": ["All"]}),
            REQUIRED,
        ),
        (
            "the type of notification, with no topic",
            json!({"NotificationType": "Command"}),
            REQUIRED,
        ),
        (
            "a queue of Amazon SQS as the topic",
            json!({
                "NotificationArn": "arn:aws:sqs:us-west-2:123456789012:command-status",
                "NotificationEvents": ["All"],
            }),
            &not_valid,
        ),
        (
            "a function of AWS Lambda as the topic",
            json!({
                "NotificationArn": "arn:aws:lambda:us-west-2:123456789012:function:on-command",
                "NotificationType": "Invocation",
            }),
            &not_valid,
        ),
        (
            // Nothing else of the block asks for notifications, and the ARN still names no
            // topic to publish to.
            "an ARN of another service alone",
            json!({"NotificationArn": "arn:aws:s3:::command-output"}),
            &not_valid,
        ),
        (
            // Text that is no ARN at all names no topic either, and is told the same shape.
            "a bare topic name as the topic",
            json!({"NotificationArn": "command-status", "NotificationEvents": ["All"]}),
            &not_valid,
        ),
        (
            // Another service's ARN in ANOTHER Region: what the sentence carries is the Region
            // of the endpoint, not the Region read off the value that was refused.
            "a queue of Amazon SQS in another Region",
            json!({"NotificationArn": "arn:aws:sqs:eu-central-1:123456789012:command-status"}),
            &not_valid,
        ),
    ];

    for (case, config, expected) in rows {
        let (status, parsed) = call(
            &router,
            "SendCommand",
            &json!({
                "DocumentName": AGENT,
                "InstanceIds": [LINUX],
                "NotificationConfig": config,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "InvalidNotificationConfig"),
            "case {case:?}: expected HTTP 400 InvalidNotificationConfig, got {status} with \
             {parsed:?}"
        );
        let message = error_message(&parsed);
        assert_eq!(
            message.as_deref(),
            Some(expected),
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The Region in the sentence is the one of the ENDPOINT the call was signed for, not a
    // fixed string and not one read off the value: the same bad ARN signed for another Region
    // is told that Region's shape.
    for region in ["us-west-2", "eu-central-1", "ap-southeast-1"] {
        let expected = format!(
            "NotificationArn is invalid, should be arn:aws:sns:{region}:<accountId>:<topic>."
        );
        let (status, parsed) = call_in_region(
            &router,
            region,
            "SendCommand",
            &json!({
                "DocumentName": AGENT,
                "InstanceIds": [LINUX],
                "NotificationConfig": {
                    "NotificationArn": "arn:aws:sqs:us-west-2:123456789012:command-status",
                    "NotificationEvents": ["All"],
                },
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "InvalidNotificationConfig"),
            "case {region:?}: expected HTTP 400 InvalidNotificationConfig, got {status} with \
             {parsed:?}"
        );
        let message = error_message(&parsed);
        assert_eq!(
            message.as_deref(),
            Some(expected.as_str()),
            "case {region:?}: expected {expected:?}, got {message:?}"
        );
    }

    // A block naming an Amazon SNS topic is served, so the refusals above are about the ARN
    // that was named and not about carrying a notification block at all. Only the VENDOR of the
    // ARN is required (`SNS_TOPIC` in `src/ops/send_command.rs`), so a topic of another Region
    // is a topic too and is served as well.
    for (case, topic) in [
        ("a topic of the Region the call reached", "arn:aws:sns:us-west-2:123456789012:status"),
        ("a topic of another Region", "arn:aws:sns:eu-central-1:123456789012:status"),
    ] {
        let (status, parsed) = call(
            &router,
            "SendCommand",
            &json!({
                "DocumentName": AGENT,
                "InstanceIds": [LINUX],
                "NotificationConfig": {
                    "NotificationArn": topic,
                    "NotificationEvents": ["All"],
                    "NotificationType": "Command",
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a block naming an Amazon SNS topic must be served, got {status} \
             with {parsed:?}"
        );
    }
}

/// RULE: a send's DOCUMENT-RESOLUTION refusals carry the error code alone — a name the
/// endpoint resolves no document for and a version the resolved document does not hold — while
/// the refusals a send words about a document it DID resolve carry that class's own fixed text.
#[tokio::test]
async fn a_send_that_resolves_no_document_or_version_is_refused_with_the_code_alone() {
    let (router, engine) = service();
    register(&engine, LINUX);

    // (case, the request, the error code, the message the refusal carries)
    let rows: Vec<(&str, Value, &str, Option<&str>)> = vec![
        (
            "a version the one-version document does not hold",
            json!({"DocumentName": AGENT, "DocumentVersion": "2", "InstanceIds": [LINUX]}),
            "InvalidDocumentVersion",
            None,
        ),
        (
            "a far higher version of another document",
            json!({"DocumentName": SHELL, "DocumentVersion": "99", "InstanceIds": [LINUX]}),
            "InvalidDocumentVersion",
            None,
        ),
        (
            "a name no document of the endpoint resolves",
            json!({"DocumentName": "No-Such-Document", "InstanceIds": [LINUX]}),
            "InvalidDocument",
            None,
        ),
        (
            // A document the send DID resolve, whose content does not hash to what the request
            // carried: fixed text for that class, naming neither the document nor the hash.
            "a Sha256 hash the resolved document's content does not produce",
            json!({
                "DocumentName": AGENT,
                "DocumentHash": "0".repeat(64),
                "DocumentHashType": "Sha256",
                "InstanceIds": [LINUX],
            }),
            "InvalidDocument",
            Some("Document hash does not match"),
        ),
    ];

    for (case, body, code, expected) in rows {
        let (status, parsed) = call(&router, "SendCommand", &body).await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, code),
            "case {case:?}: expected HTTP 400 {code}, got {status} with {parsed:?}"
        );
        let message = error_message(&parsed);
        assert_eq!(
            message.as_deref(),
            expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The version ALIASES and the one version the document does hold are served, so the
    // refusals above are about the version that was named and not about naming one at all.
    for named in ["$DEFAULT", "$LATEST", "1"] {
        let (status, parsed) = call(
            &router,
            "SendCommand",
            &json!({"DocumentName": AGENT, "DocumentVersion": named, "InstanceIds": [LINUX]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {named:?}: a version the document holds must be served, got {status} with \
             {parsed:?}"
        );
    }
}
