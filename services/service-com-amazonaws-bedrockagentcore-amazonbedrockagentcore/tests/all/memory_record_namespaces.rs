// SPDX-License-Identifier: CC0-1.0

//! The FORM a memory-record namespace is held and addressed in, and the SCOPE a read is
//! answered from.
//!
//! THE RULES, as the long-term memory record plane keeps them:
//!
//! 1. a namespace a record is CREATED (or updated) under is stored in one canonical form —
//!    the path wrapped in exactly one leading and one trailing `/` — whichever spelling the
//!    entry stated, so every spelling of one path names one stored namespace;
//! 2. a namespace a request ADDRESSES ONE RECORD by (`namespace` as the `@httpQuery` of
//!    `GetMemoryRecord` / `DeleteMemoryRecord`) is taken only in that canonical form: any
//!    other spelling is refused 400 `ValidationException` with the form requirement over the
//!    value as stated;
//! 3. a read or delete so scoped answers only for a record that namespace holds: a sibling
//!    namespace, and the parent hierarchy of the one the record sits in, are 404
//!    `ResourceNotFoundException`;
//! 4. a namespace a LISTING or a relevance search narrows by is a FILTER rather than an
//!    address, so it is taken in whichever spelling of the path the request states and
//!    selects the same records — while a listing that states NO namespace scope at all is
//!    refused 400 `ValidationException`.
//!
//! The rows span what the rules generalise over: the SPELLING of the path (bare, leading
//! separator only, trailing separator only, doubled separators, the canonical form), the
//! DEPTH of the path (one level, several, a wildcard level), which OPERATION states it (the
//! batch create, the per-record read and delete, the listing, the relevance search) and
//! which namespace of the container the request asks for (the record's own, a sibling, the
//! parent).
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so the routes, status codes and `restJson1` error bodies are exercised.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::{create_memory, label};

/// The container this suite writes into (`MemoryId`: length 12.., pattern
/// `^(arn:...:memory/)?[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$`).
const MEMORY: &str = "nsform-memory-0123456789";

/// The emulator, with request authentication off so a test signs nothing. The container is
/// created through the shared inventory the CONTROL plane's `CreateMemory` writes.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_memory(&engine, MEMORY);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Send one request and return its status and parsed JSON body.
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

/// The wire error code of a refusal (`__type` on `restJson1`).
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The refusal's sentence.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// Create one record under `namespace`, answering the id the service minted for it.
async fn create_record(router: &MultiServiceRouter, case: &str, namespace: &str) -> String {
    // `RequestIdentifier` is `^[a-zA-Z0-9_-]+$` (length 1..80), so the case's own name is
    // carried in that alphabet.
    let tracked: String = case
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character } else { '-' })
        .collect();
    let (status, created) = send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords/batchCreate", label(MEMORY)),
        Some(json!({"records": [{
            "requestIdentifier": format!("req-{tracked}"),
            "namespaces": [namespace],
            "content": {"text": format!("remembered for {case}")},
            "timestamp": 1_700_000_000,
        }]})),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from BatchCreateMemoryRecords, got {status} with \
         {created:?}"
    );
    created["successfulRecords"][0]["memoryRecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted record id, got {created:?}"))
        .to_string()
}

/// `GetMemoryRecord`, with the optional `namespace` query when the case states one.
async fn read(
    router: &MultiServiceRouter,
    record: &str,
    namespace: Option<&str>,
) -> (u16, Value) {
    let mut path = format!(
        "/memories/{}/memoryRecord/{}",
        label(MEMORY),
        label(record)
    );
    if let Some(namespace) = namespace {
        path.push_str(&format!("?namespace={}", label(namespace)));
    }
    send(router, "GET", &path, None).await
}

/// `DeleteMemoryRecord`, with the optional `namespace` query when the case states one.
async fn remove(
    router: &MultiServiceRouter,
    record: &str,
    namespace: Option<&str>,
) -> (u16, Value) {
    let mut path = format!(
        "/memories/{}/memoryRecords/{}",
        label(MEMORY),
        label(record)
    );
    if let Some(namespace) = namespace {
        path.push_str(&format!("?namespace={}", label(namespace)));
    }
    send(router, "DELETE", &path, None).await
}

/// `ListMemoryRecords` with whatever narrowing the case states.
async fn list(router: &MultiServiceRouter, narrowing: Value) -> (u16, Value) {
    send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords", label(MEMORY)),
        Some(narrowing),
    )
    .await
}

/// `RetrieveMemoryRecords` with whatever scope the case states, over a query every record
/// of this suite shares a term with.
async fn retrieve(router: &MultiServiceRouter, scope: Value) -> (u16, Value) {
    let mut body = json!({"searchCriteria": {"searchQuery": "remembered"}});
    if let Some(members) = scope.as_object() {
        for (key, value) in members {
            body[key] = value.clone();
        }
    }
    send(
        router,
        "POST",
        &format!("/memories/{}/retrieve", label(MEMORY)),
        Some(body),
    )
    .await
}

/// The namespaces one reported record or summary carries.
fn namespaces(record: &Value) -> Vec<String> {
    record["namespaces"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|namespace| namespace.as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE 1: every spelling of one path is stored as that path wrapped in exactly one leading
/// and one trailing `/`, and the read reports the canonical form rather than the spelling
/// the entry used.
#[tokio::test]
async fn a_created_namespace_is_stored_in_one_canonical_form() {
    let router = emulator();

    // (case, the namespace the entry stated, the namespace it is stored under)
    let rows: [(&str, &str, &str); 8] = [
        ("a bare single level", "kitchen", "/kitchen/"),
        ("a bare path", "kitchen/recipes", "/kitchen/recipes/"),
        ("a leading separator only", "/kitchen/recipes", "/kitchen/recipes/"),
        ("a trailing separator only", "kitchen/recipes/", "/kitchen/recipes/"),
        ("the canonical form itself", "/kitchen/recipes/", "/kitchen/recipes/"),
        ("doubled separators at the ends", "//kitchen/recipes//", "/kitchen/recipes/"),
        ("a deep path", "t/tenant-7/actor/alpha/facts", "/t/tenant-7/actor/alpha/facts/"),
        ("a wildcard level", "kitchen/*", "/kitchen/*/"),
    ];

    for (case, stated, stored) in rows {
        let record = create_record(&router, case, stated).await;
        let (status, read_back) = read(&router, &record, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetMemoryRecord, got {status} with \
             {read_back:?}"
        );
        assert_eq!(
            namespaces(&read_back["memoryRecord"]),
            vec![stored.to_string()],
            "case {case:?}: expected the record stored under [{stored}], got {:?}",
            namespaces(&read_back["memoryRecord"])
        );
    }
}

/// RULE 2: a per-record read or delete scoped by a namespace stated in any other form is
/// refused with the form requirement over the value as stated — and the canonical form of
/// the same path is served.
#[tokio::test]
async fn a_record_addressed_by_an_unnormalized_namespace_is_refused() {
    let router = emulator();
    let record = create_record(&router, "pottery", "pottery/glazes").await;

    // (case, the namespace the request stated)
    let rows: [(&str, &str); 5] = [
        ("a bare path", "pottery/glazes"),
        ("a leading separator only", "/pottery/glazes"),
        ("a trailing separator only", "pottery/glazes/"),
        ("doubled leading separators", "//pottery/glazes/"),
        ("a lone separator, which carries no path", "/"),
    ];
    for (case, stated) in rows {
        for (operation, answered) in [
            ("GetMemoryRecord", read(&router, &record, Some(stated)).await),
            (
                "DeleteMemoryRecord",
                remove(&router, &record, Some(stated)).await,
            ),
        ] {
            let (status, body) = answered;
            assert_eq!(
                (status, error_code(&body)),
                (400, "ValidationException"),
                "case {case:?} on {operation}: expected 400 ValidationException, got {status} \
                 with {body:?}"
            );
            assert_eq!(
                message(&body),
                format!(
                    "namespace '{stated}' is not normalized. Use one leading and one trailing \
                     '/'."
                ),
                "case {case:?} on {operation}: expected the form requirement over {stated:?}, \
                 got {:?}",
                message(&body)
            );
        }
    }

    // The canonical form of that very path is served, and the delete removes the record.
    let (status, served) = read(&router, &record, Some("/pottery/glazes/")).await;
    assert_eq!(
        (status, error_code(&served)),
        (200, ""),
        "case \"the canonical form\": expected HTTP 200, got {status} with {served:?}"
    );
    let (status, deleted) = remove(&router, &record, Some("/pottery/glazes/")).await;
    assert_eq!(
        status, 200,
        "case \"the canonical form on the delete\": expected HTTP 200, got {status} with \
         {deleted:?}"
    );
}

/// RULE 3: a read or delete scoped by a namespace the record is not stored under addresses
/// no record — a sibling namespace and the parent hierarchy alike — and the record stays
/// where it was.
#[tokio::test]
async fn a_record_is_read_only_under_the_namespace_it_is_stored_in() {
    let router = emulator();
    let record = create_record(&router, "alpha", "/x/alpha/").await;

    // (case, the namespace the request scoped by, whether it holds the record)
    let rows: [(&str, Option<&str>, bool); 5] = [
        ("no namespace at all", None, true),
        ("the namespace it is stored in", Some("/x/alpha/"), true),
        ("a sibling namespace", Some("/x/beta/"), false),
        ("the parent hierarchy", Some("/x/"), false),
        ("a level beneath it", Some("/x/alpha/facts/"), false),
    ];
    for (case, scope, holds) in rows {
        let (status, body) = read(&router, &record, scope).await;
        if holds {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with {body:?}"
            );
            assert_eq!(
                body["memoryRecord"]["memoryRecordId"].as_str(),
                Some(record.as_str()),
                "case {case:?}: expected the record back, got {body:?}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body)),
                (404, "ResourceNotFoundException"),
                "case {case:?}: expected 404 ResourceNotFoundException, got {status} with \
                 {body:?}"
            );
            // A delete scoped the same way removes nothing, so the record is still there.
            let (status, refused) = remove(&router, &record, scope).await;
            assert_eq!(
                (status, error_code(&refused)),
                (404, "ResourceNotFoundException"),
                "case {case:?} on DeleteMemoryRecord: expected 404 ResourceNotFoundException, \
                 got {status} with {refused:?}"
            );
            let (status, still_there) = read(&router, &record, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the record to stay, got {status} with {still_there:?}"
            );
        }
    }
}

/// RULE 4: a listing or a relevance search takes its namespace scope in whichever spelling
/// of the path the request states — every spelling selects the same record — and a listing
/// that states no scope at all is refused.
#[tokio::test]
async fn a_listing_takes_its_namespace_scope_in_any_spelling_but_needs_one() {
    let router = emulator();
    let record = create_record(&router, "listed", "studio/notes").await;

    // (case, the namespace scope the request stated)
    let spellings: [(&str, &str); 5] = [
        ("the canonical form", "/studio/notes/"),
        ("a bare path", "studio/notes"),
        ("a leading separator only", "/studio/notes"),
        ("a trailing separator only", "studio/notes/"),
        ("doubled separators at the ends", "//studio/notes//"),
    ];
    for (case, stated) in spellings {
        for (operation, answered) in [
            ("ListMemoryRecords", list(&router, json!({"namespace": stated})).await),
            (
                "RetrieveMemoryRecords",
                retrieve(&router, json!({"namespace": stated})).await,
            ),
        ] {
            let (status, body) = answered;
            assert_eq!(
                status, 200,
                "case {case:?} on {operation}: expected HTTP 200, got {status} with {body:?}"
            );
            let reported: Vec<String> = body["memoryRecordSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|summary| {
                    summary["memoryRecordId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect();
            assert_eq!(
                reported,
                vec![record.clone()],
                "case {case:?} on {operation}: expected exactly the record stored under that \
                 path, got {body:?}"
            );
        }
    }

    // The hierarchy above it selects it too, in either spelling.
    for (case, path) in [("the bare hierarchy", "studio"), ("the wrapped hierarchy", "/studio/")] {
        let (status, body) = list(&router, json!({"namespacePath": path})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body:?}"
        );
        assert_eq!(
            body["memoryRecordSummaries"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            1,
            "case {case:?}: expected the record under that hierarchy, got {body:?}"
        );
    }

    // A listing that scopes by neither member is refused with the one fixed sentence.
    for (case, narrowing) in [
        ("no member at all", json!({})),
        ("only a page size", json!({"maxResults": 10})),
        (
            "only a strategy association",
            json!({"memoryStrategyId": "CUSTOM"}),
        ),
    ] {
        let (status, body) = list(&router, narrowing).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body:?}"
        );
        assert_eq!(
            message(&body),
            "At least one of 'namespace' or 'namespacePath' must be provided",
            "case {case:?}: expected the scope requirement, got {:?}",
            message(&body)
        );
    }
}
