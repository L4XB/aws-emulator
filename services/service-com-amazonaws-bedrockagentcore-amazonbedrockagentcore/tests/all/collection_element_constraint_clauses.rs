// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the clause this service states when a constraint is broken by the
//! ELEMENTS of a collection, driven over HTTP through the same router the emulator serves
//! with.
//!
//! THE RULE: such a violation is ONE validation error about the COLLECTION member — no
//! element position and no `member` step in the path — and the requirement it states is every
//! constraint the ELEMENT shape declares, not just the one the submitted value broke. So a
//! caller is told what every element of that member has to satisfy, and two offending
//! elements of one collection are still one error.
//!
//! The rows span what the rule generalises over: WHICH operation carries the collection
//! (a memory-record batch create, the same batch update, a browser session start), how deeply
//! the request NESTS it (under a map entry's union value, under a structure, under a list of
//! unions), which constraint of the element shape the value broke, and whether the clause
//! closes with the element's presence requirement — and each pair is driven at the bound and
//! one past it, so the clause is read only where the value really is outside what its shape
//! admits.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::{create_memory, label};

/// The container the record batches are addressed to.
const MEMORY: &str = "clause-memory-0123456789";

/// The browser every account holds, so a session start needs no browser of its own.
const SYSTEM_BROWSER: &str = "aws.browser.v1";

/// The element constraint set `StringValueList`'s member declares, as a clause states it:
/// `StringListMemberValue` is `@length(1, 64)` with the text expression (source: smithy_query
/// query="shape" shape="StringValueList,StringListMemberValue").
const STRING_LIST_ELEMENT_SET: &str = "Member must satisfy constraint: [Member must have length \
     less than or equal to 64, Member must have length greater than or equal to 1, Member must \
     satisfy regular expression pattern: [a-zA-Z0-9\\s._:/=+@-]*]";

/// The element constraint set `DomainPatterns`'s member declares, as a clause states it:
/// `DomainPattern` is `@length(1, 253)` with the hostname expression (source: smithy_query
/// query="shape" shape="DomainPatterns,DomainPattern"), and the clause of this service's
/// browser surface closes with the element's presence requirement.
const DOMAIN_PATTERN_ELEMENT_SET: &str = "Member must satisfy constraint: [Member must have \
     length less than or equal to 253, Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: \
     (\\.)?[a-zA-Z0-9]([a-zA-Z0-9\\-]{0,61}[a-zA-Z0-9])?(\\.[a-zA-Z0-9]([a-zA-Z0-9\\-]{0,61}[a-zA-Z0-9])?)*, \
     Member must not be null]";

/// The emulator with this service on one shared engine, request authentication off so a test
/// signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    create_memory(&engine, MEMORY);
    router
}

/// Send one request and return its status and parsed JSON body.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The error code and message one answer carries.
fn refusal(body: &Value) -> (String, String) {
    (
        body["__type"].as_str().unwrap_or_default().to_string(),
        body["message"].as_str().unwrap_or_default().to_string(),
    )
}

/// One record of a batch create, carrying `values` under the metadata key `labels`.
fn record_with_labels(values: &[String]) -> Value {
    json!({
        "requestIdentifier": "one",
        "namespaces": ["support/facts/actor-1"],
        "content": {"text": "a fact"},
        "timestamp": 1_700_000_000,
        "metadata": {"labels": {"stringListValue": values}},
    })
}

/// A hostname of exactly `length` characters whose every label is inside the 63 characters
/// the element shape's expression admits, so only its LENGTH can be outside what the shape
/// admits.
fn hostname(length: usize) -> String {
    let mut built = String::new();
    while built.len() < length {
        if !built.is_empty() {
            built.push('.');
        }
        let room = length - built.len();
        built.push_str(&"a".repeat(room.min(63)));
    }
    built
}

/// RULE: a constraint one of a collection's elements broke is stated at the COLLECTION
/// member, with the element shape's whole declared set — through every operation of this
/// service that carries such a collection, at whatever depth it sits.
#[tokio::test]
async fn a_broken_element_constraint_is_stated_at_the_collection_member() {
    let router = emulator();
    let inside = "a".repeat(64);
    let past = "a".repeat(65);
    let pattern_inside = hostname(253);
    let pattern_past = hostname(254);

    // (case, the request, the member a clause is stated at, the element set it states)
    let rows: [(&str, &str, &str, Value, &str, &str); 6] = [
        (
            "a metadata value list whose second member is one character too long",
            "POST",
            "/memories/clause-memory-0123456789/memoryRecords/batchCreate",
            json!({"records": [record_with_labels(&[inside.clone(), past.clone()])]}),
            "records.1.member.metadata.labels.member.stringListValue",
            STRING_LIST_ELEMENT_SET,
        ),
        (
            "the same list on the batch UPDATE",
            "POST",
            "/memories/clause-memory-0123456789/memoryRecords/batchUpdate",
            json!({"records": [{
                // A well-formed `MemoryRecordId` no batch ever minted: `@length(40, 50)` with
                // the pattern `^mem-[a-zA-Z0-9-_]*$` (source: smithy_query query="shape"
                // shape="MemoryRecordId").
                "memoryRecordId": "mem-0000000000000000000000000000000000000001",
                "content": {"text": "a fact"},
                "timestamp": 1_700_000_000,
                "namespaces": ["support/facts/actor-1"],
                "metadata": {"labels": {"stringListValue": [past.clone()]}},
            }]}),
            "records.1.member.metadata.labels.member.stringListValue",
            STRING_LIST_ELEMENT_SET,
        ),
        (
            "two offending members of one list, which is still one error",
            "POST",
            "/memories/clause-memory-0123456789/memoryRecords/batchCreate",
            json!({"records": [record_with_labels(&[past.clone(), past.clone()])]}),
            "records.1.member.metadata.labels.member.stringListValue",
            STRING_LIST_ELEMENT_SET,
        ),
        (
            "a bypass domain pattern one character past its bound",
            "PUT",
            "/browsers/aws.browser.v1/sessions/start",
            json!({"proxyConfiguration": {
                "proxies": [{"externalProxy": {"server": "proxy.example.com", "port": 8080}}],
                "bypass": {"domainPatterns": [pattern_past.clone()]},
            }}),
            "proxyConfiguration.bypass.domainPatterns",
            DOMAIN_PATTERN_ELEMENT_SET,
        ),
        (
            "a proxy's own domain pattern, nested under a list of unions",
            "PUT",
            "/browsers/aws.browser.v1/sessions/start",
            json!({"proxyConfiguration": {
                "proxies": [{"externalProxy": {
                    "server": "proxy.example.com",
                    "port": 8080,
                    "domainPatterns": [pattern_past.clone()],
                }}],
            }}),
            "proxyConfiguration.proxies.1.member.externalProxy.domainPatterns",
            DOMAIN_PATTERN_ELEMENT_SET,
        ),
        (
            "an empty member, below the element shape's minimum",
            "POST",
            "/memories/clause-memory-0123456789/memoryRecords/batchCreate",
            json!({"records": [record_with_labels(&[String::new()])]}),
            "records.1.member.metadata.labels.member.stringListValue",
            STRING_LIST_ELEMENT_SET,
        ),
    ];

    for (case, method, path, body, member, element_set) in rows {
        let (status, answered) = send(&router, method, path, Some(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answered:?}"
        );
        assert_eq!(
            refusal(&answered),
            (
                "ValidationException".to_string(),
                format!(
                    "1 validation error detected: Value at '{member}' failed to satisfy \
                     constraint: {element_set}"
                )
            ),
            "case {case:?}: expected the clause at the collection member with the element \
             shape's whole set"
        );
    }

    // The positive control of each pair: a value AT the element shape's bound is admitted, so
    // the clause above is read only where the value really is outside what the shape admits.
    let (status, answered) = send(
        &router,
        "POST",
        "/memories/clause-memory-0123456789/memoryRecords/batchCreate",
        Some(json!({"records": [record_with_labels(&[inside])]})),
    )
    .await;
    assert_eq!(
        status, 201,
        "case a member at the element shape's maximum: expected HTTP 201, got {status} with \
         {answered:?}"
    );
    let (status, answered) = send(
        &router,
        "PUT",
        &format!("/browsers/{}/sessions/start", label(SYSTEM_BROWSER)),
        Some(json!({"proxyConfiguration": {
            "proxies": [{"externalProxy": {"server": "proxy.example.com", "port": 8080}}],
            "bypass": {"domainPatterns": [pattern_inside]},
        }})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a domain pattern at its bound: expected the session to start, got {status} with \
         {answered:?}"
    );
}
