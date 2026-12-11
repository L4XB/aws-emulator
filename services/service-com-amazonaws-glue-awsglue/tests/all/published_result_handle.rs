// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the HANDLE a publish of a data quality result answers with.
//!
//! RULE — the `ResultId` `PublishDataQualityResultV2` answers with is an OPAQUE handle this
//! service mints per publish: it is inside the constraints its member declares, it is DRAWN
//! rather than computed from what was published — so two publishes carrying identical content
//! are two results with two handles — it is repeated only for the retry of a publish, which is
//! the one the caller's `ClientToken` names, and it is the KEY the published result is
//! addressed by on every surface that takes a data quality result id. Nothing of the request
//! can be read out of it, and a read reports it back unchanged however often it is asked.
//!
//! What the member's constraints are, and so what this suite holds a handle to: `ResultId`
//! targets `glue#HashString`, `@required`, `@length 1..255`, `@pattern`
//! `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$` — the printable characters and
//! the tab — and the model pins no prefix, width or format
//! (`smithy_query(query="operation", operation="PublishDataQualityResultV2",
//! model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")`).
//! The characters of any ONE draw are that publish's own and are not part of the rule, which is
//! why no row here asserts a literal handle.
//!
//! The surfaces that take the handle BACK, and which this suite round-trips every handle
//! through: `GetDataQualityResultV2` and `BatchGetDataQualityResultV2` (the reads of a
//! published result), `GetDataQualityResult` and `BatchGetDataQualityResult` (the reads of the
//! one data quality result namespace of the account), and the two listings that correlate their
//! entries by it, `ListDataQualityResultsV2` and `ListDataQualityResults`.
//!
//! The rows differ along what the rule generalises over: how many dimensions, rule results,
//! analyzer results, observations, tags and descriptors a publish carries, which score it
//! reports (both published bounds included), whether it states a ruleset, an execution window,
//! an aggregate or none of them, how long its evaluation context is, and whether two publishes
//! carry the same content.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, ok, string_list};

/// The shortest handle the member admits: `HashString`'s own `@length` minimum.
const SHORTEST_HANDLE: usize = 1;

/// The longest handle the member admits: `HashString`'s own `@length` maximum.
const LONGEST_HANDLE: usize = 255;

/// Whether `handle` is a value the member that carries it admits: inside the declared length
/// ([`SHORTEST_HANDLE`]..=[`LONGEST_HANDLE`]) and carrying only characters the member's
/// `@pattern` admits — the printable characters and the tab, so no other control character and
/// neither of the two non-characters the pattern's ranges stop short of.
fn inside_the_members_constraints(handle: &str) -> bool {
    (SHORTEST_HANDLE..=LONGEST_HANDLE).contains(&handle.chars().count())
        && handle.chars().all(|character| {
            character == '\t'
                || ('\u{0020}'..='\u{D7FF}').contains(&character)
                || ('\u{E000}'..='\u{FFFD}').contains(&character)
                || character > '\u{FFFF}'
        })
}

/// One publish: the request body, and the text that must not be readable out of the handle it
/// is answered with.
struct Publish {
    /// What the row sends, apart from its `ClientToken`.
    request: Value,
    /// The strings the request carries that the handle must say nothing of: a handle computed
    /// from the request would carry one of them, and a drawn one cannot.
    carried: Vec<String>,
}

/// The publishes the tables below are driven with: one row per way a publish can differ, with
/// the text each row carries noted beside it.
fn publishes() -> Vec<(&'static str, Publish)> {
    vec![
        (
            "the smallest publish the model admits",
            Publish {
                request: json!({
                    "Dimensions": { "cluster": "handle-cluster-smallest" },
                    "EvaluationContext": "handle-ctx-smallest",
                    "Score": 0.5,
                    "RuleResults": [],
                }),
                carried: vec![
                    "handle-cluster-smallest".to_string(),
                    "handle-ctx-smallest".to_string(),
                ],
            },
        ),
        (
            "a publish scoring the lowest the model admits, with one rule result",
            Publish {
                request: json!({
                    "Dimensions": { "cluster": "handle-cluster-low", "project": "handle-project" },
                    "EvaluationContext": "handle-ctx-low",
                    "RulesetName": "handle-ruleset-low",
                    "Score": 0.0,
                    "RuleResults": [{ "Name": "Rule_1", "Result": "FAIL" }],
                }),
                carried: vec![
                    "handle-ctx-low".to_string(),
                    "handle-ruleset-low".to_string(),
                ],
            },
        ),
        (
            "a publish scoring the highest the model admits, with every optional member",
            Publish {
                request: json!({
                    "Dimensions": {
                        "cluster": "handle-cluster-high",
                        "application": "handle-application",
                        "workgroup": "handle-workgroup",
                    },
                    "Tags": { "team": "handle-team" },
                    "Descriptors": { "origin": "handle-origin" },
                    "EvaluationContext": "handle-ctx-high",
                    "RulesetName": "handle-ruleset-high",
                    "Score": 1.0,
                    "ExecutionStartedOn": 1_735_689_600,
                    "ExecutionCompletedOn": 1_735_689_900,
                    "RuleResults": [
                        { "Name": "Rule_1", "Result": "PASS" },
                        { "Name": "Rule_2", "Result": "PASS" },
                    ],
                    "AnalyzerResults": [{ "Name": "RowCount", "Description": "the row count" }],
                    "Observations": [{ "Description": "an observation" }],
                    "AggregatedMetrics": { "TotalRowsProcessed": 10.0 },
                }),
                carried: vec![
                    "handle-ctx-high".to_string(),
                    "handle-ruleset-high".to_string(),
                    "handle-workgroup".to_string(),
                ],
            },
        ),
        (
            "a publish whose evaluation context is the longest the member admits",
            Publish {
                request: json!({
                    "Dimensions": { "cluster": "handle-cluster-long" },
                    "EvaluationContext": "c".repeat(255),
                    "Score": 0.25,
                    "RuleResults": [{ "Name": "Rule_1", "Result": "PASS" }],
                }),
                carried: vec!["handle-cluster-long".to_string()],
            },
        ),
        (
            "a publish carrying exactly the content of the first row",
            Publish {
                request: json!({
                    "Dimensions": { "cluster": "handle-cluster-smallest" },
                    "EvaluationContext": "handle-ctx-smallest",
                    "Score": 0.5,
                    "RuleResults": [],
                }),
                carried: vec!["handle-ctx-smallest".to_string()],
            },
        ),
    ]
}

/// `request` published under `token`, answering the handle it was given.
async fn publish(router: &MultiServiceRouter, request: &Value, token: &str) -> String {
    let mut body = request.clone();
    body["ClientToken"] = json!(token);
    let published = ok(router, "PublishDataQualityResultV2", &body).await;
    published
        .get("ResultId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a publish must answer a ResultId, got {published}"))
        .to_string()
}

/// The `ResultId` member of the one result `operation` reports for `handle`.
async fn read_back(router: &MultiServiceRouter, operation: &str, handle: &str) -> Option<String> {
    let body = match operation {
        "BatchGetDataQualityResultV2" | "BatchGetDataQualityResult" => {
            json!({ "ResultIds": [handle] })
        }
        _ => json!({ "ResultId": handle }),
    };
    let answer = ok(router, operation, &body).await;
    let reported = match answer.get("Results").and_then(Value::as_array) {
        Some(results) => results.first().and_then(|result| result.get("ResultId")),
        None => answer.get("ResultId"),
    };
    reported.and_then(Value::as_str).map(str::to_string)
}

/// The `ResultId`s `operation` lists, in the order it listed them.
async fn listed(router: &MultiServiceRouter, operation: &str) -> Vec<String> {
    let listing = ok(router, operation, &json!({})).await;
    listing
        .get("Results")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{operation} must report Results, got {listing}"))
        .iter()
        .filter_map(|result| {
            result
                .get("ResultId")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

/// Every surface that takes a data quality result id back, so a handle is round-tripped
/// through all of them rather than through the one read the publish is usually followed by.
const READS_THAT_TAKE_A_HANDLE: [&str; 4] = [
    "GetDataQualityResultV2",
    "BatchGetDataQualityResultV2",
    "GetDataQualityResult",
    "BatchGetDataQualityResult",
];

/// Every publish is answered with a handle inside the constraints its member declares, no two
/// publishes share one, nothing of the request can be read out of one, and every read that
/// takes a result id back resolves the one result it addresses and reports the handle
/// unchanged.
#[tokio::test]
async fn every_publish_is_answered_with_its_own_opaque_handle() {
    let router = emulator();
    let mut minted: BTreeSet<String> = BTreeSet::new();

    for (index, (case, row)) in publishes().into_iter().enumerate() {
        let handle = publish(&router, &row.request, &format!("handle-token-{index}")).await;
        assert!(
            inside_the_members_constraints(&handle),
            "case {case}: the handle must be inside what ResultId declares (length \
             {SHORTEST_HANDLE}..={LONGEST_HANDLE}, the printable characters and the tab), got \
             {handle:?}"
        );
        assert!(
            minted.insert(handle.clone()),
            "case {case}: every publish is its own result, so it is given its own handle, got \
             {handle:?} a second time"
        );
        for carried in &row.carried {
            assert!(
                !handle.contains(carried),
                "case {case}: the handle is drawn, not computed from the publish, but \
                 {handle:?} carries {carried:?}"
            );
        }
        assert!(
            !handle.contains(&format!("handle-token-{index}")),
            "case {case}: the handle is not the caller's token, got {handle:?}"
        );

        // The handle is the KEY the result is addressed by: every read that takes one resolves
        // the result and reports the handle back, and asking twice changes nothing.
        for operation in READS_THAT_TAKE_A_HANDLE {
            assert_eq!(
                read_back(&router, operation, &handle).await.as_deref(),
                Some(handle.as_str()),
                "case {case}: {operation} must resolve the handle the publish minted and report \
                 it back, got nothing like it for {handle:?}"
            );
            assert_eq!(
                read_back(&router, operation, &handle).await.as_deref(),
                Some(handle.as_str()),
                "case {case}: a second read of an unchanged result must report the same handle, \
                 got something else for {handle:?}"
            );
        }
    }

    // Both listings of the namespace correlate their entries by the handles the publishes were
    // answered with, and by nothing else.
    for operation in ["ListDataQualityResultsV2", "ListDataQualityResults"] {
        let reported: BTreeSet<String> = listed(&router, operation).await.into_iter().collect();
        assert_eq!(
            reported, minted,
            "{operation} must report exactly the handles the publishes were answered with"
        );
    }
}

/// The handle stands for ONE publish, and the caller's `ClientToken` is what says which:
/// the retry of a publish is answered with the handle that publish was given and records no
/// second result, while a publish of the same content under another token is another result
/// with another handle.
#[tokio::test]
async fn the_handle_a_publish_is_answered_with_is_repeated_only_for_its_retry() {
    let router = emulator();

    // The rows differ along what the repeated publish carries, which decides nothing: what
    // decides is whether the token is the one the first publish used.
    for (index, (case, row)) in publishes().into_iter().enumerate() {
        let token = format!("retry-token-{index}");
        let first = publish(&router, &row.request, &token).await;

        let retried = publish(&router, &row.request, &token).await;
        assert_eq!(
            retried, first,
            "case {case}: the retry of a publish is answered with the handle that publish was \
             given, got {retried:?} where the publish was given {first:?}"
        );

        let again = publish(&router, &row.request, &format!("{token}-other")).await;
        assert_ne!(
            again, first,
            "case {case}: a publish under another token is another result, so it is given a \
             handle of its own, got {again:?} twice"
        );
        assert!(
            inside_the_members_constraints(&again),
            "case {case}: the second handle is inside what ResultId declares, got {again:?}"
        );

        // Two results were published under three calls, and each handle addresses its own.
        let listed_now = listed(&router, "ListDataQualityResultsV2").await;
        assert_eq!(
            listed_now
                .iter()
                .filter(|handle| *handle == &first || *handle == &again)
                .count(),
            2,
            "case {case}: the retry records nothing, so the namespace holds the two results the \
             two tokens published, got {listed_now:?}"
        );
    }
}

/// The handle is the key a result is held under and not a form that resolves anything: a value
/// of the same shape that no publish was answered with addresses no result, on the read that
/// models a miss and on the batch alike.
#[tokio::test]
async fn a_handle_no_publish_was_answered_with_addresses_no_result() {
    let router = emulator();
    let (case, row) = publishes()
        .into_iter()
        .next()
        .expect("the table holds at least one publish");
    let handle = publish(&router, &row.request, "unminted-token").await;

    // The rows differ along HOW the value differs from the handle that was minted: its last
    // character, its first, and its characters reversed — each one a value the member admits
    // and the publish was not answered with.
    let last = handle.chars().next_back().unwrap_or('0');
    let rows: Vec<(&str, String)> = vec![
        (
            "the handle with its last character replaced",
            format!(
                "{}{}",
                &handle[..handle.len() - last.len_utf8()],
                if last == '0' { '1' } else { '0' }
            ),
        ),
        (
            "the handle with one character appended",
            format!("{handle}0"),
        ),
        (
            "the handle read backwards",
            handle.chars().rev().collect::<String>(),
        ),
    ];

    for (row_case, unminted) in &rows {
        assert_ne!(
            unminted, &handle,
            "case {case}/{row_case}: the row must name a value no publish was answered with"
        );
        let (status, body) = call(
            &router,
            "GetDataQualityResultV2",
            &json!({ "ResultId": unminted }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}/{row_case}: a handle nothing was answered with addresses no result, \
             got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}/{row_case}: expected EntityNotFoundException for {unminted:?}, got {}",
            error_code(&body)
        );
    }

    // The batch read reports such a value as a miss beside the result the minted handle
    // resolves, so the handle is what selects a result there too.
    let unminted = &rows[0].1;
    let batch = ok(
        &router,
        "BatchGetDataQualityResultV2",
        &json!({ "ResultIds": [handle.clone(), unminted.clone()] }),
    )
    .await;
    assert_eq!(
        batch["Results"]
            .as_array()
            .and_then(|results| results.first())
            .and_then(|result| result.get("ResultId"))
            .and_then(Value::as_str),
        Some(handle.as_str()),
        "case {case}: the batch resolves the handle the publish was answered with, got {batch}"
    );
    assert_eq!(
        string_list(&batch, "ResultsNotFound"),
        vec![unminted.clone()],
        "case {case}: the batch reports the value nothing was answered with as a miss, got \
         {batch}"
    );
}

/// How many publishes the draw is exercised over: enough that a handle computed from the
/// publish, or drawn from a source two calls in one instant can share, would collide, and
/// small enough to stay far inside what this account keeps.
const DRAWS: usize = 40;

/// The handle is DRAWN per publish: a run of publishes carrying the very same content, each
/// under its own token, is answered with that many distinct handles, every one of them inside
/// the member's constraints and every one addressing its own result.
#[tokio::test]
async fn one_content_published_many_times_is_answered_with_many_distinct_handles() {
    let case = "the same content published under a token of its own, many times over";
    let router = emulator();
    let request = json!({
        "Dimensions": { "cluster": "draw-cluster" },
        "EvaluationContext": "draw-ctx",
        "Score": 0.75,
        "RuleResults": [{ "Name": "Rule_1", "Result": "PASS" }],
    });

    let mut minted: BTreeSet<String> = BTreeSet::new();
    for draw in 0..DRAWS {
        let handle = publish(&router, &request, &format!("draw-token-{draw}")).await;
        assert!(
            inside_the_members_constraints(&handle),
            "case {case}: draw {draw} must be inside what ResultId declares, got {handle:?}"
        );
        assert!(
            minted.insert(handle.clone()),
            "case {case}: draw {draw} must be a handle of its own, got {handle:?} again"
        );
    }
    assert_eq!(
        minted.len(),
        DRAWS,
        "case {case}: {DRAWS} publishes are {DRAWS} results, so they carry {DRAWS} handles"
    );

    let reported: BTreeSet<String> = listed(&router, "ListDataQualityResultsV2")
        .await
        .into_iter()
        .collect();
    assert_eq!(
        reported, minted,
        "case {case}: every handle addresses its own result in the namespace"
    );
}
