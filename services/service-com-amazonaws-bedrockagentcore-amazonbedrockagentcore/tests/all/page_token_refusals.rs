// SPDX-License-Identifier: CC0-1.0

//! How each paginated operation of this service refuses a `nextToken`, and what a token is
//! BOUND to.
//!
//! THE RULES:
//!
//! 1. a `nextToken` an operation did not issue is refused with the error class THAT
//!    operation models for it and the sentence its own surface publishes — not with one
//!    sentence service-wide: the memory container's actors and sessions listings answer
//!    `InvalidInputException` "Invalid next token", the memory record listing and the
//!    relevance search `InvalidInputException` "Provided next token is not valid", a
//!    session's events listing `ValidationException` "Invalid next token.", the evaluation
//!    surface `ValidationException` "The provided nextToken is invalid. Use the nextToken
//!    value returned by a previous request." and the payments surface
//!    `ValidationException` "The request failed a data-layer precondition. Please check your
//!    input parameters.";
//! 2. a token carries the listing it was computed over, so one issued for another resource
//!    or another selection resumes nothing: replayed, it is refused rather than served from
//!    a page computed for something else. `ListEvents` publishes its own sentence for the
//!    one case where the token IS its own but the metadata filter has changed.
//!
//! The rows span what the rules generalise over: WHICH operation is paged, WHY the token is
//! unusable (text that is not base64, base64 that is not a cursor, a token another listing
//! issued, a token of the same listing over another resource, a token of the same listing
//! and resource over other criteria), and — for the operation whose refusals differ — which
//! of the two conditions the request is in.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::{create_memory, label};

/// The container this suite pages over, and a second one whose listings issue tokens of
/// their own.
const MEMORY: &str = "paging-memory-0123456789";
const OTHER_MEMORY: &str = "paging-other-9876543210";

/// The actor and the sessions the event rows are written for.
const ACTOR: &str = "actor-paging";
const SESSION: &str = "session-paging";

/// The namespace the record rows are written under.
const NAMESPACE: &str = "/paging/records/";

/// The emulator, with request authentication off so a test signs nothing, and both
/// containers created through the shared inventory the CONTROL plane's `CreateMemory` writes.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_memory(&engine, MEMORY);
    create_memory(&engine, OTHER_MEMORY);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

async fn send(
    router: &MultiServiceRouter,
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
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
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

/// Write one event into `memory`, for the actor and session the rows page over.
async fn create_event(router: &MultiServiceRouter, memory: &str, at: i64, topic: &str) {
    let (status, created) = send(
        router,
        "POST",
        &format!("/memories/{}/events", label(memory)),
        Some(json!({
            "actorId": ACTOR,
            "sessionId": SESSION,
            "eventTimestamp": 1_700_000_000 + at,
            "payload": [{"conversational": {"role": "USER", "content": {"text": format!("said {at}")}}}],
            "metadata": {"topic": {"stringValue": topic}},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture event {at} of {memory}: expected HTTP 201, got {status} with {created:?}"
    );
}

/// Write one memory record into `memory`.
async fn create_record(router: &MultiServiceRouter, memory: &str, at: i64) {
    let (status, created) = send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords/batchCreate", label(memory)),
        Some(json!({"records": [{
            "requestIdentifier": format!("paging-{at}"),
            "namespaces": [NAMESPACE],
            "content": {"text": format!("record {at}")},
            "timestamp": 1_700_000_000 + at,
        }]})),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture record {at} of {memory}: expected HTTP 201, got {status} with {created:?}"
    );
}

/// The `nextToken` one answer carries, which has to be there for a row to replay it.
fn token_of(case: &str, answer: &Value) -> String {
    answer["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a nextToken to replay, got {answer:?}"))
        .to_string()
}

/// RULE 1: every paginated operation refuses a `nextToken` it did not issue in its own
/// class and its own words.
#[tokio::test]
async fn each_paginated_operation_refuses_an_unissued_token_in_its_own_words() {
    let router = emulator();
    for at in 1..=2 {
        create_event(&router, MEMORY, at, "glaze").await;
        create_record(&router, MEMORY, at).await;
    }

    // A token of ANOTHER listing of this service, which no operation below issued.
    let foreign = aws_smithy_types::base64::encode("someOtherListing:1");
    // (case, the operation's path, the body it carries beside the token, the class and the
    //  sentence it refuses with)
    let rows: Vec<(&str, String, Value, &str, &str)> = vec![
        (
            "ListActors",
            format!("/memories/{}/actors", label(MEMORY)),
            json!({}),
            "InvalidInputException",
            "Invalid next token",
        ),
        (
            "ListSessions",
            format!("/memories/{}/actor/{}/sessions", label(MEMORY), label(ACTOR)),
            json!({}),
            "InvalidInputException",
            "Invalid next token",
        ),
        (
            "ListEvents",
            format!(
                "/memories/{}/actor/{}/sessions/{}",
                label(MEMORY),
                label(ACTOR),
                label(SESSION)
            ),
            json!({}),
            "ValidationException",
            "Invalid next token.",
        ),
        (
            "ListMemoryRecords",
            format!("/memories/{}/memoryRecords", label(MEMORY)),
            json!({"namespace": NAMESPACE}),
            "InvalidInputException",
            "Provided next token is not valid",
        ),
        (
            "RetrieveMemoryRecords",
            format!("/memories/{}/retrieve", label(MEMORY)),
            json!({"searchCriteria": {"searchQuery": "record"}}),
            "InvalidInputException",
            "Provided next token is not valid",
        ),
        (
            "ListMemoryExtractionJobs",
            format!("/memories/{}/extractionJobs", label(MEMORY)),
            json!({}),
            "ValidationException",
            "Invalid next token.",
        ),
    ];

    for (case, path, body, expected_code, expected_message) in rows {
        for (why, token) in [
            ("text that is not base64", "not a token".to_string()),
            (
                "base64 that is no cursor",
                aws_smithy_types::base64::encode("hello"),
            ),
            ("a token another listing issued", foreign.clone()),
            ("an empty token", String::new()),
        ] {
            let mut request = body.clone();
            request["nextToken"] = json!(token);
            let (status, refused) = send(&router, "POST", &path, Some(request)).await;
            assert_eq!(
                (status, error_code(&refused), message(&refused)),
                (400, expected_code, expected_message),
                "case {case} with {why}: expected 400 {expected_code} {expected_message:?}, got \
                 {status} with {refused:?}"
            );
        }
    }

    // The two surfaces that page with query parameters, refused the same way.
    for (case, path, expected_message) in [
        (
            "ListBatchEvaluations",
            "/evaluations/batch-evaluate?nextToken=not-a-token",
            "The provided nextToken is invalid. Use the nextToken value returned by a previous \
             request.",
        ),
        (
            "ListABTests",
            "/ab-tests?nextToken=not-a-token",
            "The provided nextToken is invalid. Use the nextToken value returned by a previous \
             request.",
        ),
    ] {
        let (status, refused) = send(&router, "GET", path, None).await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (400, "ValidationException", expected_message),
            "case {case}: expected 400 ValidationException {expected_message:?}, got {status} \
             with {refused:?}"
        );
    }
}

/// RULE 2: a token is bound to the listing that issued it — the resource it was read from
/// and the criteria that selected it — so replaying it elsewhere resumes nothing, while
/// replaying it under the very same request resumes the page after it.
#[tokio::test]
async fn a_page_token_is_bound_to_the_listing_that_issued_it() {
    let router = emulator();
    for at in 1..=3 {
        create_record(&router, MEMORY, at).await;
    }
    create_record(&router, OTHER_MEMORY, 9).await;
    create_record(&router, OTHER_MEMORY, 10).await;

    let records = |memory: &str| format!("/memories/{}/memoryRecords", label(memory));

    // A token this listing issued for THIS container resumes it.
    let (status, first) = send(
        &router,
        "POST",
        &records(MEMORY),
        Some(json!({"namespace": NAMESPACE, "maxResults": 1})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the first page\": expected HTTP 200, got {status} with {first:?}"
    );
    let own = token_of("the first page", &first);
    let (status, resumed) = send(
        &router,
        "POST",
        &records(MEMORY),
        Some(json!({"namespace": NAMESPACE, "maxResults": 1, "nextToken": own.clone()})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"its own token\": expected HTTP 200, got {status} with {resumed:?}"
    );
    assert_eq!(
        resumed["memoryRecordSummaries"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "case \"its own token\": expected the next page, got {resumed:?}"
    );

    // (case, the request the token is replayed under)
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "another container's listing",
            records(OTHER_MEMORY),
            json!({"namespace": NAMESPACE, "maxResults": 1, "nextToken": own.clone()}),
        ),
        (
            "another namespace scope",
            records(MEMORY),
            json!({"namespace": "/paging/elsewhere/", "maxResults": 1, "nextToken": own.clone()}),
        ),
        (
            "another strategy association",
            records(MEMORY),
            json!({
                "namespace": NAMESPACE,
                "memoryStrategyId": "CUSTOM",
                "maxResults": 1,
                "nextToken": own.clone(),
            }),
        ),
    ];
    for (case, path, request) in rows {
        let (status, refused) = send(&router, "POST", &path, Some(request)).await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (400, "InvalidInputException", "Provided next token is not valid"),
            "case {case:?}: expected the listing's own token refusal, got {status} with \
             {refused:?}"
        );
    }
}

/// RULE 2, the events listing: a token it issued for one metadata filter, replayed under
/// another, is refused as THAT disagreement — which is a different sentence from the one a
/// token it never issued earns.
#[tokio::test]
async fn an_events_page_token_is_bound_to_the_metadata_filter_that_issued_it() {
    let router = emulator();
    for at in 1..=3 {
        create_event(&router, MEMORY, at, "glaze").await;
    }

    let events = format!(
        "/memories/{}/actor/{}/sessions/{}",
        label(MEMORY),
        label(ACTOR),
        label(SESSION)
    );
    let filter = |topic: &str| {
        json!({"filter": {"eventMetadata": [{
            "left": {"metadataKey": "topic"},
            "operator": "EQUALS_TO",
            "right": {"metadataValue": {"stringValue": topic}},
        }]}})
    };

    let mut request = filter("glaze");
    request["maxResults"] = json!(1);
    let (status, first) = send(&router, "POST", &events, Some(request.clone())).await;
    assert_eq!(
        status, 200,
        "case \"the first filtered page\": expected HTTP 200, got {status} with {first:?}"
    );
    let own = token_of("the first filtered page", &first);

    // The same filter resumes the page after it.
    request["nextToken"] = json!(own.clone());
    let (status, resumed) = send(&router, "POST", &events, Some(request)).await;
    assert_eq!(
        status, 200,
        "case \"the same filter\": expected HTTP 200, got {status} with {resumed:?}"
    );

    // (case, the filter the token is replayed under)
    let rows: Vec<(&str, Value)> = vec![
        ("another metadata value", filter("clay")),
        (
            "another metadata key",
            json!({"filter": {"eventMetadata": [{
                "left": {"metadataKey": "mood"},
                "operator": "EXISTS",
            }]}}),
        ),
        ("no filter at all", json!({})),
    ];
    for (case, mut replayed) in rows {
        replayed["maxResults"] = json!(1);
        replayed["nextToken"] = json!(own.clone());
        let (status, refused) = send(&router, "POST", &events, Some(replayed)).await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ValidationException",
                "Initial metadata filter in the token does not match provided metadata filter"
            ),
            "case {case:?}: expected the filter disagreement, got {status} with {refused:?}"
        );
    }

    // A token this listing never issued is still the OTHER sentence, so a client can tell
    // the two conditions apart.
    let (status, refused) = send(
        &router,
        "POST",
        &events,
        Some(json!({"nextToken": "not-a-token"})),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (400, "ValidationException", "Invalid next token."),
        "case \"a token it never issued\": expected the unissued-token sentence, got {status} \
         with {refused:?}"
    );
}
