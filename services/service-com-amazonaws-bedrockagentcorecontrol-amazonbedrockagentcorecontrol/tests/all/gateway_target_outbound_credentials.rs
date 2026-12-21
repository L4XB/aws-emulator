// SPDX-License-Identifier: CC0-1.0

//! What a gateway target may be configured to authenticate to its endpoint WITH, end to end
//! over the wire of this service's `restJson1` surface.
//!
//! THE RULE UNDER TEST, one level above the recorded request:
//!
//! > A target's `credentialProviderConfigurations` "specify how the gateway authenticates
//! > with the target endpoint"
//! > (`smithy_query(query="operation",operation="CreateGatewayTarget")`), which is the call
//! > the GATEWAY makes outbound, so a write that configures a credential the gateway cannot
//! > present to that endpoint is refused with the modelled `ValidationException` (HTTP 400)
//! > and nothing is stored: the CALLER's own IAM credentials for any target shape — the
//! > gateway holds no credential of whoever called it — and, for a target shape whose
//! > admitted set this endpoint publishes, every type outside that set, in the sentence that
//! > enumerates it.
//!
//! The rows differ along what the rule generalises over: the write (`CreateGatewayTarget`
//! and `UpdateGatewayTarget`), the target configuration carrying the credential (an inline
//! OpenAPI MCP target, an API Gateway REST stage target, and an HTTP passthrough target),
//! and the provider type (the refused one, the ones an API Gateway target does not admit, and
//! the declared ones that are accepted —
//! `smithy_query(query="shape",shape="CredentialProviderType")`).
//!
//! A refused write changes nothing a later caller sees: each refusal is followed by a read
//! of the target it was aimed at.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows sign for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The `CredentialProviderType` no target may be configured with, and the one every refused
/// row carries.
const CALLER_IAM_CREDENTIALS: &str = "CALLER_IAM_CREDENTIALS";

/// The whole sentence a refusal of the caller's own credentials states: fixed text, with the
/// submitted value as its only variable part.
fn refusal_message(submitted: &str) -> String {
    format!(
        "Target credential provider validation failed: {submitted} is not a supported \
         outbound credential provider type."
    )
}

/// The whole sentence a refusal of an API GATEWAY REST STAGE target states: entirely fixed
/// text, enumerating the set that target shape supports.
const API_GATEWAY_PROVIDERS_MESSAGE: &str =
    "API Gateway target only supports API_KEY and GATEWAY_IAM_ROLE credential provider types";

/// Why the refused entry is refused, as the `fieldList` of each refusal states it.
const CALLER_CREDENTIALS_WHY: &str =
    "names a credential of the caller rather than one the gateway authenticates to the \
     target endpoint with";
/// See [`CALLER_CREDENTIALS_WHY`].
const NOT_ADMITTED_WHY: &str =
    "names a credential provider type this target configuration does not support";

/// The member path the refusal's `fieldList` names: the entry of the caller's own list that
/// failed. `credentialProviderConfigurations` admits exactly one entry
/// (`smithy_query(query="shape",shape="CredentialProviderConfigurations")`), so a refused
/// list is always refused at its first.
const REFUSED_MEMBER: &str = "credentialProviderConfigurations[0].credentialProviderType";

/// How long a poll loop keeps looking for a clock-owed transition before giving up.
/// Generous on purpose: the loop waits for the CONDITION, and the span this service gives
/// the gateway family is far shorter than this, on any host.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The terminal status the clock owes a freshly created gateway and target.
const READY: &str = "READY";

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
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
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

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One credential provider configuration naming `provider_type` and nothing else.
fn providers(provider_type: &str) -> Value {
    json!([{"credentialProviderType": provider_type}])
}

/// The target configurations a row carries the credential on: one of each family that
/// carries a `credentialProviderConfigurations` member of its own, with the sentence a
/// configuration the shape cannot present is refused in.
fn target_configurations() -> Vec<(&'static str, Value, String, &'static str)> {
    vec![
        (
            "an inline OpenAPI MCP target",
            json!({"mcp": {"openApiSchema": {"inlinePayload": "{\"openapi\":\"3.0.0\"}"}}}),
            refusal_message(CALLER_IAM_CREDENTIALS),
            CALLER_CREDENTIALS_WHY,
        ),
        (
            "an API Gateway REST stage target",
            json!({"mcp": {"apiGateway": {
                "restApiId": "abc1230000",
                "stage": "live",
                "apiGatewayToolConfiguration": {
                    "toolFilters": [{"filterPath": "/items", "methods": ["GET"]}],
                },
            }}}),
            API_GATEWAY_PROVIDERS_MESSAGE.to_string(),
            NOT_ADMITTED_WHY,
        ),
        (
            "an HTTP passthrough target",
            json!({"http": {"passthrough": {
                "endpoint": "https://127.0.0.1:9297/_aws/execute-api/abc1230000/live",
                "protocolType": "MCP",
            }}}),
            refusal_message(CALLER_IAM_CREDENTIALS),
            CALLER_CREDENTIALS_WHY,
        ),
    ]
}

/// Read a resource again until it reports `READY`, or the deadline passes: the transition is
/// the clock's, so the loop looks for the CONDITION rather than waiting a fixed time.
async fn settled(router: &MultiServiceRouter, uri: &str) {
    let started = Instant::now();
    loop {
        let (_, read) = send(router, "GET", uri, None).await;
        let status = text(&read, "status");
        if status == READY {
            return;
        }
        assert!(
            started.elapsed() <= POLL_DEADLINE,
            "setup {uri:?}: expected the clock-owed transition to {READY}, last read \
             {status:?} ({read})"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Create a gateway, wait for its clock-owed transition, and answer its `gatewayId`.
async fn settled_gateway(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/gateways/",
        Some(&json!({"name": name, "roleArn": ROLE_ARN, "authorizerType": "AWS_IAM"})),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup {name:?}: CreateGateway must succeed, got {status} ({created})"
    );
    let gateway_id = text(&created, "gatewayId");
    settled(router, &format!("/gateways/{gateway_id}/")).await;
    gateway_id
}

/// What a row expects of a refused write: the modelled 400, the sentence the refusal states
/// and the entry its `fieldList` names.
fn assert_refused(case: &str, status: u16, body: &Value, message: &str, why: &str) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the modelled 400 ValidationException, got {status} ({body})"
    );
    assert_eq!(
        text(body, "message"),
        message,
        "case {case:?}: expected the refusal's own sentence, got {}",
        text(body, "message")
    );
    assert_eq!(
        body["fieldList"],
        json!([{"name": REFUSED_MEMBER, "message": why}]),
        "case {case:?}: expected the refused entry named in the fieldList, got {}",
        body["fieldList"]
    );
}

/// RULE: `CreateGatewayTarget` refuses a target configured to present the CALLER's own IAM
/// credentials to its endpoint, whatever target configuration carries it, and stores nothing.
#[tokio::test]
async fn a_create_refuses_the_callers_own_credentials_as_the_outbound_provider() {
    let router = router();
    let gateway_id = settled_gateway(&router, "callercredsgate").await;
    let create = format!("/gateways/{gateway_id}/targets/");

    for (index, (case, configuration, message, why)) in
        target_configurations().into_iter().enumerate()
    {
        let (status, refused) = send(
            &router,
            "POST",
            &create,
            Some(&json!({
                "name": format!("refusedtarget{index}"),
                "targetConfiguration": configuration,
                "credentialProviderConfigurations": providers(CALLER_IAM_CREDENTIALS),
            })),
        )
        .await;
        assert_refused(case, status, &refused, &message, why);
    }

    // And, for the one target shape whose admitted set this endpoint publishes, every other
    // type outside it — the rule there is the SET and not the caller's own credentials.
    let (_, api_gateway, api_gateway_message, api_gateway_why) = {
        let mut shapes = target_configurations();
        shapes.swap_remove(1)
    };
    for provider_type in ["OAUTH", "JWT_PASSTHROUGH", "JWT_SVID"] {
        let (status, refused) = send(
            &router,
            "POST",
            &create,
            Some(&json!({
                "name": "apigatewaytarget",
                "targetConfiguration": api_gateway.clone(),
                "credentialProviderConfigurations": providers(provider_type),
            })),
        )
        .await;
        assert_refused(
            provider_type,
            status,
            &refused,
            &api_gateway_message,
            api_gateway_why,
        );
    }

    // Nothing was stored: the gateway holds no target at all.
    let (status, listed) = send(&router, "GET", &create, None).await;
    assert_eq!(
        (status, listed["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "case \"a refused create stores nothing\": expected an empty listing, got {status} \
         ({listed})"
    );
}

/// RULE: every other `CredentialProviderType` the model declares is accepted and stored as
/// submitted — the rule is about the caller's own credentials and not about the member.
#[tokio::test]
async fn a_create_stores_every_other_declared_provider_type() {
    let router = router();
    let gateway_id = settled_gateway(&router, "acceptedcredsgate").await;
    let create = format!("/gateways/{gateway_id}/targets/");

    // Source: `smithy_query(query="shape",shape="CredentialProviderType")` — the declared
    // values, less the caller's own credentials, which has its own rule above. The two
    // provider types that carry a configuration of their own (`OAUTH`, `API_KEY`) are
    // submitted with the type alone here, which is what the other suites of this member do.
    for (index, provider_type) in ["GATEWAY_IAM_ROLE", "JWT_PASSTHROUGH", "JWT_SVID"]
        .into_iter()
        .enumerate()
    {
        let (status, created) = send(
            &router,
            "POST",
            &create,
            Some(&json!({
                "name": format!("acceptedtarget{index}"),
                "targetConfiguration": {
                    "mcp": {"openApiSchema": {"inlinePayload": "{\"openapi\":\"3.0.0\"}"}},
                },
                "credentialProviderConfigurations": providers(provider_type),
            })),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {provider_type:?}: expected HTTP 202 from CreateGatewayTarget, got {status} \
             ({created})"
        );
        assert_eq!(
            created["credentialProviderConfigurations"],
            providers(provider_type),
            "case {provider_type:?}: expected the create to report what it stored, got {}",
            created["credentialProviderConfigurations"]
        );
        let target_id = text(&created, "targetId");
        let (status, fetched) = send(
            &router,
            "GET",
            &format!("/gateways/{gateway_id}/targets/{target_id}/"),
            None,
        )
        .await;
        assert_eq!(
            (status, &fetched["credentialProviderConfigurations"]),
            (200, &providers(provider_type)),
            "case {provider_type:?}: expected the read to report what the create stored, got \
             {status} ({fetched})"
        );
    }

    // And the positive side of the one shape whose admitted set this endpoint publishes: a
    // type that set names is stored exactly as any other target's is.
    let (status, created) = send(
        &router,
        "POST",
        &create,
        Some(&json!({
            "name": "apigatewaykeytarget",
            "targetConfiguration": {"mcp": {"apiGateway": {
                "restApiId": "abc1230000",
                "stage": "live",
                "apiGatewayToolConfiguration": {
                    "toolFilters": [{"filterPath": "/items", "methods": ["GET"]}],
                },
            }}},
            "credentialProviderConfigurations": providers("API_KEY"),
        })),
    )
    .await;
    assert_eq!(
        (status, &created["credentialProviderConfigurations"]),
        (202, &providers("API_KEY")),
        "case \"an API Gateway target with a type it admits\": expected HTTP 202, got {status} \
         ({created})"
    );
}

/// RULE: the same write of a STORED target is refused too, and leaves the credential the
/// target already carries in place.
#[tokio::test]
async fn an_update_refuses_the_callers_own_credentials_and_changes_nothing() {
    let router = router();
    let gateway_id = settled_gateway(&router, "callercredsupdategate").await;
    let configuration = json!({
        "mcp": {"openApiSchema": {"inlinePayload": "{\"openapi\":\"3.0.0\"}"}},
    });
    let stored = providers("GATEWAY_IAM_ROLE");
    let (status, created) = send(
        &router,
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        Some(&json!({
            "name": "updatedtarget",
            "targetConfiguration": configuration.clone(),
            "credentialProviderConfigurations": stored.clone(),
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateGatewayTarget must succeed, got {status} ({created})"
    );
    let target_id = text(&created, "targetId");
    let target = format!("/gateways/{gateway_id}/targets/{target_id}/");
    settled(&router, &target).await;

    let (status, refused) = send(
        &router,
        "PUT",
        &target,
        Some(&json!({
            "targetConfiguration": configuration,
            "credentialProviderConfigurations": providers(CALLER_IAM_CREDENTIALS),
        })),
    )
    .await;
    assert_refused(
        "an update to the caller's own credentials",
        status,
        &refused,
        &refusal_message(CALLER_IAM_CREDENTIALS),
        CALLER_CREDENTIALS_WHY,
    );

    let (status, fetched) = send(&router, "GET", &target, None).await;
    assert_eq!(
        (status, &fetched["credentialProviderConfigurations"]),
        (200, &stored),
        "case \"a refused update changes nothing\": expected the stored provider to stand, \
         got {status} ({fetched})"
    );
}
