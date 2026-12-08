// SPDX-License-Identifier: CC0-1.0

//! WHERE the resource an ARN-spelled `memoryId` names lives, against where the endpoint the
//! request reached is.
//!
//! THE RULE: `MemoryId` admits either the bare id or the
//! `arn:<partition>:bedrock-agentcore:<region>:<account>:memory/<id>` spelling (source:
//! `smithy_query(query="operation", operation="CreateEvent")`), and an ARN states the REGION
//! and the PARTITION of the resource it names. A request is answered by ONE regional
//! endpoint, so an identifier naming another Region — or another partition — addresses
//! nothing that endpoint serves: it is refused 400 `ValidationException` with
//! "Cross-region calls are not supported. Resource region '<r>' does not match the target
//! service region '<endpoint>'." (and the partition sentence in its place when the partition
//! differs) rather than served from the local container of the same id. The bare spelling
//! states neither, so it is the endpoint's own.
//!
//! It is the IDENTIFIER's rule rather than one operation's, so the rows span the operations
//! of the memory data plane that take a `memoryId` — a read of one event, a listing of a
//! container's sessions, actors and records, a write of an event and a batch create — and,
//! for each, the spelling the request arrived in: the bare id, the ARN of the endpoint's own
//! Region, the ARN of another Region of the same partition, and the ARN of another partition.
//!
//! The endpoint side of each sentence is the endpoint the call REACHED, which is the Region
//! the request was signed for: the same ARN is served at its own Region's endpoint and
//! refused at another's, so one row drives both.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::{create_memory, label};

/// The container every row addresses.
const MEMORY: &str = "scoped-memory-0123456789";

/// The twelve-digit account every ARN below names.
const ACCOUNT: &str = "123456789012";

/// The Region the rows are signed for by default, which is the endpoint they reach.
const REGION: &str = "us-east-1";

/// The emulator, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_memory(&engine, MEMORY);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Send one request, signed for `region` — the credential scope is what says which
/// endpoint of this service the call reached.
async fn send_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.{region}.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// The ARN spelling of the fixture container in `partition` and `region`.
fn memory_arn(partition: &str, region: &str) -> String {
    format!("arn:{partition}:bedrock-agentcore:{region}:{ACCOUNT}:memory/{MEMORY}")
}

/// Every call of the memory data plane one row drives, as `(name, method, path, body)` for
/// the container spelled `memory`.
fn calls(memory: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let spelled = label(memory);
    vec![
        (
            "CreateEvent",
            "POST",
            format!("/memories/{spelled}/events"),
            Some(json!({
                "actorId": "actor-scope",
                "sessionId": "session-scope",
                "eventTimestamp": 1_700_000_000,
                "payload": [{"conversational": {"role": "USER", "content": {"text": "hello"}}}],
            })),
        ),
        (
            "ListActors",
            "POST",
            format!("/memories/{spelled}/actors"),
            Some(json!({})),
        ),
        (
            "ListSessions",
            "POST",
            format!("/memories/{spelled}/actor/{}/sessions", label("actor-scope")),
            Some(json!({})),
        ),
        (
            "ListEvents",
            "POST",
            format!(
                "/memories/{spelled}/actor/{}/sessions/{}",
                label("actor-scope"),
                label("session-scope")
            ),
            Some(json!({})),
        ),
        (
            "ListMemoryRecords",
            "POST",
            format!("/memories/{spelled}/memoryRecords"),
            Some(json!({"namespace": "/scope/desk/"})),
        ),
        (
            "BatchCreateMemoryRecords",
            "POST",
            format!("/memories/{spelled}/memoryRecords/batchCreate"),
            Some(json!({"records": [{
                "requestIdentifier": "scope-1",
                "namespaces": ["/scope/desk/"],
                "content": {"text": "remembered"},
                "timestamp": 1_700_000_000,
            }]})),
        ),
    ]
}

/// RULE: the bare id and the ARN of the endpoint's own Region are served; an ARN of another
/// Region or another partition is refused, with the sentence that names both sides.
#[tokio::test]
async fn a_memory_arn_outside_the_endpoint_is_refused_by_every_memory_call() {
    let router = emulator();

    // (case, the spelling the request carried, the refusal expected of it)
    let rows: Vec<(&str, String, Option<String>)> = vec![
        ("the bare id", MEMORY.to_string(), None),
        (
            "the ARN of the endpoint's own Region",
            memory_arn("aws", REGION),
            None,
        ),
        (
            "the ARN of another Region of the same partition",
            memory_arn("aws", "eu-west-2"),
            Some(format!(
                "Cross-region calls are not supported. Resource region 'eu-west-2' does not \
                 match the target service region '{REGION}'."
            )),
        ),
        (
            "the ARN of the China partition",
            memory_arn("aws-cn", "cn-north-1"),
            Some(
                "Cross-partition calls are not supported. Resource partition 'aws-cn' does not \
                 match the target service partition 'aws'."
                    .to_string(),
            ),
        ),
        (
            "the ARN of the GovCloud partition",
            memory_arn("aws-us-gov", "us-gov-west-1"),
            Some(
                "Cross-partition calls are not supported. Resource partition 'aws-us-gov' does \
                 not match the target service partition 'aws'."
                    .to_string(),
            ),
        ),
    ];

    for (case, spelling, refusal) in rows {
        for (operation, method, path, body) in calls(&spelling) {
            let (status, answered) = send_in(&router, REGION, method, &path, body).await;
            match &refusal {
                None => assert!(
                    (200..300).contains(&status),
                    "case {case:?} on {operation}: expected the call to be served, got {status} \
                     with {answered:?}"
                ),
                Some(expected) => {
                    assert_eq!(
                        (status, error_code(&answered), message(&answered)),
                        (400, "ValidationException", expected.as_str()),
                        "case {case:?} on {operation}: expected 400 ValidationException \
                         {expected:?}, got {status} with {answered:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the endpoint side of the sentence is the endpoint the call REACHED, so the very ARN
/// that is served at its own Region's endpoint is refused at another's — and the GovCloud
/// endpoint names its own partition.
#[tokio::test]
async fn the_refusal_names_the_endpoint_the_call_reached() {
    let router = emulator();
    let own = memory_arn("aws", REGION);
    let read = |memory: &str| {
        (
            "POST".to_string(),
            format!("/memories/{}/actors", label(memory)),
        )
    };

    // (case, the Region the request was signed for, the refusal expected)
    let rows: Vec<(&str, &str, Option<String>)> = vec![
        ("its own Region's endpoint", REGION, None),
        (
            "another Region's endpoint",
            "eu-west-2",
            Some(format!(
                "Cross-region calls are not supported. Resource region '{REGION}' does not \
                 match the target service region 'eu-west-2'."
            )),
        ),
        (
            "a GovCloud endpoint",
            "us-gov-west-1",
            Some(
                "Cross-partition calls are not supported. Resource partition 'aws' does not \
                 match the target service partition 'aws-us-gov'."
                    .to_string(),
            ),
        ),
    ];
    for (case, region, refusal) in rows {
        let (method, path) = read(&own);
        let (status, answered) = send_in(&router, region, &method, &path, Some(json!({}))).await;
        match refusal {
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the call to be served, got {status} with {answered:?}"
            ),
            Some(expected) => assert_eq!(
                (status, error_code(&answered), message(&answered)),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected 400 ValidationException {expected:?}, got {status} \
                 with {answered:?}"
            ),
        }
    }
}
