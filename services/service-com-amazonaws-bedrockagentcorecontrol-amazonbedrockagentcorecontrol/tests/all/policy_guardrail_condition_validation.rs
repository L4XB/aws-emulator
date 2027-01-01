// SPDX-License-Identifier: CC0-1.0

//! The GUARDRAIL CONDITIONS a policy is created with, driven end to end over the wire path, so
//! what is asserted is what a policy author sees.
//!
//! THE RULE UNDER TEST: "the policy is validated during creation" (`smithy_query query=doc
//! shape=CreatePolicy`), and a `when guardrails { … }` condition is part of what a statement
//! states — the check it calls, the categories it calls it for, the content it screens and the
//! score it compares. A condition the policy engine that would run it could never evaluate is
//! therefore refused with the operation's modelled `ValidationException` naming the offending
//! condition, and no policy is created: a policy reported `ACTIVE` that decides nothing is a
//! policy whose author was never told what is wrong with it.
//!
//! What can never be evaluated, each a row below:
//!
//! * a condition that screens the RESPONSE context (`context.output.…`) on a statement
//!   evaluated BEFORE the tool runs — only a `suppressOutput` statement is evaluated over the
//!   output a tool produced;
//! * a condition reading ONE DETECTOR of the sensitive-information check by subscript, which
//!   reports which entity types the content carries rather than a confidence per type, so it is
//!   read through one of the aggregations the provider publishes;
//! * a condition calling a check the built-in provider does not offer, or calling one of its
//!   checks for a category that check does not assess (the catalogue every read of a policy
//!   engine reports, `smithy_query doc shape=PolicyInformationProviderConfiguration
//!   member=providerCapabilities`).
//!
//! What is NOT refused is a condition whose GRAMMAR this service does not take apart: the
//! language carries more of it than the engine reads, so such a statement is stored and the
//! engine's own fail-closed reading decides the calls under it.
//!
//! The rows span what the rule generalises over: the effect the statement carries (`permit`,
//! `forbid`, `suppressOutput`), the check called (the content filter, the prompt-attack check
//! and the sensitive-information check), the category named (one each check assesses and one it
//! does not), what the condition reads (one category's confidence, the two aggregations), where
//! the screened content comes from (the call's arguments, a data path, the response context),
//! and a statement carrying no guardrails block at all — which this rule says nothing about.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The gateway a statement of these rows decides about, inside `GatewayArn`'s pattern.
const GATEWAY: &str = "arn:aws:bedrock-agentcore:us-east-1:000000000000:gateway/probe-abc1234567";

/// The error code and status a refused create carries (`ValidationException`, `httpError` 400).
const VALIDATION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The control plane alone: a policy's statement is judged by this service, and nothing of
/// another service is read to judge it.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// Send one request and answer its status and body.
async fn call(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .header("content-type", "application/json")
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code an answer carries, from the `restJson1` discriminator.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// A statement's scope: the tool it decides and the gateway it decides it on.
fn scope() -> String {
    format!(
        "(principal, action == AgentCore::Action::\"notes___read\", resource == \
         AgentCore::Gateway::\"{GATEWAY}\")"
    )
}

/// One statement with `effect` holding under the guardrails `condition`.
fn statement(effect: &str, condition: &str) -> String {
    format!("{effect} {} when guardrails {{ {condition} }};", scope())
}

/// Create a policy engine and answer its id.
async fn policy_engine(router: &MultiServiceRouter) -> String {
    let (status, created) = call(router, "/policy-engines", &json!({"name": "GuardrailProbe"})).await;
    assert_eq!(
        status, 202,
        "setup: CreatePolicyEngine must be accepted, got {status} ({created})"
    );
    created["policyEngineId"]
        .as_str()
        .expect("a created engine reports its id")
        .to_string()
}

/// Create one policy carrying the DOGWOOD statement `text` and answer the call's verdict.
async fn create_policy(
    router: &MultiServiceRouter,
    engine_id: &str,
    name: &str,
    text: &str,
) -> (u16, Value) {
    call(
        router,
        &format!("/policy-engines/{engine_id}/policies"),
        &json!({
            "name": name,
            "definition": {"policy": {"statement": text}},
        }),
    )
    .await
}

/// RULE (see the module docs): a guardrail condition the engine could never evaluate is
/// refused at create, and one it can evaluate creates the policy.
#[tokio::test]
async fn a_policy_is_created_only_with_guardrail_conditions_that_can_be_evaluated() {
    let router = router();
    let engine_id = policy_engine(&router).await;

    // (case, the statement text, whether the create is served)
    let rows: [(&str, String, bool); 17] = [
        (
            "a forbid screening the call's own arguments",
            statement(
                "forbid",
                "BedrockGuardrails::ContentFilter([\"HATE\"], [context.input.text])\
                 [\"HATE\"].confidenceScore.greaterThan(decimal(\"0.4\"))",
            ),
            true,
        ),
        (
            "a permit screening a data path of the request",
            statement(
                "permit",
                "BedrockGuardrails::ContentFilter([\"VIOLENCE\"], [\"$.text\"])\
                 [\"VIOLENCE\"].confidenceScore.lessThanOrEqual(decimal(\"0.4\"))",
            ),
            true,
        ),
        (
            "a permit reading the maximum over the categories it assessed",
            statement(
                "permit",
                "BedrockGuardrails::ContentFilter([\"VIOLENCE\", \"HATE\"], [context.input.text])\
                 .maxConfidenceScore().lessThan(decimal(\"0.5\"))",
            ),
            true,
        ),
        (
            "a forbid calling the prompt-attack check for a category it assesses",
            statement(
                "forbid",
                "BedrockGuardrails::PromptAttack([\"JAILBREAK\"], [context.input.text])\
                 [\"JAILBREAK\"].confidenceScore.greaterThanOrEqual(decimal(\"0.5\"))",
            ),
            true,
        ),
        (
            "a suppressOutput statement screening the response context",
            statement(
                "suppressOutput",
                "BedrockGuardrails::ContentFilter([\"HATE\"], [context.output.memo])\
                 [\"HATE\"].confidenceScore.greaterThan(decimal(\"0.4\"))",
            ),
            true,
        ),
        (
            "the sensitive-information check read through the minimum aggregation",
            statement(
                "forbid",
                "BedrockGuardrails::SensitiveInformation([\"US_SOCIAL_SECURITY_NUMBER\"], \
                 [context.input.text]).minConfidenceScore().greaterThan(decimal(\"0.0\"))",
            ),
            true,
        ),
        (
            "the sensitive-information check read through the count aggregation",
            statement(
                "forbid",
                "BedrockGuardrails::SensitiveInformation([\"EMAIL\"], [context.input.memo])\
                 .count() > 0",
            ),
            true,
        ),
        (
            "a condition comparing an aggregation with a Cedar operator",
            statement(
                "permit",
                "BedrockGuardrails::ContentFilter([\"HATE\"], [context.input.text])\
                 .maxConfidenceScore() <= decimal(\"0.4\")",
            ),
            true,
        ),
        (
            "a statement carrying no guardrails block at all",
            format!("permit {};", scope()),
            true,
        ),
        (
            "a forbid screening the response context",
            statement(
                "forbid",
                "BedrockGuardrails::ContentFilter([\"HATE\"], [context.output.memo])\
                 [\"HATE\"].confidenceScore.greaterThan(decimal(\"0.4\"))",
            ),
            false,
        ),
        (
            "a permit screening the response context beside the request's own",
            statement(
                "permit",
                "BedrockGuardrails::ContentFilter([\"HATE\"], [context.input.text, \
                 context.output.memo])[\"HATE\"].confidenceScore.lessThan(decimal(\"0.4\"))",
            ),
            false,
        ),
        (
            "the sensitive-information check indexed by one detector",
            statement(
                "forbid",
                "BedrockGuardrails::SensitiveInformation([\"US_SOCIAL_SECURITY_NUMBER\"], \
                 [context.input.text])[\"US_SOCIAL_SECURITY_NUMBER\"].confidenceScore\
                 .greaterThan(decimal(\"0.0\"))",
            ),
            false,
        ),
        (
            "the sensitive-information check indexed by one detector and counted",
            statement(
                "forbid",
                "BedrockGuardrails::SensitiveInformation([\"EMAIL\"], [context.input.memo])\
                 [\"EMAIL\"].count() > 0",
            ),
            false,
        ),
        (
            "a check the built-in provider does not offer",
            statement(
                "forbid",
                "BedrockGuardrails::ToneOfVoice([\"HATE\"], [context.input.text])\
                 [\"HATE\"].confidenceScore.greaterThan(decimal(\"0.4\"))",
            ),
            false,
        ),
        (
            "a category the content filter does not assess",
            statement(
                "forbid",
                "BedrockGuardrails::ContentFilter([\"JAILBREAK\"], [context.input.text])\
                 [\"JAILBREAK\"].confidenceScore.greaterThan(decimal(\"0.4\"))",
            ),
            false,
        ),
        (
            "a condition whose result is read by a method the grammar carries and this \
             service does not judge",
            statement(
                "forbid",
                "BedrockGuardrails::ContentFilter([\"HATE\"], [context.input.text])\
                 .averageConfidenceScore().greaterThan(decimal(\"0.4\"))",
            ),
            true,
        ),
        (
            "a block this service cannot take apart, which it does not refuse",
            statement("forbid", "context.input.text like \"*secret*\""),
            true,
        ),
    ];

    for (index, (case, text, served)) in rows.into_iter().enumerate() {
        let name = format!("Guardrail{index}");
        let (status, answered) = create_policy(&router, &engine_id, &name, &text).await;
        if served {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the create to be served, got {status} ({answered})"
            );
            assert_eq!(
                answered["definition"]["policy"]["statement"],
                json!(text),
                "case {case:?}: the created policy carries the statement it was given, got \
                 {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (VALIDATION_STATUS, VALIDATION),
            "case {case:?}: expected {VALIDATION_STATUS} {VALIDATION}, got {status} ({answered})"
        );
        let message = answered["message"].as_str().unwrap_or_default();
        assert!(
            message.contains("Guardrail '") || message.contains("guardrail requires"),
            "case {case:?}: expected a refusal naming the offending condition, got {message:?}"
        );

        // Nothing was created: the same name is free, which a statement the engine CAN
        // evaluate proves by being served under it.
        let (status, created) = create_policy(
            &router,
            &engine_id,
            &name,
            &statement(
                "permit",
                "BedrockGuardrails::ContentFilter([\"HATE\"], [context.input.text])\
                 [\"HATE\"].confidenceScore.lessThan(decimal(\"0.4\"))",
            ),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: the refused create left no policy behind, so the same name is free, \
             got {status} ({created})"
        );
    }
}
