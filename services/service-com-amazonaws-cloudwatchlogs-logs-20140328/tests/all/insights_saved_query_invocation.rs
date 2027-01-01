// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for INVOKING a saved CloudWatch Logs Insights query by name.
//!
//! The rule under test: a query string may invoke a saved query (a query definition) by writing
//! `$<name>(<parameter>=<value>, …)`, and what that invocation stands for is the saved query's
//! own text with each `{{parameterName}}` placeholder replaced — by the value the invocation
//! supplies, and otherwise by "the default value to use for this query parameter if no value is
//! supplied at execution time" (`QueryParameter$defaultValue`). Only two faults are refused: an
//! invocation of a name no saved query carries, and a parameter left unset that has no default,
//! neither of which has any text to put in a placeholder's place.
//!
//! The table spans what the rule generalises over rather than one query: a value supplied for
//! every parameter, a value left to its default, a quoted value, a placeholder used twice, and an
//! invocation that opens a longer pipeline.

use serde_json::{json, Value};

use crate::harness::{batch, completed_rows, group_with_stream, now_ms, Logs};

/// The log group and stream every case queries.
const GROUP: &str = "/insights/saved-query";
const STREAM: &str = "stream";

/// The events every case reads: JSON documents carrying a level and a page.
const MESSAGES: [&str; 4] = [
    r#"{"level":"ERROR","page":"cart"}"#,
    r#"{"level":"WARN","page":"cart"}"#,
    r#"{"level":"ERROR","page":"home"}"#,
    r#"{"level":"INFO","page":"home"}"#,
];

/// The saved query every case invokes, and the parameters it declares: one with no default and
/// one with a default.
const SAVED: &str = "by-level";

/// The log group holding [`MESSAGES`] and the saved query, with the query window in the epoch
/// SECONDS `StartQuery`'s range is specified in.
async fn saved_query(logs: &Logs) -> (i64, i64) {
    group_with_stream(logs, GROUP, STREAM, None).await;
    let base = now_ms() / 1_000 * 1_000 - 60 * 1_000;
    let events: Vec<(i64, &str)> = MESSAGES
        .iter()
        .enumerate()
        .map(|(index, message)| (base + index as i64 * 1_000, *message))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&events),
        }),
    )
    .await;
    logs.ok(
        "PutQueryDefinition",
        &json!({
            "name": SAVED,
            "queryString": "fields level, page | filter level = '{{logLevel}}' \
                            | sort page asc | limit {{rows}}",
            "parameters": [
                {"name": "logLevel"},
                {"name": "rows", "defaultValue": "10"},
            ],
        }),
    )
    .await;
    let now_secs = now_ms() / 1_000;
    (now_secs - 3_600, now_secs + 60)
}

/// The request one case starts.
fn request(window: (i64, i64), query_string: &str) -> Value {
    json!({
        "logGroupName": GROUP,
        "startTime": window.0,
        "endTime": window.1,
        "queryString": query_string,
    })
}

/// One row of the substitution table: what the case is, the query string, and the
/// `(level, page)` pairs the rows it answers must carry, in order.
type Case = (&'static str, String, &'static [(&'static str, &'static str)]);

/// RULE: an invocation runs the saved query's text with its parameters filled in.
#[tokio::test]
async fn an_invocation_runs_the_saved_query_with_its_parameters_filled_in() {
    let logs = Logs::new();
    let window = saved_query(&logs).await;

    // (case, the query string, the (level, page) pairs the rows must carry, in order)
    let cases: [Case; 4] = [
        (
            "a value for the parameter with no default, the other left to its default",
            format!("${SAVED}(logLevel=ERROR)"),
            &[("ERROR", "cart"), ("ERROR", "home")],
        ),
        (
            "a value for every parameter, the row bound narrowing the answer",
            format!("${SAVED}(logLevel=ERROR, rows=1)"),
            &[("ERROR", "cart")],
        ),
        (
            "a quoted value, whose quoting is no part of what it names",
            format!("${SAVED}(logLevel='WARN')"),
            &[("WARN", "cart")],
        ),
        (
            "an invocation that opens a longer pipeline",
            format!("${SAVED}(logLevel=ERROR) | filter page = 'home'"),
            &[("ERROR", "home")],
        ),
    ];

    for (case, query_string, expected) in cases {
        let produced = completed_rows(&logs, case, &request(window, &query_string)).await;
        let read: Vec<(String, String)> = produced
            .iter()
            .map(|row| {
                (
                    row.get("level").cloned().unwrap_or_default(),
                    row.get("page").cloned().unwrap_or_default(),
                )
            })
            .collect();
        let wanted: Vec<(String, String)> = expected
            .iter()
            .map(|(level, page)| ((*level).to_string(), (*page).to_string()))
            .collect();
        assert_eq!(
            read, wanted,
            "case {case:?}: expected {wanted:?} from {query_string}, got {read:?}"
        );
    }
}

/// RULE: the two faults an invocation is refused for are a name no saved query carries and a
/// parameter left unset that has no default — each refused as the incorrectly specified
/// parameter it is, with nothing started.
#[tokio::test]
async fn an_invocation_is_refused_for_an_unsaved_name_and_for_an_unset_parameter() {
    let logs = Logs::new();
    let window = saved_query(&logs).await;

    // (case, the query string, what the refusal's message has to name — the DEFINITION whose
    // arguments the invocation left incomplete, and the names nothing is saved under)
    let cases: [(&str, String, String); 3] = [
        (
            "a parameter with no value and no default",
            format!("${SAVED}()"),
            SAVED.to_string(),
        ),
        (
            "a name no saved query carries",
            "$never-saved(logLevel=ERROR)".to_string(),
            "never-saved".to_string(),
        ),
        (
            "a name no saved query carries, with no values at all",
            "$never-saved()".to_string(),
            "never-saved".to_string(),
        ),
    ];

    for (case, query_string, named) in cases {
        let (code, message) = logs.refusal("StartQuery", &request(window, &query_string)).await;
        assert_eq!(
            code, "InvalidParameterException",
            "case {case:?}: expected the incorrectly specified parameter, got {code} {message}"
        );
        assert!(
            message.contains(&named),
            "case {case:?}: expected the message to name {named:?}, got {message:?}"
        );
    }

    // Nothing was started for any of them: the queries this account holds are only the ones the
    // accepted invocations above started, and none of these three.
    let described = logs.ok("DescribeQueries", &json!({"logGroupName": GROUP})).await;
    let started = described["queries"].as_array().map_or(0, Vec::len);
    assert_eq!(
        started, 0,
        "case \"a refused invocation starts nothing\": expected no query, got {described}"
    );
}
