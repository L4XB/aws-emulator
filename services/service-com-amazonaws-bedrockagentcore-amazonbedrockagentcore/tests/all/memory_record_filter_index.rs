// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the metadata filter of the long-term memory record reads, driven over
//! HTTP through the same router the emulator serves with.
//!
//! THE RULE: a metadata filter is evaluated through the container's own metadata INDEX — the
//! keys `CreateMemory` was given as `indexedKeys`, "metadata keys to index for filtering" — so
//! a filter naming a key the container does not index is refused with the modelled
//! `ValidationException` rather than answered from a scan a real filter would not have made,
//! and a filter naming one it does index selects the records whose metadata satisfies it.
//!
//! The rows span what the rule generalises over: which READ carries the filter (the listing
//! and the relevance search), whether the key is one the container indexes, which operator the
//! expression states, and whether the container indexes anything at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::{create_memory_indexing, label};

/// The container whose records are read, indexing one metadata key and no other.
const MEMORY: &str = "indexed-memory-0123456789";
/// The container that indexes NOTHING, which admits no filter at all.
const UNINDEXED_MEMORY: &str = "plain-memory-0123456789";
/// The key [`MEMORY`] indexes, and one it does not.
const INDEXED_KEY: &str = "topic";
/// See [`INDEXED_KEY`].
const UNINDEXED_KEY: &str = "mood";
/// The namespace the fixture records are stored under.
const NAMESPACE: &str = "/support/facts/actor-1/";

/// The emulator with this service on one shared engine, request authentication off so a test
/// signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    create_memory_indexing(&engine, MEMORY, &[INDEXED_KEY]);
    create_memory_indexing(&engine, UNINDEXED_MEMORY, &[]);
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

/// Store one record carrying `topic` under the fixture namespace.
async fn store_record(router: &MultiServiceRouter, identifier: &str, topic: &str) {
    let (status, created) = send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords/batchCreate", label(MEMORY)),
        Some(json!({"records": [{
            "requestIdentifier": identifier,
            "namespaces": [NAMESPACE],
            "content": {"text": format!("a fact about {topic}")},
            "timestamp": 1_700_000_000,
            "metadata": {
                INDEXED_KEY: {"stringValue": topic},
                UNINDEXED_KEY: {"stringValue": "calm"},
            },
        }]})),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture record {identifier} must be stored, got {status} with {created:?}"
    );
}

/// One metadata filter expression on `key`.
fn filter_on(key: &str, operator: &str, value: Option<Value>) -> Value {
    let mut expression = json!({"left": {"metadataKey": key}, "operator": operator});
    if let Some(value) = value {
        expression["right"] = json!({"metadataValue": value});
    }
    expression
}

/// RULE: a filter names an INDEXED key — one the container does not index is refused, and one
/// it does selects the records whose metadata satisfies the expression.
#[tokio::test]
async fn a_metadata_filter_names_a_key_the_container_indexes() {
    let router = emulator();
    store_record(&router, "travel", "travel").await;
    store_record(&router, "weather", "weather").await;

    // (case, the read, the container, the filter, how many records it reports — `None` for a
    // read the container refuses)
    let rows: [(&str, &str, &str, Value, Option<usize>); 6] = [
        (
            "the listing, filtering on the indexed key",
            "memoryRecords",
            MEMORY,
            filter_on(INDEXED_KEY, "EQUALS_TO", Some(json!({"stringValue": "travel"}))),
            Some(1),
        ),
        (
            "the listing, asking only whether the indexed key exists",
            "memoryRecords",
            MEMORY,
            filter_on(INDEXED_KEY, "EXISTS", None),
            Some(2),
        ),
        (
            "the listing, filtering on a key the container does not index",
            "memoryRecords",
            MEMORY,
            filter_on(UNINDEXED_KEY, "EQUALS_TO", Some(json!({"stringValue": "calm"}))),
            None,
        ),
        (
            "the listing, asking only whether an unindexed key exists",
            "memoryRecords",
            MEMORY,
            filter_on(UNINDEXED_KEY, "EXISTS", None),
            None,
        ),
        (
            "the relevance search, filtering on the indexed key",
            "retrieve",
            MEMORY,
            filter_on(INDEXED_KEY, "EQUALS_TO", Some(json!({"stringValue": "travel"}))),
            Some(1),
        ),
        (
            "the relevance search, filtering on a key the container does not index",
            "retrieve",
            MEMORY,
            filter_on(UNINDEXED_KEY, "EXISTS", None),
            None,
        ),
    ];

    for (case, read, memory, expression, reported) in rows {
        let body = if read == "memoryRecords" {
            json!({"namespace": NAMESPACE, "metadataFilters": [expression.clone()]})
        } else {
            json!({
                "namespace": NAMESPACE,
                "searchCriteria": {"searchQuery": "fact", "metadataFilters": [expression.clone()]},
            })
        };
        let (status, answered) = send(
            &router,
            "POST",
            &format!("/memories/{}/{read}", label(memory)),
            Some(body),
        )
        .await;
        match reported {
            None => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {answered:?}"
                );
                assert_eq!(
                    (
                        answered["__type"].as_str().unwrap_or_default(),
                        answered["message"].as_str().unwrap_or_default()
                    ),
                    (
                        "ValidationException",
                        format!("Filter key '{UNINDEXED_KEY}' is not a valid filter key").as_str()
                    ),
                    "case {case:?}: expected the refusal naming the key the filter stated"
                );
            }
            Some(expected) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} with {answered:?}"
                );
                assert_eq!(
                    answered["memoryRecordSummaries"]
                        .as_array()
                        .map_or(0, Vec::len),
                    expected,
                    "case {case:?}: expected {expected} record(s), got {answered:?}"
                );
            }
        }
    }

    // A container that indexes nothing admits no filter at all, whichever key it names.
    let (status, answered) = send(
        &router,
        "POST",
        &format!("/memories/{}/memoryRecords", label(UNINDEXED_MEMORY)),
        Some(json!({
            "namespace": NAMESPACE,
            "metadataFilters": [filter_on(INDEXED_KEY, "EXISTS", None)],
        })),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a container that indexes nothing: expected HTTP 400, got {status} with \
         {answered:?}"
    );
    assert_eq!(
        answered["message"].as_str().unwrap_or_default(),
        format!("Filter key '{INDEXED_KEY}' is not a valid filter key"),
        "case a container that indexes nothing: expected the refusal naming the key, got \
         {answered:?}"
    );
}
