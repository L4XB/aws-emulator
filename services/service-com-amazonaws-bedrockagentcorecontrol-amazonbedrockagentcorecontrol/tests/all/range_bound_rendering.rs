// SPDX-License-Identifier: CC0-1.0

//! The BOUND a `@range` constraint clause of this control plane states, end to end over HTTP.
//!
//! Each test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint walk and the handlers are all exercised against the one shared engine.
//!
//! THE RULE UNDER TEST, read off the Smithy model rather than off any one recorded request: a
//! clause states a `@range` bound as the MODEL DECLARES IT — a bound declared with a
//! fractional part keeps it, and one declared as a whole number prints without one. Two
//! members of this model therefore state a numerically equal bound differently, which no rule
//! over the member's TYPE can produce: `Temperature` is a `float` under `@range(0.0, 2.0)`
//! and `RateConfig$rate` a `double` under `@range(0, 10000000)`
//! (`smithy_query(query="shape",shape="Temperature,TopP,RateConfig,MaxResults",\
//! model_path="services/\
//! service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/\
//! com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`).
//!
//! The rows differ along what the rule generalises over: which member carries the bound
//! (`temperature`, `topP`, the integral page size), which END of the range the value fell
//! outside, whether that bound is declared with a fraction or whole, and which model provider
//! of the union the member was configured under — including providers and bounds the report
//! this rule was written for did not cite. Each published bound is driven at the bound itself
//! (where the request is SERVED) and one step past it (where it is refused).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region every request here is signed for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/HarnessRole";

/// A Bedrock model id, for the rows that configure the Bedrock provider.
const BEDROCK_MODEL: &str = "amazon.nova-pro-v1:0";

/// An API key ARN inside `ApiKeyArn`'s pattern, for the rows that configure a provider that
/// requires one.
const API_KEY_ARN: &str = "arn:aws:bedrock-agentcore:us-east-1:000000000000:token-vault/\
                           default/apikeycredentialprovider/openai";

/// The error code a constraint failure is named by.
const VALIDATION_EXCEPTION: &str = "ValidationException";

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

/// One answer: the HTTP status, the wire error code and the parsed body.
struct Answer {
    status: u16,
    code: String,
    body: Value,
}

impl Answer {
    /// The `message` the refusal carries.
    fn message(&self) -> String {
        self.body["message"].as_str().unwrap_or_default().to_string()
    }
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header(
            "host",
            format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        code: response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// A create carrying `model`, under a harness name of its own.
async fn create_with_model(router: &MultiServiceRouter, name: &str, model: Value) -> Answer {
    send(
        router,
        "POST",
        "/harnesses",
        Some(&json!({
            "harnessName": name,
            "executionRoleArn": ROLE_ARN,
            "model": model,
        })),
    )
    .await
}

/// RULE: a value outside a `@range` is refused with the bound stated as the model declares
/// it — the fraction kept where the model declares one, and absent where it does not.
#[tokio::test]
async fn a_range_clause_states_the_bound_the_model_declares() {
    // (case, the member path the clause names, the model the create configures, the value
    // the clause quotes, the requirement the clause states)
    let rows: [(&str, &str, Value, &str, &str); 6] = [
        (
            "a temperature above the declared maximum",
            "model.bedrockModelConfig.temperature",
            json!({"bedrockModelConfig": {"modelId": BEDROCK_MODEL, "temperature": 2.5}}),
            "2.5",
            "Member must have value less than or equal to 2.0",
        ),
        (
            "a temperature below the declared minimum",
            "model.bedrockModelConfig.temperature",
            json!({"bedrockModelConfig": {"modelId": BEDROCK_MODEL, "temperature": -0.5}}),
            "-0.5",
            "Member must have value greater than or equal to 0.0",
        ),
        (
            "a topP above its own declared maximum",
            "model.bedrockModelConfig.topP",
            json!({"bedrockModelConfig": {"modelId": BEDROCK_MODEL, "topP": 1.5}}),
            "1.5",
            "Member must have value less than or equal to 1.0",
        ),
        (
            "a topP below its declared minimum",
            "model.bedrockModelConfig.topP",
            json!({"bedrockModelConfig": {"modelId": BEDROCK_MODEL, "topP": -0.25}}),
            "-0.25",
            "Member must have value greater than or equal to 0.0",
        ),
        (
            "the same bound under another provider of the union",
            "model.openAiModelConfig.temperature",
            json!({"openAiModelConfig": {
                "modelId": "gpt-4o",
                "apiKeyArn": API_KEY_ARN,
                "temperature": 3.0
            }}),
            "3.0",
            "Member must have value less than or equal to 2.0",
        ),
        (
            "a whole bound on the same configuration stays whole",
            "model.bedrockModelConfig.maxTokens",
            json!({"bedrockModelConfig": {"modelId": BEDROCK_MODEL, "maxTokens": 0}}),
            "0",
            "Member must have value greater than or equal to 1",
        ),
    ];
    let router = router();
    for (index, (case, path, model, quoted, requirement)) in rows.into_iter().enumerate() {
        let answer = create_with_model(&router, &format!("boundedHarness{index}"), model).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected the modelled validation refusal, got {} {:?} with {}",
            answer.status,
            answer.code,
            answer.body
        );
        let expected = format!(
            "1 validation error detected: Value '{quoted}' at '{path}' failed to satisfy \
             constraint: {requirement}"
        );
        let actual = answer.message();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the bound itself is INSIDE the range, so a value at each published bound is served
/// and only a value past it is refused — the bound a clause prints and the bound the walk
/// enforces are the same number.
#[tokio::test]
async fn each_published_bound_is_served_and_the_value_past_it_is_refused() {
    // (case, the member, the value at the published bound, a value past it)
    let rows: [(&str, &str, Value, Value); 4] = [
        ("the temperature floor", "temperature", json!(0.0), json!(-0.000_1)),
        ("the temperature ceiling", "temperature", json!(2.0), json!(2.000_1)),
        ("the topP floor", "topP", json!(0.0), json!(-0.000_1)),
        ("the topP ceiling", "topP", json!(1.0), json!(1.000_1)),
    ];
    let router = router();
    for (index, (case, member, at_bound, past_bound)) in rows.into_iter().enumerate() {
        let served = create_with_model(
            &router,
            &format!("atBoundHarness{index}"),
            json!({"bedrockModelConfig": {"modelId": BEDROCK_MODEL, member: at_bound}}),
        )
        .await;
        assert_eq!(
            served.status, 201,
            "case {case:?}: a value AT the published bound is served, got {} {:?} with {}",
            served.status, served.code, served.body
        );

        let refused = create_with_model(
            &router,
            &format!("pastBoundHarness{index}"),
            json!({"bedrockModelConfig": {"modelId": BEDROCK_MODEL, member: past_bound}}),
        )
        .await;
        assert_eq!(
            (refused.status, refused.code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a value PAST the published bound is refused, got {} {:?} with {}",
            refused.status,
            refused.code,
            refused.body
        );
        let message = refused.message();
        assert!(
            message.contains(&format!("at 'model.bedrockModelConfig.{member}'")),
            "case {case:?}: the clause names the member it refused, got {message:?}"
        );
    }
}

/// RULE: a bound the model declares as a whole number prints without a fraction — the page
/// size of a listing, whose `@range(1, 100)` is declared on an integral member, states `100`
/// and `1`.
#[tokio::test]
async fn an_integral_bound_prints_without_a_fraction() {
    // (case, the page size asked for, the requirement the clause states)
    let rows: [(&str, &str, &str); 2] = [
        (
            "a page size past the ceiling",
            "101",
            "Member must have value less than or equal to 100",
        ),
        (
            "a page size below the floor",
            "0",
            "Member must have value greater than or equal to 1",
        ),
    ];
    let router = router();
    for (case, max_results, requirement) in rows {
        let answer = send(
            &router,
            "GET",
            &format!("/harnesses?maxResults={max_results}"),
            None,
        )
        .await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected the modelled validation refusal, got {} {:?} with {}",
            answer.status,
            answer.code,
            answer.body
        );
        let expected = format!(
            "1 validation error detected: Value '{max_results}' at 'maxResults' failed to \
             satisfy constraint: {requirement}"
        );
        let actual = answer.message();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
