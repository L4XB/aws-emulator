// SPDX-License-Identifier: CC0-1.0

//! The model a harness created WITHOUT one runs, driven end to end over the wire path (a
//! `restJson1` request through the multi-service router into the mounted services), so what
//! is asserted is what a client sees.
//!
//! THE RULE UNDER TEST: `Harness` marks `model` `@required` while `CreateHarnessRequest`
//! leaves it optional (`smithy_query(query="shape",shape="Harness,CreateHarnessRequest",\
//! model_path="services/\
//! service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/\
//! com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`), so a
//! harness created without a `model` is stored with the one the service RESOLVES for it: a
//! model configuration naming exactly one provider — Amazon Bedrock — whose `modelId` is a
//! cross-region inference profile that Amazon Bedrock publishes as `ACTIVE` in the Region
//! the harness was created in. A client reading the harness back can therefore discover
//! which model will run it, and resolve that model through the service that owns models.
//!
//! The rows span what the rule generalises over: the REGION the harness is created in, one
//! of each geography the published profiles are cut along — so the model a defaulted harness
//! names is checked against the profiles of that Region rather than against one Region's.
//!
//! BACKED, not asserted: the Amazon Bedrock control plane is mounted beside this service on
//! the one shared engine, exactly as `core/router` assembles them, and the id the harness
//! reports is resolved through that service's own `GetInferenceProfile` — so a defaulted
//! harness naming a model nothing publishes would fail here.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/HarnessRole";

/// The one member of `HarnessModelConfiguration` the service resolves a default inside.
const BEDROCK_MEMBER: &str = "bedrockModelConfig";

/// `InferenceProfileStatus` for a profile that can be invoked, and `InferenceProfileType`
/// for one Amazon Bedrock itself defines
/// (`smithy_query(query="shape",shape="InferenceProfileStatus,InferenceProfileType",\
/// model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/\
/// smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")`).
const PROFILE_ACTIVE: &str = "ACTIVE";
const PROFILE_SYSTEM_DEFINED: &str = "SYSTEM_DEFINED";

/// One answer: the status, the wire error code and the parsed body.
struct Answer {
    status: u16,
    code: String,
    body: Value,
}

/// This service and the Amazon Bedrock control plane on ONE engine, the way `core/router`
/// assembles them: the model a defaulted harness names is resolved through the service that
/// owns models.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        ::service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// A SigV4 `Authorization` header for one signing name in one Region: what the router routes
/// on, and what the handlers read the ARN Region from.
fn authorization(region: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    region: &str,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization(region, signing_name))
        .header("host", format!("{signing_name}.{region}.amazonaws.com"));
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

/// An identifier as an SDK writes it into a path label: a published profile id carries `:`,
/// which is percent-encoded so the whole identifier stays ONE path segment.
fn label(identifier: &str) -> String {
    identifier.replace('%', "%25").replace(':', "%3A")
}

/// The model configuration the harness in `harness` reports, as the union a client reads.
fn model_of(case: &str, harness: &Value) -> Value {
    harness
        .get("model")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the harness reports a model, got {harness}"))
}

/// The one member a model configuration union names, with the member's value.
fn sole_member(case: &str, model: &Value) -> (String, Value) {
    let members = model
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: the model configuration is an object, got {model}"));
    let named: Vec<&String> = members.keys().collect();
    assert_eq!(
        named.len(),
        1,
        "case {case:?}: a union names exactly one member, got {named:?}"
    );
    let (name, value) = members
        .iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the union names a member, got {model}"));
    (name.clone(), value.clone())
}

/// RULE: a harness created with no `model` reports a model configuration naming exactly the
/// Bedrock member, whose `modelId` is a profile Amazon Bedrock publishes as `ACTIVE` in the
/// Region the harness was created in — reported identically by the create and by the read.
#[tokio::test]
async fn a_harness_created_without_a_model_names_an_active_bedrock_inference_profile() {
    // (case, the Region the harness is created in) — one Region of each geography the
    // published cross-region profiles are cut along.
    let rows: [(&str, &str); 3] = [
        ("a US Region", "us-east-1"),
        ("an EU Region", "eu-central-1"),
        ("an APAC Region", "ap-northeast-1"),
    ];
    for (case, region) in rows {
        let router = router();
        let created = send(
            &router,
            region,
            "bedrock-agentcore",
            "POST",
            "/harnesses",
            Some(&json!({"harnessName": "defaultedModelHarness", "executionRoleArn": ROLE_ARN})),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the create is served, got {} {:?} with {}",
            created.status, created.code, created.body
        );
        let harness = created
            .body
            .get("harness")
            .cloned()
            .unwrap_or(Value::Null);
        let model = model_of(case, &harness);
        let (member, config) = sole_member(case, &model);
        assert_eq!(
            member, BEDROCK_MEMBER,
            "case {case:?}: expected the model configuration to name {BEDROCK_MEMBER:?}, got \
             {model}"
        );

        // The read reports exactly what the create answered: the default is stored once.
        let id = harness["harnessId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a harnessId, got {harness}"))
            .to_string();
        let read = send(
            &router,
            region,
            "bedrock-agentcore",
            "GET",
            &format!("/harnesses/{id}"),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the stored harness reads back, got {} {:?} with {}",
            read.status, read.code, read.body
        );
        let read_back = model_of(case, &read.body.get("harness").cloned().unwrap_or(Value::Null));
        assert_eq!(
            read_back, model,
            "case {case:?}: expected the read to report the stored model {model}, got \
             {read_back}"
        );

        // And the model it names is one Amazon Bedrock itself resolves in that Region.
        let model_id = config["modelId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the configuration names a modelId, got {config}"))
            .to_string();
        let profile = send(
            &router,
            region,
            "bedrock",
            "GET",
            &format!("/inference-profiles/{}", label(&model_id)),
            None,
        )
        .await;
        assert_eq!(
            profile.status, 200,
            "case {case:?}: expected {model_id:?} to resolve as an inference profile in \
             {region}, got {} {:?} with {}",
            profile.status, profile.code, profile.body
        );
        assert_eq!(
            (
                profile.body["inferenceProfileId"].as_str(),
                profile.body["status"].as_str(),
                profile.body["type"].as_str(),
            ),
            (
                Some(model_id.as_str()),
                Some(PROFILE_ACTIVE),
                Some(PROFILE_SYSTEM_DEFINED),
            ),
            "case {case:?}: expected {model_id:?} to be published as an ACTIVE system-defined \
             profile, got {}",
            profile.body
        );
    }
}

/// RULE: only a harness created WITHOUT a model is given one — a create that names a
/// provider of its own reports that provider, and nothing of the default reaches it.
#[tokio::test]
async fn a_configured_model_is_never_replaced_by_the_default() {
    // (case, the model the create configures, the member it must report back)
    let rows: [(&str, Value, &str); 3] = [
        (
            "a Bedrock model of the caller's own",
            json!({"bedrockModelConfig": {"modelId": "amazon.nova-pro-v1:0"}}),
            BEDROCK_MEMBER,
        ),
        (
            "an OpenAI model",
            json!({"openAiModelConfig": {
                "modelId": "gpt-4o",
                "apiKeyArn": "arn:aws:bedrock-agentcore:us-east-1:000000000000:token-vault/\
                              default/apikeycredentialprovider/openai"
            }}),
            "openAiModelConfig",
        ),
        (
            "a LiteLLM model",
            json!({"liteLlmModelConfig": {"modelId": "openai/gpt-4o"}}),
            "liteLlmModelConfig",
        ),
    ];
    let router = router();
    for (index, (case, configured, expected)) in rows.into_iter().enumerate() {
        let created = send(
            &router,
            "us-east-1",
            "bedrock-agentcore",
            "POST",
            "/harnesses",
            Some(&json!({
                "harnessName": format!("configuredModelHarness{index}"),
                "executionRoleArn": ROLE_ARN,
                "model": configured,
            })),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: the create is served, got {} {:?} with {}",
            created.status, created.code, created.body
        );
        let model = model_of(
            case,
            &created.body.get("harness").cloned().unwrap_or(Value::Null),
        );
        let (member, _) = sole_member(case, &model);
        assert_eq!(
            member, expected,
            "case {case:?}: expected the configured member {expected:?}, got {model}"
        );
    }
}
