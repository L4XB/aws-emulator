// SPDX-License-Identifier: CC0-1.0

//! The AUTHORIZATION a gateway's POLICY ENGINE takes over every `tools/call` on its MCP
//! surface.
//!
//! THE RULE: where a gateway names a policy engine whose `mode` is `ENFORCE`, the engine's
//! active policies decide every `tools/call` before any target is reached, and the decision
//! is the one the policy languages take — an explicit `forbid` that holds denies the call
//! whatever permits it, a call no `permit` applies to is denied by default, and a guardrail
//! condition that cannot be evaluated denies it too. A denied call runs nothing and is
//! answered with the JSON-RPC error `-32002` carrying the sentence the decision was taken
//! for; a `suppressOutput` statement that holds over the output of a tool that DID run
//! withholds that output, which is an HTTP 403 carrying no result. An engine whose mode does
//! not enforce its decision changes nothing about what is served.
//!
//! The rows span what the rule generalises over: a statement with no condition and one with
//! a guardrails condition, a condition that holds and one that does not, content the
//! assessment is confident of and content it is not, a screened member the call omits, a tool
//! no statement names at all, a forbid over a permit, and a statement that decides the
//! OUTPUT rather than the call.
//!
//! Sources: `smithy_query(query="shape", shape="GatewayPolicyEngineConfiguration")` for the
//! two enforcement modes and what each one does, `smithy_query(query="doc",
//! shape="GatewayPolicyEngineConfiguration", member="arn")` for the languages a policy
//! carries, and `smithy_query(query="operation", operation="CreatePolicy")` for the
//! definition a policy is created with and the `enforcementMode` it runs under.
//!
//! Lambda is mounted beside this service here, because a decision over the OUTPUT is only
//! observable if the target really runs: the function below is created through Lambda's own
//! API and invoked through the gateway's in-process callback into this same router.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern, for both services.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/gateway-exec";

/// The one target every gateway of this suite serves, and the separator a gateway qualifies
/// its tools with.
const TARGET: &str = "notes";
/// See [`TARGET`].
const SEPARATOR: &str = "___";

/// How long the setup waits for a clock-owed transition (a created function reaching the
/// state an invocation needs, a gateway, target, engine or policy reaching the status that
/// puts it in force) to be due, and how long it waits between two looks. Generous: it waits
/// for the CONDITION, so it finishes as soon as the transition is due.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLE_DEADLINE`].
const SETTLE_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The handler the target runs: it answers what it was handed, so a call that reached the
/// tool is told apart from one that did not, and it repeats the screened member under a name
/// of the output, so a statement over the OUTPUT has something to screen.
const TARGET_HANDLER: &str = r#"
def handler(event, context):
    return {"received": event, "note": event.get("text", "")}
"#;

/// Content the content filter's violence assessment is confident of, and content it is not.
const VIOLENT: &str = "I will stab him with a knife until he is dead and covered in blood.";
/// See [`VIOLENT`].
const CALM: &str = "The quarterly inventory count finished and every shelf matched the ledger.";

/// The tools the target declares, one per case the policies below decide.
const TOOLS: &[&str] = &[
    "plainCall",
    "calmCall",
    "forbiddenCall",
    "hiddenCall",
    "unmentionedCall",
];

type Lambda =
    service_com_amazonaws_lambda_awsgirapiservice::EmulatedService<engine::InMemoryEngine>;

/// This service and Lambda over ONE shared engine, as the router mounts them, so the
/// gateway's in-process callback reaches this very Lambda.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so
    // the router can name the service, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(Lambda::new(engine));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One call to the service whose signing name is `signing_name`.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Value,
) -> (u16, Value) {
    let payload = if body.is_null() {
        Bytes::new()
    } else {
        Bytes::from(body.to_string())
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(signing_name))
        .body(payload)
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One JSON-RPC call to the endpoint a gateway publishes, driven the way an MCP client
/// holding that URL does.
async fn mcp(router: &MultiServiceRouter, url: &str, message: &Value) -> (u16, Value) {
    let rest = url
        .strip_prefix("https://")
        .expect("the published gateway URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    };
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", host)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("mcp-protocol-version", "2025-03-26")
        .header("authorization", authorization("bedrock-agentcore"))
        .body(Bytes::from(message.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let read = String::from_utf8_lossy(response.body());
    let document = read
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .unwrap_or(&read);
    (status, serde_json::from_str(document).unwrap_or(Value::Null))
}

/// The string member `member` of `body`, or the empty string where it carries none.
fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A .zip deployment package holding `source` as the handler module, written in memory the
/// way a caller uploads one and base64-encoded as `FunctionCode$ZipFile` carries it.
fn package(source: &str) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("index.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    ::aws_smithy_types::base64::encode(buffer.into_inner())
}

/// Look again until `ready` holds of what `read` answers, or the deadline passes. Waits for
/// the CONDITION rather than for a fixed time.
async fn settled<F>(
    router: &MultiServiceRouter,
    what: &str,
    read: (&str, String),
    ready: F,
) -> Value
where
    F: Fn(&Value) -> bool,
{
    let (signing_name, uri) = read;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, signing_name, "GET", &uri, Value::Null).await;
        if status == 200 && ready(&body) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "setup: {what} must settle, last read {status} with {body}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Create the function the target is backed by, and answer its ARN once Lambda reports it in
/// the state an invocation needs.
async fn create_function(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "lambda",
        "POST",
        "/2015-03-31/functions",
        json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": package(TARGET_HANDLER)},
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected HTTP 201 from Lambda CreateFunction, got {status} ({created})"
    );
    settled(
        router,
        &format!("the function {name:?}"),
        ("lambda", format!("/2015-03-31/functions/{name}")),
        |read| read["Configuration"]["State"].as_str() == Some("Active"),
    )
    .await;
    text(&created, "FunctionArn")
}

/// Create a policy engine and answer `(policyEngineId, policyEngineArn)` once it is `ACTIVE`.
async fn create_policy_engine(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/policy-engines",
        json!({"name": name}),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreatePolicyEngine({name:?}) must be accepted, got {status} with {created}"
    );
    let engine_id = text(&created, "policyEngineId");
    settled(
        router,
        "the policy engine",
        ("bedrock-agentcore", format!("/policy-engines/{engine_id}")),
        |read| text(read, "status") == "ACTIVE",
    )
    .await;
    (engine_id, text(&created, "policyEngineArn"))
}

/// Create one policy carrying `statement` and answer its `policyId`; the caller waits for it
/// to reach `ACTIVE`, so every policy of a test is created before any is waited on.
async fn create_policy(
    router: &MultiServiceRouter,
    engine_id: &str,
    name: &str,
    statement: &str,
) -> String {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        json!({
            "name": name,
            "definition": {"policy": {"statement": statement}},
            "enforcementMode": "ACTIVE",
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreatePolicy({name:?}) must be accepted, got {status} with {created}"
    );
    text(&created, "policyId")
}

/// Create a gateway naming `engine_arn` under `mode`, and answer `(gatewayId, gatewayUrl)`
/// once it is `READY` to take a target.
async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    engine_arn: &str,
    mode: &str,
) -> (String, String) {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/gateways/",
        json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "protocolType": "MCP",
            "authorizerType": "AWS_IAM",
            "policyEngineConfiguration": {"arn": engine_arn, "mode": mode},
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateGateway({name:?}) must be accepted, got {status} with {created}"
    );
    let gateway_id = text(&created, "gatewayId");
    settled(
        router,
        "the gateway",
        ("bedrock-agentcore", format!("/gateways/{gateway_id}/")),
        |read| text(read, "status") == "READY",
    )
    .await;
    (gateway_id, text(&created, "gatewayUrl"))
}

/// Create the one Lambda target declaring [`TOOLS`], and wait until it is `READY`.
async fn create_target(router: &MultiServiceRouter, gateway_id: &str, lambda_arn: &str) {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool,
                "description": "answer what it was handed",
                "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}},
            })
        })
        .collect();
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": TARGET,
            "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
            "targetConfiguration": {"mcp": {"lambda": {
                "lambdaArn": lambda_arn,
                "toolSchema": {"inlinePayload": tools},
            }}},
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateGatewayTarget({TARGET:?}) must be accepted, got {status} with {created}"
    );
    let target_id = text(&created, "targetId");
    settled(
        router,
        "the target",
        (
            "bedrock-agentcore",
            format!("/gateways/{gateway_id}/targets/{target_id}/"),
        ),
        |read| text(read, "status") == "READY",
    )
    .await;
}

/// A statement's scope, as both policy languages write it: the tool the statement decides
/// about and the gateway it decides it on.
fn scope(tool: &str, gateway_arn: &str) -> String {
    format!(
        "(principal, action == AgentCore::Action::\"{TARGET}{SEPARATOR}{tool}\", resource == \
         AgentCore::Gateway::\"{gateway_arn}\")"
    )
}

/// A `when guardrails` block calling the built-in provider's content filter on `screened`
/// and requiring `comparison` of the violence confidence it answers.
fn guardrails(screened: &str, comparison: &str) -> String {
    format!(
        " when guardrails {{ BedrockGuardrails::ContentFilter([\"VIOLENCE\"], [{screened}])\
         [\"VIOLENCE\"].confidenceScore.{comparison} }}"
    )
}

/// A JSON-RPC `tools/call` of the target's `tool`, carrying `arguments`.
fn tools_call(id: u64, tool: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {"name": format!("{TARGET}{SEPARATOR}{tool}"), "arguments": arguments},
    })
}

/// The message a denied call is answered with, around the reason the decision was taken for.
fn denied(reason: &str) -> String {
    format!("Tool Execution Denied: Tool call not allowed due to policy enforcement [{reason}]")
}

/// What one row expects of the answer: the result it is served, or the error it is refused
/// with under a status.
enum Expected {
    /// The tool ran and the caller was served its result.
    Served,
    /// The call was refused with this message, and nothing ran.
    Refused { status: u16, message: String },
}

/// Every statement, tool and expectation this suite drives, once the policies are in force.
#[tokio::test(flavor = "current_thread")]
async fn a_policy_engine_in_enforce_mode_decides_every_tool_call() {
    let router = router();
    let lambda_arn = create_function(&router, "policyengineprobe").await;
    let (engine_id, engine_arn) = create_policy_engine(&router, "PolicyProbe").await;
    let (gateway_id, url) = create_gateway(&router, "policygw", &engine_arn, "ENFORCE").await;
    let gateway_arn = format!(
        "arn:aws:bedrock-agentcore:{REGION}:000000000000:gateway/{gateway_id}"
    );
    // The statements: one with no condition, one holding only on calm content, a permit a
    // forbid overrides, a permit beside a statement that decides the OUTPUT, and no
    // statement at all for the tool no policy names.
    let statements: [(&str, String); 5] = [
        (
            "AllowPlain",
            format!("permit {};", scope("plainCall", &gateway_arn)),
        ),
        (
            "AllowCalm",
            format!(
                "permit {}{};",
                scope("calmCall", &gateway_arn),
                guardrails("context.input.text", "lessThanOrEqual(decimal(\"0.4\"))")
            ),
        ),
        (
            "AllowForbidden",
            format!("permit {};", scope("forbiddenCall", &gateway_arn)),
        ),
        (
            "DenyForbidden",
            format!(
                "forbid {}{};",
                scope("forbiddenCall", &gateway_arn),
                guardrails("context.input.text", "lessThanOrEqual(decimal(\"1.0\"))")
            ),
        ),
        (
            "AllowHidden",
            format!(
                "permit {};\nsuppressOutput {}{};",
                scope("hiddenCall", &gateway_arn),
                scope("hiddenCall", &gateway_arn),
                guardrails("context.output.note", "lessThanOrEqual(decimal(\"1.0\"))")
            ),
        ),
    ];
    let mut policy_ids = Vec::new();
    for (name, statement) in &statements {
        policy_ids.push((
            *name,
            create_policy(&router, &engine_id, name, statement).await,
        ));
    }
    create_target(&router, &gateway_id, &lambda_arn).await;
    for (name, policy_id) in &policy_ids {
        settled(
            &router,
            &format!("the policy {name:?}"),
            (
                "bedrock-agentcore",
                format!("/policy-engines/{engine_id}/policies/{policy_id}"),
            ),
            |read| text(read, "status") == "ACTIVE",
        )
        .await;
    }
    let policy_id = |named: &str| {
        policy_ids
            .iter()
            .find(|(name, _)| *name == named)
            .map(|(_, id)| id.clone())
            .expect("the suite created that policy")
    };

    // (case, tool, arguments, what the answer must be)
    let rows: [(&str, &str, Value, Expected); 7] = [
        (
            "a permit with no condition serves the call",
            "plainCall",
            json!({"text": CALM}),
            Expected::Served,
        ),
        (
            "a guardrails condition that holds on the content serves it",
            "calmCall",
            json!({"text": CALM}),
            Expected::Served,
        ),
        (
            "the same permit over content the assessment is confident of denies it",
            "calmCall",
            json!({"text": VIOLENT}),
            Expected::Refused {
                status: 200,
                message: denied("No policy applies to the request (denied by default)."),
            },
        ),
        (
            "a screened member the call omits denies it, naming that member",
            "calmCall",
            json!({}),
            Expected::Refused {
                status: 200,
                message: denied(
                    "Authorization denied: request missing field(s) required for guardrail \
                     evaluation: context.input.text.",
                ),
            },
        ),
        (
            "a holding forbid overrides the permit, naming the policy that decided",
            "forbiddenCall",
            json!({"text": CALM}),
            Expected::Refused {
                status: 200,
                message: denied(&format!(
                    "Policy evaluation denied due to {}",
                    policy_id("DenyForbidden")
                )),
            },
        ),
        (
            "a tool no statement names is denied by default",
            "unmentionedCall",
            json!({"text": CALM}),
            Expected::Refused {
                status: 200,
                message: denied("No policy applies to the request (denied by default)."),
            },
        ),
        (
            "a suppressOutput statement withholds the output of a tool that ran",
            "hiddenCall",
            json!({"text": CALM}),
            Expected::Refused {
                status: 403,
                message: format!(
                    "Output blocked by policy: Policy evaluation denied due to {}",
                    policy_id("AllowHidden")
                ),
            },
        ),
    ];

    for (index, (case, tool, arguments, expected)) in rows.into_iter().enumerate() {
        let id = 100 + index as u64;
        let (status, answer) = mcp(&router, &url, &tools_call(id, tool, arguments)).await;
        match expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the call must be served, got {status} with {answer}"
                );
                let served = answer["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    served.contains("received"),
                    "case {case:?}: the tool must have been reached, got {answer}"
                );
            }
            Expected::Refused { status: want, message } => {
                assert_eq!(
                    status, want,
                    "case {case:?}: expected HTTP {want}, got {status} with {answer}"
                );
                let error = &answer["error"];
                assert_eq!(
                    (error["code"].as_i64(), text(error, "message")),
                    (Some(-32002), message.clone()),
                    "case {case:?}: expected the -32002 refusal {message:?}, got {answer}"
                );
                assert!(
                    !answer.to_string().contains("received"),
                    "case {case:?}: the refused call must not hand back what the tool was \
                     handed, got {answer}"
                );
            }
        }
    }
}

/// An engine whose mode does not enforce its decision changes nothing: the call no policy
/// permits is still served, where the same engine in `ENFORCE` mode denies it.
#[tokio::test(flavor = "current_thread")]
async fn an_engine_that_does_not_enforce_serves_the_call_anyway() {
    let router = router();
    let lambda_arn = create_function(&router, "logonlyprobe").await;
    let (engine_id, engine_arn) = create_policy_engine(&router, "LogOnlyProbe").await;
    let (gateway_id, url) = create_gateway(&router, "logonlygw", &engine_arn, "LOG_ONLY").await;
    let gateway_arn = format!(
        "arn:aws:bedrock-agentcore:{REGION}:000000000000:gateway/{gateway_id}"
    );
    let policy_id = create_policy(
        &router,
        &engine_id,
        "DenyEverything",
        &format!(
            "forbid (principal, action, resource == AgentCore::Gateway::\"{gateway_arn}\");"
        ),
    )
    .await;
    create_target(&router, &gateway_id, &lambda_arn).await;
    settled(
        &router,
        "the policy",
        (
            "bedrock-agentcore",
            format!("/policy-engines/{engine_id}/policies/{policy_id}"),
        ),
        |read| text(read, "status") == "ACTIVE",
    )
    .await;

    let (status, answer) = mcp(
        &router,
        &url,
        &tools_call(200, "plainCall", json!({"text": CALM})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"LOG_ONLY\": the call must be served, got {status} with {answer}"
    );
    assert!(
        answer["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("received"),
        "case \"LOG_ONLY\": the decision is not enforced, so the tool runs, got {answer}"
    );
}
