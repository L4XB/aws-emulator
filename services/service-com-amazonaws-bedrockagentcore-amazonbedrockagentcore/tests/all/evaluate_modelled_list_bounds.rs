// SPDX-License-Identifier: CC0-1.0

//! The `@length` bounds `Evaluate`'s request carries INSIDE A UNION MEMBER, driven over the
//! wire.
//!
//! THE RULE under test: a list a request carries inside a union member is held to the
//! `@length` bound its model declares, exactly as one carried by a plain structure member is
//! — a request past the bound, or one below it, is the modelled 400 `ValidationException`
//! this service states a broken requirement in, naming the member path and the requirement
//! and no value of a caller's, and nothing the request asked for is evaluated. `Evaluate`'s
//! request carries two such lists: `evaluationTarget`'s ids, which both members of the union
//! declare `@length(1..10)` for (source: smithy_query query="shape"
//! shape="EvaluationTarget,TraceIds,SpanIds"), and `evaluationInput.sessionSpans`, whose
//! `Spans` is `@length(1..20000)` (source: smithy_query query="shape" shape="Spans").
//!
//! Why it is a rule rather than one list's bound: the framework's validating walk reads a
//! constraint off the member schema codegen attached the trait to, and a union member's
//! schema carries none, so EVERY list a union member carries would otherwise reach a handler
//! unmeasured — a caller past a published quota would be served instead of refused, and its
//! batching would never be exercised.
//!
//! The rows span what the rule generalises over: both members of the target union, both ends
//! of each bound, the value AT each published bound and the first value past it, and both
//! lists the request carries.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// A built-in evaluator, named the way `EvaluatorId`'s first pattern alternative spells one:
/// the rule is about the request's lists, so no evaluator has to be created for it.
const EVALUATOR: &str = "Builtin.Helpfulness";

/// The session every submitted span belongs to, under the `session.id` attribute the
/// OpenTelemetry semantic conventions define.
const SESSION: &str = "bounds-session-01";

/// The most ids one `evaluationTarget` names, and the most spans one request submits — the
/// published bounds the rows are read at and one past.
const MAX_TARGETED_IDS: usize = 10;
/// See [`MAX_TARGETED_IDS`].
const MAX_SUBMITTED_SPANS: usize = 20_000;

/// The emulator, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// `Evaluate`: `POST /evaluations/evaluate/{evaluatorId}`.
async fn evaluate(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com/evaluations/evaluate/{EVALUATOR}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The `restJson1` error code (`__type`) of an answer, or the empty string.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an answer, or the empty string.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A trace id of the 32 characters `TraceId` models, numbered by `at`.
fn trace_id(at: usize) -> String {
    format!("{at:032x}")
}

/// A span id of the 16 characters `SpanId` models, numbered by `at`.
fn span_id(at: usize) -> String {
    format!("{at:016x}")
}

/// One submitted span of the session, recording an answer so its own log event is there.
fn span(at: usize) -> Value {
    json!({
        "spanId": span_id(at),
        "traceId": trace_id(at),
        "name": format!("invoke_agent {at}"),
        "startTimeUnixNano": at.to_string(),
        "attributes": [
            {"key": "session.id", "value": {"stringValue": SESSION}},
            {"key": "gen_ai.completion", "value": {"stringValue": "answered"}},
        ],
    })
}

/// `how_many` submitted spans, each of its own trace.
fn spans(how_many: usize) -> Vec<Value> {
    (0..how_many).map(span).collect()
}

/// A request body submitting `spans` and targeting `target`.
fn request(spans: Vec<Value>, target: Option<Value>) -> Value {
    let mut body = json!({"evaluationInput": {"sessionSpans": spans}});
    if let Some(target) = target {
        body["evaluationTarget"] = target;
    }
    body
}

/// The sentence this service refuses a list past a `@length` maximum with.
fn past_maximum(member: &str, maximum: usize) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: Member \
         must have length less than or equal to {maximum}"
    )
}

/// The sentence this service refuses a list below a `@length` minimum with.
fn below_minimum(member: &str, minimum: usize) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: Member \
         must have length greater than or equal to {minimum}"
    )
}

/// RULE: `evaluationTarget` names at most ten units and at least one, whichever of the
/// union's members carries them — a request outside that is refused naming the member it
/// broke, and one at the bound is evaluated unit by unit.
#[tokio::test]
async fn the_targeted_ids_are_held_to_the_bound_the_model_declares_for_them() {
    let router = emulator();

    // (case, the target sent, the results expected of a served call, the refusal expected)
    type Row = (&'static str, Value, usize, Option<String>);
    let rows: Vec<Row> = vec![
        (
            "trace ids at the published maximum",
            json!({"traceIds": (0..MAX_TARGETED_IDS).map(trace_id).collect::<Vec<String>>()}),
            MAX_TARGETED_IDS,
            None,
        ),
        (
            "one trace id past the published maximum",
            json!({
                "traceIds": (0..MAX_TARGETED_IDS + 1).map(trace_id).collect::<Vec<String>>(),
            }),
            0,
            Some(past_maximum("evaluationTarget.traceIds", MAX_TARGETED_IDS)),
        ),
        (
            "far past the published maximum",
            json!({
                "traceIds": (0..MAX_TARGETED_IDS * 5).map(trace_id).collect::<Vec<String>>(),
            }),
            0,
            Some(past_maximum("evaluationTarget.traceIds", MAX_TARGETED_IDS)),
        ),
        (
            "one targeted trace id",
            json!({"traceIds": [trace_id(0)]}),
            1,
            None,
        ),
        (
            "no targeted trace id at all",
            json!({"traceIds": []}),
            0,
            Some(below_minimum("evaluationTarget.traceIds", 1)),
        ),
        (
            "span ids at the published maximum",
            json!({"spanIds": (0..MAX_TARGETED_IDS).map(span_id).collect::<Vec<String>>()}),
            MAX_TARGETED_IDS,
            None,
        ),
        (
            "one span id past the published maximum",
            json!({
                "spanIds": (0..MAX_TARGETED_IDS + 1).map(span_id).collect::<Vec<String>>(),
            }),
            0,
            Some(past_maximum("evaluationTarget.spanIds", MAX_TARGETED_IDS)),
        ),
        (
            "no targeted span id at all",
            json!({"spanIds": []}),
            0,
            Some(below_minimum("evaluationTarget.spanIds", 1)),
        ),
    ];

    for (case, target, expected_results, refusal) in rows {
        let (status, answered) = evaluate(
            &router,
            request(spans(MAX_TARGETED_IDS + 1), Some(target)),
        )
        .await;
        match refusal {
            Some(stated) => assert_eq!(
                (status, error_code(&answered), message(&answered)),
                (400, "ValidationException".to_string(), stated.clone()),
                "case {case:?}: expected (400, ValidationException, {stated:?}), got {status} \
                 with {answered}"
            ),
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the evaluation to be served, got {status} with \
                     {answered}"
                );
                let results = answered["evaluationResults"]
                    .as_array()
                    .map_or(0, Vec::len);
                assert_eq!(
                    results, expected_results,
                    "case {case:?}: expected one result per targeted id, got {results} in \
                     {answered}"
                );
            }
        }
    }
}

/// RULE: the same bound holds for the other list a union member of this request carries —
/// the spans it submits — read at both ends of `Spans`' own `@length(1..20000)`.
#[tokio::test]
async fn the_submitted_spans_are_held_to_the_bound_the_model_declares_for_them() {
    let router = emulator();

    // (case, how many spans the request submits, the refusal expected)
    let rows: Vec<(&str, usize, Option<String>)> = vec![
        ("one submitted span", 1, None),
        (
            "no submitted span at all",
            0,
            Some(below_minimum("evaluationInput.sessionSpans", 1)),
        ),
        (
            "one span past the published maximum",
            MAX_SUBMITTED_SPANS + 1,
            Some(past_maximum(
                "evaluationInput.sessionSpans",
                MAX_SUBMITTED_SPANS,
            )),
        ),
    ];

    for (case, submitted, refusal) in rows {
        let (status, answered) = evaluate(
            &router,
            request(spans(submitted), Some(json!({"traceIds": [trace_id(0)]}))),
        )
        .await;
        match refusal {
            Some(stated) => assert_eq!(
                (status, error_code(&answered), message(&answered)),
                (400, "ValidationException".to_string(), stated.clone()),
                "case {case:?}: expected (400, ValidationException, {stated:?}), got {status} \
                 with {answered}"
            ),
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the evaluation to be served, got {status} with \
                 {answered}"
            ),
        }
    }
}
