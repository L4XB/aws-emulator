// SPDX-License-Identifier: CC0-1.0

//! The CLASS and the sentence a statement the engine refuses is reported in.
//!
//! THE RULE UNDER TEST: Athena answers a statement it will not run with a message whose first
//! token is the failure CLASS, and a client branches on that class rather than on the prose
//! after it. So a condition the engine under the service words in a diagnostic of its own, and
//! one a reading of Athena's own library refuses an argument for, are both reported in
//! Athena's class and Athena's sentence — and the `AthenaError` beside the reason carries that
//! class's own category and error type.
//!
//! Two conditions of that kind are driven here, each as a table whose rows differ along what
//! the rule generalises over:
//!
//! * a calendar FIELD of an ISO 8601 text outside the range that field has — the field, the
//!   value, which side of the range it falls on, and the length of the month the text states —
//!   which is an ARGUMENT the reading cannot take, told apart from a text that names no value
//!   of the type at all;
//! * a `LIKE … ESCAPE` whose escape is not one character — too many characters and none at all
//!   — beside the escapes that are.
//!
//! Nothing here waits on the wall clock: every statement is started before any of them is read
//! back, and each read polls for the terminal state the execution reaches.

use serde_json::json;
use service_com_amazonaws_athena_amazonathena::state::catalog_sql::{
    ERROR_CATEGORY_USER, ERROR_TYPE_FUNCTION_ARGUMENT,
};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, router, settled, start};

/// Where the statements below write their results.
const OUTPUT_LOCATION: &str = "s3://athena-results/engine-failure-class/";

/// Start `sql` and answer the `QueryExecutionId` it minted.
async fn submit(router: &MultiServiceRouter, sql: &str) -> String {
    start(
        router,
        &json!({
            "QueryString": sql,
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await
}

/// The one value the statement `sql` answered, read back through `GetQueryResults`.
async fn one_value(router: &MultiServiceRouter, case: &str, id: &str) -> Option<String> {
    let (status, body) = call(
        router,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueryResults must answer 200, got {status} with {body:?}"
    );
    body["ResultSet"]["Rows"]
        .as_array()
        .and_then(|rows| rows.get(1))
        .and_then(|row| row["Data"].as_array()?.first().cloned())
        .and_then(|datum| datum["VarCharValue"].as_str().map(str::to_string))
}

/// RULE: an ISO 8601 text whose calendar field is outside the range that field has is refused
/// as an ARGUMENT the reading cannot take, naming the text as it reads, the offending field and
/// that field's range — while a text that names no value of the type at all keeps the
/// invalid-literal class, and a text whose every field is in range is answered.
#[tokio::test]
async fn a_calendar_field_outside_its_range_is_refused_as_a_function_argument() {
    let router = router();

    // (case, the statement, the reason it must carry — `None` for one that must succeed, with
    // the value it answers checked below)
    let cases: Vec<(&str, String, Option<String>)> = vec![
        (
            "a month past the end of the year",
            "SELECT from_iso8601_date('2026-13-08') AS d".to_string(),
            Some(
                "INVALID_FUNCTION_ARGUMENT: Cannot parse \"2026-13-08\": Value 13 for \
                 monthOfYear must be in the range [1,12]"
                    .to_string(),
            ),
        ),
        (
            "a month below the start of the year",
            "SELECT from_iso8601_date('2026-00-08') AS d".to_string(),
            Some(
                "INVALID_FUNCTION_ARGUMENT: Cannot parse \"2026-00-08\": Value 0 for \
                 monthOfYear must be in the range [1,12]"
                    .to_string(),
            ),
        ),
        (
            "a day past the longest month",
            "SELECT from_iso8601_date('2026-01-32') AS d".to_string(),
            Some(
                "INVALID_FUNCTION_ARGUMENT: Cannot parse \"2026-01-32\": Value 32 for \
                 dayOfMonth must be in the range [1,31]"
                    .to_string(),
            ),
        ),
        (
            // The day's range is the length of the month the text states, so a short month
            // states a shorter range than the longest one does.
            "a day past the end of a short month",
            "SELECT from_iso8601_date('2026-02-30') AS d".to_string(),
            Some(
                "INVALID_FUNCTION_ARGUMENT: Cannot parse \"2026-02-30\": Value 30 for \
                 dayOfMonth must be in the range [1,28]"
                    .to_string(),
            ),
        ),
        (
            "the same day in a leap year, whose February is one day longer",
            "SELECT from_iso8601_date('2024-02-30') AS d".to_string(),
            Some(
                "INVALID_FUNCTION_ARGUMENT: Cannot parse \"2024-02-30\": Value 30 for \
                 dayOfMonth must be in the range [1,29]"
                    .to_string(),
            ),
        ),
        (
            "an hour past the end of the day",
            "SELECT from_iso8601_timestamp('2026-03-05T24:00:00') AS t".to_string(),
            Some(
                "INVALID_FUNCTION_ARGUMENT: Cannot parse \"2026-03-05T24:00:00\": Value 24 \
                 for hourOfDay must be in the range [0,23]"
                    .to_string(),
            ),
        ),
        (
            "a minute past the end of the hour",
            "SELECT from_iso8601_timestamp('2026-03-05T10:60:00') AS t".to_string(),
            Some(
                "INVALID_FUNCTION_ARGUMENT: Cannot parse \"2026-03-05T10:60:00\": Value 60 \
                 for minuteOfHour must be in the range [0,59]"
                    .to_string(),
            ),
        ),
        (
            "a second past the end of the minute",
            "SELECT from_iso8601_timestamp('2026-03-05T10:00:61') AS t".to_string(),
            Some(
                "INVALID_FUNCTION_ARGUMENT: Cannot parse \"2026-03-05T10:00:61\": Value 61 \
                 for secondOfMinute must be in the range [0,59]"
                    .to_string(),
            ),
        ),
        (
            // A text of no such form at all is a different mistake, and keeps the class of a
            // text that names no value of the type.
            "a text that is no date at all",
            "SELECT from_iso8601_date('yesterday') AS d".to_string(),
            Some("INVALID_LITERAL: 'yesterday' is not a valid date literal".to_string()),
        ),
        (
            "a day every field of which is in range",
            "SELECT from_iso8601_date('2026-02-28') AS d".to_string(),
            None,
        ),
        (
            "an instant every field of which is in range",
            "SELECT from_iso8601_timestamp('2024-02-29T23:59:59') AS t".to_string(),
            None,
        ),
    ];

    // Started first, all of them, so the span a completion is owed after the submit is waited
    // out once rather than once per row.
    let mut started: Vec<(usize, String)> = Vec::new();
    for (index, (_, sql, _)) in cases.iter().enumerate() {
        started.push((index, submit(&router, sql).await));
    }

    for (index, id) in &started {
        let (case, sql, expected) = &cases[*index];
        let found = settled(&router, id).await;
        let status = found["Status"].clone();
        let Some(expected) = expected else {
            assert_eq!(
                status["State"].as_str(),
                Some(QUERY_STATE_SUCCEEDED),
                "case {case:?}: {sql} must succeed, got {found:?}"
            );
            assert!(
                one_value(&router, case, id).await.is_some(),
                "case {case:?}: {sql} must answer the value it names"
            );
            continue;
        };
        assert_eq!(
            status["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {case:?}: {sql} must fail, got {found:?}"
        );
        assert_eq!(
            status["StateChangeReason"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the reason {expected:?}, got {found:?}"
        );
        // The class in front of the sentence decides the category and the type beside it: a
        // refusal of an ARGUMENT carries the published type for that class.
        if expected.starts_with("INVALID_FUNCTION_ARGUMENT") {
            assert_eq!(
                (
                    status["AthenaError"]["ErrorCategory"].as_i64(),
                    status["AthenaError"]["ErrorType"].as_i64(),
                ),
                (
                    Some(i64::from(ERROR_CATEGORY_USER)),
                    Some(i64::from(ERROR_TYPE_FUNCTION_ARGUMENT)),
                ),
                "case {case:?}: expected the argument classification, got {found:?}"
            );
        }
    }
}

/// RULE: a `LIKE … ESCAPE` whose escape is not a single character is refused as an ARGUMENT the
/// pattern match cannot take, in Athena's own wholly fixed sentence for it — while an escape
/// that IS one character is applied.
#[tokio::test]
async fn a_multi_character_escape_is_refused_as_a_function_argument() {
    let router = router();

    /// The one sentence Athena states for an escape that is not a single character: fixed
    /// text, interpolating nothing from the statement.
    const NOT_ONE_CHARACTER: &str =
        "INVALID_FUNCTION_ARGUMENT: Escape string must be a single character";

    // (case, the statement, the reason it must carry — `None` for one that must succeed, with
    // the value it answers beside it)
    let cases: Vec<(&str, &str, Option<&str>, Option<&str>)> = vec![
        (
            "an escape of two characters",
            "SELECT 'a' LIKE 'a' ESCAPE '..' AS matched",
            Some(NOT_ONE_CHARACTER),
            None,
        ),
        (
            "an escape of several characters",
            "SELECT 'a%' LIKE 'a\\%' ESCAPE '\\\\\\\\' AS matched",
            Some(NOT_ONE_CHARACTER),
            None,
        ),
        (
            "an escape of no characters at all",
            "SELECT 'a' LIKE 'a' ESCAPE '' AS matched",
            Some(NOT_ONE_CHARACTER),
            None,
        ),
        (
            "an escape of one character, which escapes the wildcard after it",
            "SELECT 'a%' LIKE 'a!%' ESCAPE '!' AS matched",
            None,
            Some("true"),
        ),
        (
            "the same escape where the pattern does not match",
            "SELECT 'ab' LIKE 'a!%' ESCAPE '!' AS matched",
            None,
            Some("false"),
        ),
    ];

    let mut started: Vec<(usize, String)> = Vec::new();
    for (index, (_, sql, _, _)) in cases.iter().enumerate() {
        started.push((index, submit(&router, sql).await));
    }

    for (index, id) in &started {
        let (case, sql, expected, answered) = &cases[*index];
        let found = settled(&router, id).await;
        let status = found["Status"].clone();
        let Some(expected) = expected else {
            assert_eq!(
                status["State"].as_str(),
                Some(QUERY_STATE_SUCCEEDED),
                "case {case:?}: {sql} must succeed, got {found:?}"
            );
            let value = one_value(&router, case, id).await;
            assert_eq!(
                value.as_deref(),
                *answered,
                "case {case:?}: {sql} must answer {answered:?}, got {value:?}"
            );
            continue;
        };
        assert_eq!(
            status["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {case:?}: {sql} must fail, got {found:?}"
        );
        assert_eq!(
            status["StateChangeReason"].as_str(),
            Some(*expected),
            "case {case:?}: expected the reason {expected:?}, got {found:?}"
        );
        assert_eq!(
            (
                status["AthenaError"]["ErrorCategory"].as_i64(),
                status["AthenaError"]["ErrorType"].as_i64(),
            ),
            (
                Some(i64::from(ERROR_CATEGORY_USER)),
                Some(i64::from(ERROR_TYPE_FUNCTION_ARGUMENT)),
            ),
            "case {case:?}: expected the argument classification, got {found:?}"
        );
    }
}
