// SPDX-License-Identifier: CC0-1.0

//! What `BatchCreateMemoryRecords` reports for each entry of one request, and what it
//! stores.
//!
//! THE RULE: the operation reports ONE OUTCOME PER ENTRY — `successfulRecords` and
//! `failedRecords`, both lists of `MemoryRecordOutput` carrying a `status`
//! (`SUCCEEDED` / `FAILED`), the `requestIdentifier` the entry was tracked by and an
//! `errorCode` / `errorMessage` (source: `smithy_query(query="operation",
//! operation="BatchCreateMemoryRecords")`). An entry the container cannot take is therefore
//! not a refusal of the CALL: it is reported under `failedRecords` and stored NOWHERE, while
//! every other entry of the same request is stored and reported under `successfulRecords` —
//! and a request whose every entry is refused still answers, with an empty
//! `successfulRecords`.
//!
//! What a container cannot take, each with the class its own condition carries:
//!
//! * an entry naming no namespace at all (`namespaces` is `@required` `@length(max: 1)`, so
//!   an empty list reaches the handler) — a refused value, 400;
//! * an entry naming a `memoryStrategyId` the memory does not have, the strategies being the
//!   CONTROL plane's — a resource that does not exist, 404;
//! * an entry whose `requestIdentifier` another entry of the same request already used, the
//!   FIRST of them being the one taken — a collision, 409.
//!
//! The rows span what the rule generalises over: WHICH fault an entry carries, WHERE it sits
//! among the entries (first, last, between two legal ones), how MANY entries are refused
//! (one, several, all of them), and whether the memory has strategies for an entry to name.
//!
//! Beside them: the `memoryRecordId` the operation MINTS for a stored record is `mem-`
//! followed by a lowercase UUID, which is the form every id of a record of this plane
//! carries — and an outcome names a record only when one exists for it to name, so an entry
//! this call stored nowhere carries no `memoryRecordId` member at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::{create_memory_with_strategies, label};

/// The container this suite writes into.
const MEMORY: &str = "entries-memory-0123456789";

/// The strategy the fixture container HAS, which is the only one an entry may name.
const HELD_STRATEGY: &str = "userPreference-abc123";

/// A `MemoryStrategyId` the container does NOT have (`^[a-zA-Z0-9][a-zA-Z0-9-_]*$`).
const ABSENT_STRATEGY: &str = "absentStrategy-0000000000";

/// The namespace every entry of this suite writes under, canonical already.
const NAMESPACE: &str = "/ledger/entries/";

/// The emulator, with request authentication off so a test signs nothing, and the container
/// created WITH its strategy through the plane that owns strategies.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_memory_with_strategies(&engine, MEMORY, &[HELD_STRATEGY]);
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

/// One entry: the identifier it is tracked by, the namespaces it names and the strategy it
/// asks to be grouped under.
fn entry(request_identifier: &str, namespaces: Value, strategy: Option<&str>) -> Value {
    let mut record = json!({
        "requestIdentifier": request_identifier,
        "namespaces": namespaces,
        "content": {"text": format!("content of {request_identifier}")},
        "timestamp": 1_700_000_000,
    });
    if let Some(strategy) = strategy {
        record["memoryStrategyId"] = json!(strategy);
    }
    record
}

/// A legal entry, which the container takes.
fn legal(request_identifier: &str) -> Value {
    entry(request_identifier, json!([NAMESPACE]), None)
}

/// `BatchCreateMemoryRecords` over `records`.
async fn batch_create(router: &MultiServiceRouter, records: Vec<Value>) -> (u16, Value) {
    send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords/batchCreate", label(MEMORY)),
        Some(json!({"records": records})),
    )
    .await
}

/// The `(requestIdentifier, status, errorCode, errorMessage)` of every outcome in one list.
fn outcomes(answer: &Value, member: &str) -> Vec<(String, String, Option<i64>, String)> {
    answer[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|outcome| {
            (
                outcome["requestIdentifier"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                outcome["status"].as_str().unwrap_or_default().to_string(),
                outcome["errorCode"].as_i64(),
                outcome["errorMessage"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// Every `requestIdentifier` the container holds a record for, read back through the
/// listing of the namespace this suite writes into.
async fn stored(router: &MultiServiceRouter) -> BTreeSet<String> {
    let (status, listed) = send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords", label(MEMORY)),
        Some(json!({"namespace": NAMESPACE, "maxResults": 100})),
    )
    .await;
    assert_eq!(
        status, 200,
        "reading the container back: expected HTTP 200 from ListMemoryRecords, got {status} \
         with {listed:?}"
    );
    // A stored record reports the content its entry carried, which is how a row tells which
    // of its entries was written.
    listed["memoryRecordSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            summary["content"]["text"]
                .as_str()
                .unwrap_or_default()
                .trim_start_matches("content of ")
                .to_string()
        })
        .collect()
}

/// RULE: each entry earns its own outcome — the legal ones stored and reported SUCCEEDED,
/// the rest reported FAILED with the class and sentence of their own condition and stored
/// nowhere.
#[tokio::test]
async fn each_entry_of_a_batch_create_earns_its_own_outcome() {
    // (case, the entries, the identifiers taken, the failed outcomes expected)
    type Row = (
        &'static str,
        Vec<Value>,
        Vec<&'static str>,
        Vec<(&'static str, i64, String)>,
    );
    let rows: Vec<Row> = vec![
        (
            "one legal entry",
            vec![legal("kept-one")],
            vec!["kept-one"],
            vec![],
        ),
        (
            "a legal entry naming the strategy the memory has",
            vec![entry("kept-strategy", json!([NAMESPACE]), Some(HELD_STRATEGY))],
            vec!["kept-strategy"],
            vec![],
        ),
        (
            "an entry with no namespace, after a legal one",
            vec![legal("kept-two"), entry("no-namespace", json!([]), None)],
            vec!["kept-two"],
            vec![(
                "no-namespace",
                400,
                "Namespaces list cannot be empty. At least one namespace is required."
                    .to_string(),
            )],
        ),
        (
            "an entry naming a strategy the memory does not have, before a legal one",
            vec![
                entry("unknown-strategy", json!([NAMESPACE]), Some(ABSENT_STRATEGY)),
                legal("kept-three"),
            ],
            vec!["kept-three"],
            vec![(
                "unknown-strategy",
                404,
                format!(
                    "Memory strategy id: {ABSENT_STRATEGY} does not exist for memory {MEMORY}."
                ),
            )],
        ),
        (
            "a repeated identifier, which the FIRST entry keeps",
            vec![legal("twice"), legal("twice")],
            vec!["twice"],
            vec![(
                "twice",
                409,
                "Duplicate request identifier: twice".to_string(),
            )],
        ),
        (
            "one fault of each kind beside one legal entry",
            vec![
                legal("kept-four"),
                entry("no-namespace", json!([]), None),
                entry("unknown-strategy", json!([NAMESPACE]), Some(ABSENT_STRATEGY)),
                legal("kept-four"),
            ],
            vec!["kept-four"],
            vec![
                (
                    "no-namespace",
                    400,
                    "Namespaces list cannot be empty. At least one namespace is required."
                        .to_string(),
                ),
                (
                    "unknown-strategy",
                    404,
                    format!(
                        "Memory strategy id: {ABSENT_STRATEGY} does not exist for memory \
                         {MEMORY}."
                    ),
                ),
                (
                    "kept-four",
                    409,
                    "Duplicate request identifier: kept-four".to_string(),
                ),
            ],
        ),
        (
            "every entry refused",
            vec![
                entry("all-bad-one", json!([]), None),
                entry("all-bad-two", json!([NAMESPACE]), Some(ABSENT_STRATEGY)),
            ],
            vec![],
            vec![
                (
                    "all-bad-one",
                    400,
                    "Namespaces list cannot be empty. At least one namespace is required."
                        .to_string(),
                ),
                (
                    "all-bad-two",
                    404,
                    format!(
                        "Memory strategy id: {ABSENT_STRATEGY} does not exist for memory \
                         {MEMORY}."
                    ),
                ),
            ],
        ),
    ];

    for (case, records, taken, refused) in rows {
        // A router of its own per row, so what one row stored is never another's.
        let router = emulator();
        let (status, answer) = batch_create(&router, records).await;
        assert_eq!(
            status, 201,
            "case {case:?}: a batch answers per-entry outcomes, so it is still 201 however \
             many entries it refused; got {status} with {answer:?}"
        );

        let successful: Vec<String> = outcomes(&answer, "successfulRecords")
            .into_iter()
            .map(|(identifier, status, _, _)| {
                assert_eq!(
                    status, "SUCCEEDED",
                    "case {case:?}: every successful outcome reports SUCCEEDED, got {status:?}"
                );
                identifier
            })
            .collect();
        assert_eq!(
            successful,
            taken.iter().map(ToString::to_string).collect::<Vec<String>>(),
            "case {case:?}: expected exactly {taken:?} taken, got {answer:?}"
        );

        let failed = outcomes(&answer, "failedRecords");
        let expected: Vec<(String, String, Option<i64>, String)> = refused
            .iter()
            .map(|(identifier, code, sentence)| {
                (
                    (*identifier).to_string(),
                    "FAILED".to_string(),
                    Some(*code),
                    sentence.clone(),
                )
            })
            .collect();
        assert_eq!(
            failed, expected,
            "case {case:?}: expected the refused entries {expected:?}, got {failed:?}"
        );

        // Nothing a refused entry carried was written, and everything a taken entry carried
        // was: the response and the store agree.
        let held = stored(&router).await;
        assert_eq!(
            held,
            taken
                .iter()
                .map(ToString::to_string)
                .collect::<BTreeSet<String>>(),
            "case {case:?}: expected exactly {taken:?} stored, got {held:?}"
        );
    }
}

/// RULE: the id a stored record is minted with is `mem-` followed by a lowercase UUID, and
/// two records of one request never share one.
#[tokio::test]
async fn a_minted_record_id_is_mem_and_a_lowercase_uuid() {
    let router = emulator();
    let (status, answer) = batch_create(
        &router,
        (1..=4).map(|at| legal(&format!("minted-{at}"))).collect(),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected HTTP 201 from BatchCreateMemoryRecords, got {status} with {answer:?}"
    );

    let minted: Vec<String> = answer["successfulRecords"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|outcome| {
            outcome["memoryRecordId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        minted.len(),
        4,
        "expected one id per entry, got {minted:?} from {answer:?}"
    );
    for id in &minted {
        assert!(
            is_mem_uuid(id),
            "case {id:?}: expected `mem-` and a lowercase UUID (which is also inside \
             `MemoryRecordId`: length 40..50, pattern ^mem-[a-zA-Z0-9-_]*$), got {id:?}"
        );
    }
    assert_eq!(
        minted.iter().collect::<BTreeSet<&String>>().len(),
        minted.len(),
        "expected every id to differ, got {minted:?}"
    );
}

/// RULE: a per-entry outcome names a record only when one exists for it to name — a stored
/// entry's outcome carries the `memoryRecordId` the create minted, and an entry stored
/// nowhere carries no `memoryRecordId` member at all.
///
/// `MemoryRecordOutput$memoryRecordId` targets `MemoryRecordId`, `@length(40..50)` with
/// pattern `^mem-[a-zA-Z0-9-_]*$` (source: `smithy_query(query="shape",
/// shape="MemoryRecordOutput")`), so no value of it stands for "no record".
///
/// The rows span what the rule generalises over: WHICH fault refused the entry (each of the
/// three conditions a container cannot take), how many entries are refused, and whether the
/// same request also stored entries beside them.
#[tokio::test]
async fn only_a_stored_entrys_outcome_names_a_record() {
    // (case, the entries, how many of them are stored)
    let rows: Vec<(&str, Vec<Value>, usize)> = vec![
        (
            "a refused entry beside a stored one",
            vec![legal("named-one"), entry("no-namespace", json!([]), None)],
            1,
        ),
        (
            "an entry naming a strategy the memory does not have",
            vec![
                legal("named-two"),
                entry("unknown-strategy", json!([NAMESPACE]), Some(ABSENT_STRATEGY)),
            ],
            1,
        ),
        (
            "a repeated identifier",
            vec![legal("named-thrice"), legal("named-thrice")],
            1,
        ),
        (
            "one fault of each kind, with two entries stored",
            vec![
                legal("named-four"),
                entry("no-namespace", json!([]), None),
                entry("unknown-strategy", json!([NAMESPACE]), Some(ABSENT_STRATEGY)),
                legal("named-five"),
                legal("named-four"),
            ],
            2,
        ),
        (
            "every entry refused",
            vec![
                entry("all-refused-one", json!([]), None),
                entry(
                    "all-refused-two",
                    json!([NAMESPACE]),
                    Some(ABSENT_STRATEGY),
                ),
            ],
            0,
        ),
    ];

    for (case, records, stored_entries) in rows {
        let router = emulator();
        let (status, answer) = batch_create(&router, records).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from BatchCreateMemoryRecords, got {status} with \
             {answer:?}"
        );

        let succeeded = answer["successfulRecords"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            succeeded.len(),
            stored_entries,
            "case {case:?}: expected {stored_entries} stored entries, got {answer:?}"
        );
        for outcome in &succeeded {
            let id = outcome["memoryRecordId"].as_str().unwrap_or_default();
            assert!(
                is_mem_uuid(id),
                "case {case:?}: a stored entry's outcome names the record it created, got \
                 {outcome:?}"
            );
        }

        let refused = answer["failedRecords"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !refused.is_empty(),
            "case {case:?}: the fixture must refuse at least one entry, got {answer:?}"
        );
        for outcome in &refused {
            assert_eq!(
                outcome.get("memoryRecordId"),
                None,
                "case {case:?}: an entry stored nowhere carries no memoryRecordId member, got \
                 {outcome:?}"
            );
            // The members a refused outcome DOES carry are the ones that identify the entry
            // and classify its rejection.
            assert_eq!(
                outcome["status"].as_str(),
                Some("FAILED"),
                "case {case:?}: expected a FAILED outcome, got {outcome:?}"
            );
            for member in ["requestIdentifier", "errorCode", "errorMessage"] {
                assert!(
                    outcome.get(member).is_some(),
                    "case {case:?}: a refused outcome carries {member:?}, got {outcome:?}"
                );
            }
        }
    }
}

/// Whether `id` is `mem-` followed by a lowercase hyphenated UUID (`8-4-4-4-12` hexadecimal
/// groups), which is also inside `MemoryRecordId`'s modelled length 40..50 and pattern
/// `^mem-[a-zA-Z0-9-_]*$`.
fn is_mem_uuid(id: &str) -> bool {
    let Some(uuid) = id.strip_prefix("mem-") else {
        return false;
    };
    let groups: Vec<&str> = uuid.split('-').collect();
    groups.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&groups)
            .all(|(width, group)| {
                group.len() == *width
                    && group
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
        && (40..=50).contains(&id.len())
}
