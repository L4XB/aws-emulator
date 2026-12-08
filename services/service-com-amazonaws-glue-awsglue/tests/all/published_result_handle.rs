// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the HANDLE `PublishDataQualityResultV2` hands a client back: the
//! `ResultId` it answers with, which is the whole address of the published result.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE — an identifier this service MINTS for a record it creates is an opaque per-creation
//! handle: it satisfies the constraints the model puts on the member that carries it, it is
//! drawn per creation rather than computed from the request (so two creations never share one,
//! whatever they carry, and no content of the request can be read out of it), it is STORED on
//! the record (so every later read of that record answers the same handle), and every
//! operation that takes the handle resolves the same record by it. The literal characters of
//! any one minted handle are the value of one run and are not part of the contract: the model
//! gives `ResultId` no `@pattern`, prefix or format beyond `HashString`'s length and printable
//! charset (`smithy_query operation="PublishDataQualityResultV2"`).
//!
//! The rows of the table differ along what the publish carries — how many rule results and
//! dimensions, which `Score` (both published bounds), the length of the `EvaluationContext`
//! (the shortest and the longest `NameString` the model admits), whether a ruleset name, an
//! execution window, tags or descriptors are stated — because none of that decides anything
//! about the handle.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, emulator_on, error_code, ok};

/// The most characters a minted `ResultId` may carry: `HashString`'s `@length` max, the shape
/// `PublishDataQualityResultV2Response$ResultId` targets
/// (`smithy_query operation="PublishDataQualityResultV2"`).
const MAX_RESULT_ID_LENGTH: usize = 255;

/// The most characters an `EvaluationContext` may carry: `NameString`'s `@length` max, the
/// shape that member targets (same source as [`MAX_RESULT_ID_LENGTH`]).
const MAX_EVALUATION_CONTEXT_LENGTH: usize = 255;

/// An instant inside the window the publishes below state: whole seconds since the epoch, a
/// fixed value, so nothing here depends on how fast the host runs.
const STARTED_ON: i64 = 1_735_689_600;

/// Assert that `result_id` satisfies every constraint the model puts on the member that
/// carries it: `HashString`, `@required`, `@length 1..255`, and a `@pattern` that admits the
/// printable characters and the tab and no other control character.
fn assert_modelled_handle(case: &str, result_id: &str) {
    let length = result_id.chars().count();
    assert!(
        (1..=MAX_RESULT_ID_LENGTH).contains(&length),
        "case {case:?}: a ResultId carries 1..{MAX_RESULT_ID_LENGTH} characters, got {length} \
         in {result_id:?}"
    );
    let outside: Vec<char> = result_id
        .chars()
        .filter(|character| *character != '\t' && character.is_control())
        .collect();
    assert!(
        outside.is_empty(),
        "case {case:?}: the ResultId's charset admits no control character but the tab, got \
         {outside:?} in {result_id:?}"
    );
}

/// The `ResultId` a publish answers with.
async fn publish(router: &MultiServiceRouter, request: &Value) -> String {
    let published = ok(router, "PublishDataQualityResultV2", request).await;
    published
        .get("ResultId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the publish must answer a ResultId, got {published}"))
        .to_string()
}

/// `request` with `token` as its `ClientToken` (`ClientTokenString`, `@length 1..64`,
/// `@pattern ^[a-zA-Z0-9_-]+$`).
fn with_token(request: &Value, token: &str) -> Value {
    let mut body = request.clone();
    body["ClientToken"] = json!(token);
    body
}

/// The `ResultId`s `ListDataQualityResultsV2` reports.
async fn listed_ids(router: &MultiServiceRouter) -> Vec<String> {
    let listed = ok(router, "ListDataQualityResultsV2", &json!({})).await;
    listed
        .get("Results")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("a listing must report Results, got {listed}"))
        .iter()
        .map(|result| {
            result
                .get("ResultId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("every listed result carries a ResultId, got {result}"))
                .to_string()
        })
        .collect()
}

/// The publishes the table below is driven with: (case, the request body, the strings of that
/// request no handle may carry).
fn rows() -> Vec<(&'static str, Value, Vec<String>)> {
    vec![
        (
            "the smallest publish the model admits",
            json!({
                "Dimensions": { "cluster": "handle-cluster-1" },
                "EvaluationContext": "a",
                "Score": 0.0,
                "RuleResults": [],
            }),
            vec!["handle-cluster-1".to_string(), "a".to_string()],
        ),
        (
            "a publish carrying rule results, tags and descriptors",
            json!({
                "Dimensions": { "cluster": "handle-cluster-2", "stage": "prod" },
                "Tags": { "team": "handle-team" },
                "Descriptors": { "owner": "handle-owner" },
                "EvaluationContext": "handle-context-rules",
                "RulesetName": "handle-ruleset",
                "Score": 1.0,
                "RuleResults": [
                    { "Name": "Rule_1", "Result": "PASS" },
                    { "Name": "Rule_2", "Result": "FAIL" },
                ],
            }),
            vec![
                "handle-context-rules".to_string(),
                "handle-ruleset".to_string(),
                "handle-team".to_string(),
                "handle-owner".to_string(),
            ],
        ),
        (
            "a publish stating an execution window",
            json!({
                "Dimensions": { "cluster": "handle-cluster-3" },
                "EvaluationContext": "handle-context-window",
                "ExecutionStartedOn": STARTED_ON,
                "ExecutionCompletedOn": STARTED_ON + 60,
                "Score": 0.5,
                "RuleResults": [{ "Name": "Rule_1", "Result": "PASS" }],
            }),
            vec!["handle-context-window".to_string()],
        ),
        (
            "a publish whose evaluation context is the longest the model admits",
            json!({
                "Dimensions": { "cluster": "handle-cluster-4" },
                "EvaluationContext": "c".repeat(MAX_EVALUATION_CONTEXT_LENGTH),
                "Score": 0.75,
                "RuleResults": [],
            }),
            vec!["c".repeat(MAX_EVALUATION_CONTEXT_LENGTH)],
        ),
    ]
}

/// Every publish is answered with its OWN opaque handle: one inside the constraints the model
/// puts on the member, carrying nothing of the request, distinct from every other publish's,
/// stable across reads, and resolving the published result through each operation that takes
/// it.
#[tokio::test]
async fn every_publish_is_answered_with_its_own_opaque_handle() {
    let router = emulator();
    let mut minted: Vec<String> = Vec::new();

    for (index, (case, request, request_text)) in rows().iter().enumerate() {
        let token = format!("handle-tok-{index}");
        let result_id = publish(&router, &with_token(request, &token)).await;
        assert_modelled_handle(case, &result_id);

        // A handle is DRAWN, not derived: nothing the publish carried — not the token it is
        // idempotent over, not the context, the ruleset, a tag or a descriptor — can be read
        // out of it.
        assert!(
            !result_id.contains(&token),
            "case {case:?}: the handle carries nothing of the request, got {result_id:?} for \
             token {token:?}"
        );
        for carried in request_text {
            // A value of one or two characters says nothing: any handle of 40 characters
            // drawn over an alphabet of 16 carries most of them, so only a value long
            // enough to tell an echo from a draw is asked about.
            if carried.chars().count() < 4 {
                continue;
            }
            assert!(
                !result_id.contains(carried.as_str()),
                "case {case:?}: the handle carries nothing of the request, got {result_id:?} \
                 carrying {carried:?}"
            );
        }
        assert!(
            !minted.contains(&result_id),
            "case {case:?}: every publish mints its own handle, got {result_id:?} twice"
        );
        minted.push(result_id.clone());

        // The handle is STORED on the record: two reads of it answer the same handle, and the
        // V1 read of the one result namespace resolves it too.
        for attempt in 0..2 {
            let read = ok(
                &router,
                "GetDataQualityResultV2",
                &json!({ "ResultId": result_id }),
            )
            .await;
            assert_eq!(
                read.get("ResultId").and_then(Value::as_str),
                Some(result_id.as_str()),
                "case {case:?}: read {attempt} must report the handle it was addressed by, got \
                 {read}"
            );
        }
        let v1 = ok(
            &router,
            "GetDataQualityResult",
            &json!({ "ResultId": result_id }),
        )
        .await;
        assert_eq!(
            v1.get("ResultId").and_then(Value::as_str),
            Some(result_id.as_str()),
            "case {case:?}: the single-result read of the one namespace resolves the handle, \
             got {v1}"
        );
        let batch = ok(
            &router,
            "BatchGetDataQualityResultV2",
            &json!({ "ResultIds": [result_id] }),
        )
        .await;
        assert_eq!(
            batch["Results"]
                .as_array()
                .and_then(|results| results.first())
                .and_then(|result| result.get("ResultId"))
                .and_then(Value::as_str),
            Some(result_id.as_str()),
            "case {case:?}: the batch read resolves the handle, got {batch}"
        );

        // The retry of a publish is answered with the handle that publish already minted, and
        // records nothing: the handle belongs to the record, not to the call.
        let retried = publish(&router, &with_token(request, &token)).await;
        assert_eq!(
            retried, result_id,
            "case {case:?}: the retry of a publish answers the handle it minted"
        );
    }

    let mut listed = listed_ids(&router).await;
    listed.sort();
    minted.sort();
    assert_eq!(
        listed, minted,
        "the listing reports exactly the handles the publishes minted, and no retry added one"
    );
}

/// The handle is not a function of the request: the SAME publish — same body, same
/// `ClientToken` — is answered with a different handle by a different store, and two publishes
/// of one body under two tokens are two records with two handles.
#[tokio::test]
async fn the_handle_is_drawn_per_publish_and_not_computed_from_the_request() {
    // (case, the body both publishes carry)
    let bodies: Vec<(&str, Value)> = vec![
        (
            "the smallest publish the model admits",
            json!({
                "Dimensions": { "cluster": "drawn-cluster-1" },
                "EvaluationContext": "drawn-context",
                "Score": 0.0,
                "RuleResults": [],
            }),
        ),
        (
            "a publish carrying rule results",
            json!({
                "Dimensions": { "cluster": "drawn-cluster-2" },
                "EvaluationContext": "drawn-context-rules",
                "RulesetName": "drawn-ruleset",
                "Score": 1.0,
                "RuleResults": [{ "Name": "Rule_1", "Result": "PASS" }],
            }),
        ),
    ];

    for (case, body) in &bodies {
        let request = with_token(body, "drawn-tok");

        // Two stores, one request: a handle computed from the request's content would be the
        // same value twice.
        let first_store = emulator();
        let second_store = emulator_on(Arc::new(engine::InMemoryEngine::new()));
        let first = publish(&first_store, &request).await;
        let second = publish(&second_store, &request).await;
        assert_modelled_handle(case, &first);
        assert_modelled_handle(case, &second);
        assert_ne!(
            first, second,
            "case {case:?}: one publish is answered with a drawn handle, so two stores cannot \
             answer the same one"
        );

        // One store, one body, two tokens: two publishes, two records, two handles, both
        // resolvable.
        let other = publish(&first_store, &with_token(body, "drawn-tok-other")).await;
        assert_ne!(
            other, first,
            "case {case:?}: a second publish of the same body is its own record with its own \
             handle"
        );
        let mut listed = listed_ids(&first_store).await;
        listed.sort();
        let mut both = vec![first.clone(), other.clone()];
        both.sort();
        assert_eq!(
            listed, both,
            "case {case:?}: the store holds both publishes, each under its own handle"
        );

        // A handle no publish of this store minted resolves nothing — the handle addresses ONE
        // record, so the other store's is a miss here rather than a second name for this one.
        let (status, parsed) = call(
            &first_store,
            "GetDataQualityResultV2",
            &json!({ "ResultId": second }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: another store's handle names no result here, got {status} with \
             {parsed}"
        );
        assert!(
            error_code(&parsed).ends_with("EntityNotFoundException"),
            "case {case:?}: expected EntityNotFoundException, got {}",
            error_code(&parsed)
        );
    }
}
