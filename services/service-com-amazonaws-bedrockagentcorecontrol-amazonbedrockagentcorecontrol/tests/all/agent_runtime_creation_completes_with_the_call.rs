// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHEN a created agent runtime is ready to be invoked.
//!
//! RULE: the provisioning `CreateAgentRuntime` starts is complete when the call answers. The
//! create itself answers with the status it ENTERED (`CREATING`, the 202 the model binds it
//! at), and the FIRST read of that runtime — with no wait, no poll and no second look — reports
//! `READY` with no `failureReason`, so every call that needs a settled runtime is served from
//! then on. The endpoint the create establishes is ready with it, which is what makes the
//! runtime invocable from that answer onward.
//!
//! The rows span what the rule generalises over: which artifact the runtime is deployed from
//! (a container image, code in object storage under a key and under a prefix), which managed
//! runtime and how many entry points that code names, which optional configuration the request
//! carries, and which operation does the reading (`GetAgentRuntime`, `ListAgentRuntimes`,
//! `ListAgentRuntimeVersions` and the read of the endpoint the create established), since the
//! status one runtime reports cannot differ between two answers that carry it.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The execution role every create in this suite names, inside `RoleArn`'s own pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRuntimeRole";

/// The reserved name of the endpoint a create establishes, which a client invokes the runtime
/// through without creating one of its own.
const MANAGED_ENDPOINT: &str = "DEFAULT";

/// The version a create publishes.
const FIRST_VERSION: &str = "1";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The status an answer reports, or a description of the answer when it carries none.
fn status_of(body: &Value) -> String {
    body["status"]
        .as_str()
        .map_or_else(|| format!("<no status in {body}>"), str::to_string)
}

/// A container artifact whose URI satisfies `RuntimeContainerUri`'s ECR pattern.
fn container_artifact(tag: &str) -> Value {
    json!({"containerConfiguration": {
        "containerUri": format!("public.ecr.aws/agentcore/demo:{tag}")
    }})
}

/// A code artifact: `CodeConfiguration` takes `code`, a `runtime` from
/// `AgentManagedRuntimeType` (source: smithy_query query="shape"
/// shape="AgentManagedRuntimeType", values PYTHON_3_10 | PYTHON_3_11 | PYTHON_3_12 |
/// PYTHON_3_13 | PYTHON_3_14 | NODE_22) and 1..2 entry points.
fn code_artifact(prefix: &str, runtime: &str, entry_points: &[&str]) -> Value {
    json!({"codeConfiguration": {
        "code": {"s3": {"bucket": "agentcore-artifacts", "prefix": prefix}},
        "runtime": runtime,
        "entryPoint": entry_points,
    }})
}

/// The create requests the rule is asserted over. The rows differ along the artifact the
/// runtime is deployed from, the managed runtime and entry points its code names, and which
/// optional configuration the request carries.
fn create_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a container image, required members only",
            json!({
                "agentRuntimeName": "ready_container_agent",
                "agentRuntimeArtifact": container_artifact("v1"),
                "roleArn": ROLE_ARN,
            }),
        ),
        (
            "a code package at one key, on a public network",
            json!({
                "agentRuntimeName": "ready_code_agent",
                "agentRuntimeArtifact": code_artifact(
                    "code/agent.zip", "PYTHON_3_13", &["agent.py"],
                ),
                "roleArn": ROLE_ARN,
                "networkConfiguration": {"networkMode": "PUBLIC"},
                "protocolConfiguration": {"serverProtocol": "HTTP"},
            }),
        ),
        (
            "a code package under a prefix, two entry points, MCP",
            json!({
                "agentRuntimeName": "ready_prefix_agent",
                "agentRuntimeArtifact": code_artifact(
                    "agents/demo/", "PYTHON_3_12", &["main.py", "handler"],
                ),
                "roleArn": ROLE_ARN,
                "description": "an agent built from code stored under a prefix",
                "protocolConfiguration": {"serverProtocol": "MCP"},
            }),
        ),
        (
            "a code package on another managed runtime, with its environment",
            json!({
                "agentRuntimeName": "ready_node_agent",
                "agentRuntimeArtifact": code_artifact(
                    "code/node-agent.zip", "NODE_22", &["index.js"],
                ),
                "roleArn": ROLE_ARN,
                "environmentVariables": {"LOG_LEVEL": "debug", "TIER": "2"},
                "lifecycleConfiguration": {"idleRuntimeSessionTimeout": 60},
                "tags": {"team": "agents"},
            }),
        ),
    ]
}

/// RULE: the create answers with the status it entered, and the first read reports READY.
#[tokio::test]
async fn a_created_runtime_is_ready_on_its_first_read() {
    let router = router();

    for (case, request) in create_cases() {
        let (status, created) = send(&router, "PUT", "/runtimes/", Some(&request)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from CreateAgentRuntime, got {status} ({created})"
        );
        // The status the call ENTERED: the create accepts the provisioning, it does not
        // report the runtime as a read of it does.
        assert_eq!(
            status_of(&created),
            "CREATING",
            "case {case:?}: the create answers with the status it entered, got {created}"
        );
        let id = created["agentRuntimeId"]
            .as_str()
            .expect("a created runtime reports its id")
            .to_string();

        // The FIRST read: no wait, no poll, no second look.
        let (status, read) = send(&router, "GET", &format!("/runtimes/{id}/"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetAgentRuntime, got {status} ({read})"
        );
        assert_eq!(
            status_of(&read),
            "READY",
            "case {case:?}: the first read of a new runtime reports READY, got {read}"
        );
        assert!(
            read["failureReason"].is_null(),
            "case {case:?}: a runtime that came up carries no failureReason, got {}",
            read["failureReason"]
        );
        assert_eq!(
            read["agentRuntimeVersion"].as_str(),
            Some(FIRST_VERSION),
            "case {case:?}: the read resolves to the version the create published, got {read}"
        );

        // A second read reports the same thing: a read changes nothing.
        let (_, again) = send(&router, "GET", &format!("/runtimes/{id}/"), None).await;
        assert_eq!(
            again, read,
            "case {case:?}: expected a second read to report the same runtime, got {again}"
        );

        // The listing of versions reports the same status for the version the create
        // published: one runtime cannot be ready to one reader and not to another.
        let (status, versions) =
            send(&router, "POST", &format!("/runtimes/{id}/versions/"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListAgentRuntimeVersions, got {status} \
             ({versions})"
        );
        assert_eq!(
            versions["agentRuntimes"]
                .as_array()
                .map(|held| held.iter().map(status_of).collect::<Vec<_>>()),
            Some(vec!["READY".to_string()]),
            "case {case:?}: the version listing reports the runtime READY too, got {versions}"
        );

        // And so does the listing of the account's runtimes.
        let (status, listed) = send(&router, "POST", "/runtimes/", None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListAgentRuntimes, got {status} ({listed})"
        );
        let summary = listed["agentRuntimes"]
            .as_array()
            .expect("the listing carries the account's runtimes")
            .iter()
            .find(|summary| summary["agentRuntimeId"].as_str() == Some(id.as_str()))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            status_of(&summary),
            "READY",
            "case {case:?}: the listing reports the runtime READY too, got {listed}"
        );

        // The endpoint the create ESTABLISHED is ready with the runtime: that is what a
        // client addresses an invocation to, so a runtime ready behind an endpoint that is
        // not would be no runtime a caller can use.
        let (status, endpoint) = send(
            &router,
            "GET",
            &format!("/runtimes/{id}/runtime-endpoints/{MANAGED_ENDPOINT}/"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetAgentRuntimeEndpoint, got {status} \
             ({endpoint})"
        );
        assert_eq!(
            (
                status_of(&endpoint),
                endpoint["liveVersion"].as_str().unwrap_or_default().to_string()
            ),
            ("READY".to_string(), FIRST_VERSION.to_string()),
            "case {case:?}: the endpoint the create established serves the version it \
             published, got {endpoint}"
        );
    }
}

/// RULE, on the replay path: a repeated `clientToken` answers with the result that token first
/// produced — the status that create ENTERED — while a read of the runtime it minted goes on
/// reporting what the runtime is.
#[tokio::test]
async fn a_replayed_create_answers_with_the_status_that_create_entered() {
    let router = router();
    let request = json!({
        "agentRuntimeName": "replayed_ready_agent",
        "agentRuntimeArtifact": code_artifact("code/agent.zip", "PYTHON_3_13", &["agent.py"]),
        "roleArn": ROLE_ARN,
        // `ClientToken` is 33..256 characters (source: smithy_query query="operation"
        // operation="CreateAgentRuntime").
        "clientToken": "cccccccccccccccccccccccccccccccccc",
    });

    let (status, created) = send(&router, "PUT", "/runtimes/", Some(&request)).await;
    assert_eq!(
        status, 202,
        "the runtime this case replays is created, got {status} ({created})"
    );
    let id = created["agentRuntimeId"]
        .as_str()
        .expect("a created runtime reports its id")
        .to_string();

    let (status, read) = send(&router, "GET", &format!("/runtimes/{id}/"), None).await;
    assert_eq!(
        (status, status_of(&read)),
        (200, "READY".to_string()),
        "the runtime the token minted reads back READY, got {status} ({read})"
    );

    let (status, replayed) = send(&router, "PUT", "/runtimes/", Some(&request)).await;
    assert_eq!(
        status, 202,
        "case \"a replayed clientToken\": expected HTTP 202, got {status} ({replayed})"
    );
    assert_eq!(
        replayed, created,
        "case \"a replayed clientToken\": expected the answer the token first produced, got \
         {replayed}"
    );
}
