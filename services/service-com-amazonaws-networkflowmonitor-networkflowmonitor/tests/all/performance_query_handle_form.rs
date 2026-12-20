// SPDX-License-Identifier: CC0-1.0

//! What KIND of value each query plane of this service hands a caller back as its
//! `queryId`, driven end to end.
//!
//! THE RULE asserted here: a query plane answers a start with a handle of the form
//! that plane's own operations address a query by — the three top-contributors
//! planes with an internally-generated IDENTIFIER, the UUID shape their own stops
//! refuse anything else as (`state::query_id`, `state::is_query_id`), and the
//! performance-monitor plane, whose operations examine nothing about the value's
//! form, with an opaque encoded HANDLE: the started query's own state, written in
//! the unpadded URL-safe base64 alphabet and several hundred characters long
//! (`state::performance_query_handle`) — and whichever it minted is the only value
//! that resolves the query it started, on every read of that plane.
//!
//! `queryId` is a plain `String` in the model with no length and no pattern
//! (`smithy_query(query="operation",operation="StartQueryPerformanceMonitor")`), so
//! the form is this plane's rather than the model's: the handle AWS issues for a
//! performance-monitor query is a server-side encoded handle, not a bare key into
//! server state, and a client that round-trips the value — in a path label, in a
//! store of handles, through a check that it is URL-safe base64 — carries whatever
//! form the start minted.
//!
//! The rows span what the rule generalizes over: the plane (all four), the `limit`
//! the start carried (absent, and each `QueryLimit` `@range` bound), the filters it
//! carried (none, one, and the ten `FilterParameters` allows at most), and the
//! length of the monitor the query hangs off (a short name and the longest
//! `ResourceName` the model admits) — the monitor name being part of the state a
//! handle encodes. Two complements keep the rows about the form: every minted handle
//! resolves on all three reads of its plane, and a value of the OTHER plane's form
//! resolves nothing under the same monitor.

use serde_json::{json, Value};

use crate::harness::{
    await_condition, is_query_handle, is_uuid_shaped, recent_window, targets, Answer, Emulator,
    REGION,
};

/// The one value `PerformanceMonitorQueryType` declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorQueryType")`).
const QUERY_TYPE: &str = "TOP_PATHS";

/// The one value `PerformanceMonitorTargetType` declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorTarget")`).
const TARGET_TYPE: &str = "AWS::EC2::VPC";

/// The longest `monitorName` a performance monitor can carry: `ResourceName` is
/// `@length(1..255)` with pattern `^[a-zA-Z0-9_.-]+$`
/// (`smithy_query(query="shape",shape="ResourceName")`).
const LONGEST_NAME_LENGTH: usize = 255;

/// A `queryId` of the TOP-CONTRIBUTORS planes' form, which no start of the
/// performance-monitor plane mints: the row that shows the handle is the only value
/// that resolves a performance-monitor query.
const IDENTIFIER_SHAPED_ID: &str = "00000000-0000-4000-9000-ffffffffffff";

/// A `PerformanceMonitorTarget` for the `index`-th VPC: `identifier` is an ARN of
/// 20..128 characters, as the member's own `@length` asks.
fn target(index: usize) -> Value {
    json!({
        "type": TARGET_TYPE,
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
    })
}

/// A performance monitor named `name`, created and asserted.
async fn performance_monitor(emulator: &Emulator, name: &str, index: usize) {
    let created = emulator
        .create_performance_monitor(json!({
            "monitorName": name,
            "targets": [target(index)],
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "case {name:?}: the performance monitor must be created, got {} with body {}",
        created.status, created.body
    );
}

/// A `filterParameters` entry on a field the operation's own documentation names for
/// a `TOP_PATHS` query
/// (`smithy_query(query="doc",shape="StartQueryPerformanceMonitorInput",member="filterParameters")`:
/// `local_az_id`, `remote_az_id`, `impact_level`), with `values` of `count` entries.
fn filter(field: &str, count: usize) -> Value {
    json!({
        "field": field,
        "operator": "IN",
        "values": (0..count).map(|index| format!("usw2-az{index}")).collect::<Vec<_>>(),
    })
}

/// One row's `StartQueryPerformanceMonitor` body: the window plus whichever of
/// `limit` and `filterParameters` the row carries.
fn start_body(limit: Option<i32>, filters: Vec<Value>) -> Value {
    let (start, end) = recent_window();
    let mut body = json!({
        "startTime": start,
        "endTime": end,
        "queryType": QUERY_TYPE,
    });
    if let Some(limit) = limit {
        body["limit"] = json!(limit);
    }
    if !filters.is_empty() {
        body["filterParameters"] = Value::Array(filters);
    }
    body
}

/// THE RULE on the performance-monitor plane: whatever a start carried, the
/// `queryId` it answers with is an opaque encoded handle — URL-safe base64,
/// unpadded, of AWS's length class — and never a bare 36-character identifier.
#[tokio::test]
async fn every_performance_monitor_start_answers_with_an_opaque_encoded_handle() {
    let emulator = Emulator::new();
    let short_name = "handle-form-monitor".to_string();
    let longest_name = "h".repeat(LONGEST_NAME_LENGTH);
    performance_monitor(&emulator, &short_name, 1).await;
    performance_monitor(&emulator, &longest_name, 2).await;

    let rows: Vec<(&str, &String, Value)> = vec![
        (
            "no limit and no filters",
            &short_name,
            start_body(None, Vec::new()),
        ),
        (
            "the smallest limit QueryLimit admits",
            &short_name,
            start_body(Some(1), Vec::new()),
        ),
        (
            "the limit the recorded call carried",
            &short_name,
            start_body(Some(10), Vec::new()),
        ),
        (
            "the largest limit QueryLimit admits",
            &short_name,
            start_body(Some(500), Vec::new()),
        ),
        (
            "one filter",
            &short_name,
            start_body(Some(10), vec![filter("local_az_id", 1)]),
        ),
        (
            "the ten filters FilterParameters allows at most, one with ten values",
            &short_name,
            start_body(
                Some(500),
                (0..10)
                    .map(|index| {
                        filter(
                            ["local_az_id", "remote_az_id", "impact_level"][index % 3],
                            if index == 0 { 10 } else { 1 },
                        )
                    })
                    .collect(),
            ),
        ),
        (
            "the longest monitor name the model admits",
            &longest_name,
            start_body(Some(10), Vec::new()),
        ),
    ];

    let mut minted: Vec<(String, String)> = Vec::new();
    for (case, name, body) in rows {
        let started = emulator.start_performance_query(name, body).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            started.status, started.body
        );
        let handle = started.text("queryId");
        assert!(
            is_query_handle(&handle),
            "case {case:?}: expected an opaque URL-safe base64 handle of 200..=2048 \
             characters, got {} characters in {handle:?}",
            handle.len()
        );
        assert!(
            !is_uuid_shaped(&handle),
            "case {case:?}: a performance-monitor handle is no bare identifier, got \
             {handle:?}"
        );
        assert!(
            minted.iter().all(|(_, other)| *other != handle),
            "case {case:?}: every start mints its own handle, got {handle:?} twice"
        );
        minted.push((name.clone(), handle));
    }

    // COMPLEMENT 1: the minted handle is what addresses the query it started — the
    // status, the results and the stop of that plane all resolve it.
    for (name, handle) in &minted {
        let polled = emulator.performance_query_status(name, handle).await;
        assert_eq!(
            polled.status, 200,
            "case {handle:?}: the minted handle must resolve on the status read, got {} \
             with body {}",
            polled.status, polled.body
        );
        await_condition(
            || emulator.performance_query_status(name, handle),
            |read| read.text("status") == "SUCCEEDED",
            "a started query reaching SUCCEEDED",
        )
        .await;
        let results = emulator.performance_query_results(name, handle, "").await;
        assert_eq!(
            results.status, 200,
            "case {handle:?}: the minted handle must resolve on the results read, got {} \
             with body {}",
            results.status, results.body
        );
        assert!(
            results.member("data").is_array(),
            "case {handle:?}: expected a page of data, got body {}",
            results.body
        );
        let stopped = emulator.stop_performance_query(name, handle).await;
        assert_eq!(
            stopped.status, 200,
            "case {handle:?}: the minted handle must resolve on the stop, got {} with \
             body {}",
            stopped.status, stopped.body
        );
    }

    // COMPLEMENT 2: a value of the other plane's form names no query here, so the
    // handle is the only handle and nothing of the old form still resolves.
    let (name, _) = &minted[0];
    let unminted = emulator
        .performance_query_status(name, IDENTIFIER_SHAPED_ID)
        .await;
    assert_eq!(
        unminted.status, 404,
        "an identifier-shaped value resolves no performance-monitor query, got {} with \
         body {}",
        unminted.status, unminted.body
    );
    assert_eq!(
        unminted.sentence(),
        format!("There's no query with id {{{IDENTIFIER_SHAPED_ID}}}"),
        "expected the absence of the query to be worded for the value asked for, got {:?}",
        unminted.sentence()
    );
}

/// The same rule on the TOP-CONTRIBUTORS planes, from the same store: their starts
/// go on minting the internally-generated identifier their own operations address a
/// query by, so the rule is about which plane issued the value and not about this
/// service handing out one form everywhere.
#[tokio::test]
async fn every_top_contributors_start_answers_with_an_internally_generated_identifier() {
    let emulator = Emulator::new();
    let scope = emulator
        .create_scope(json!({ "targets": targets(&[("123456789012", REGION)]) }))
        .await;
    assert_eq!(
        scope.status, 200,
        "the parent scope must be created, got {} with body {}",
        scope.status, scope.body
    );
    let scope_id = scope.text("scopeId");
    let scope_arn = scope.text("scopeArn");

    let monitor_name = "handle-form-contributors";
    let monitor = emulator
        .create_monitor(json!({
            "monitorName": monitor_name,
            "scopeArn": scope_arn,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-0123456789abcdef0" }],
        }))
        .await;
    assert_eq!(
        monitor.status, 200,
        "the parent monitor must be created, got {} with body {}",
        monitor.status, monitor.body
    );

    // Each top-contributors plane's own collection, with a metric its own metric
    // enum declares (`MonitorMetric` for the monitor plane,
    // `WorkloadInsightsMetric` for the two scope-owned ones).
    let (start, end) = recent_window();
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "the monitor plane",
            format!("/monitors/{monitor_name}/topContributorsQueries"),
            "ROUND_TRIP_TIME",
        ),
        (
            "the workload-insights plane",
            format!("/workloadInsights/{scope_id}/topContributorsQueries"),
            "TIMEOUTS",
        ),
        (
            "the workload-insights data plane",
            format!("/workloadInsights/{scope_id}/topContributorsDataQueries"),
            "TIMEOUTS",
        ),
    ];

    for (case, collection, metric) in rows {
        let body = json!({
            "startTime": start,
            "endTime": end,
            "metricName": metric,
            "destinationCategory": "UNCLASSIFIED",
        });
        let started: Answer = emulator.call("POST", &collection, Some(body)).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            started.status, started.body
        );
        let query_id = started.text("queryId");
        assert!(
            is_uuid_shaped(&query_id),
            "case {case:?}: expected an internally-generated identifier, got {query_id:?}"
        );
        assert!(
            !is_query_handle(&query_id),
            "case {case:?}: a top-contributors id is no encoded handle, got {query_id:?}"
        );
    }
}

/// The complement of the rule at the start's own boundary: a `limit` past
/// `QueryLimit`'s `@range` maximum mints no handle at all, and is refused with the
/// modelled `ValidationException` (HTTP 400) naming the member and the bound.
///
/// The rows are each published bound and one past it, so the refusal is about the
/// range and not about the one value a caller sent.
#[tokio::test]
async fn a_limit_outside_the_modelled_range_mints_no_handle() {
    let emulator = Emulator::new();
    let name = "handle-form-limit";
    performance_monitor(&emulator, name, 3).await;

    let served: &[(&str, i32)] = &[("the range minimum", 1), ("the range maximum", 500)];
    for (case, limit) in served {
        let started = emulator
            .start_performance_query(name, start_body(Some(*limit), Vec::new()))
            .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            started.status, started.body
        );
        assert!(
            is_query_handle(&started.text("queryId")),
            "case {case:?}: expected an opaque encoded handle, got {:?}",
            started.text("queryId")
        );
    }

    let refused: &[(&str, i32, &str)] = &[
        (
            "one past the range maximum",
            501,
            "Member must have value less than or equal to 500",
        ),
        (
            "one below the range minimum",
            0,
            "Member must have value greater than or equal to 1",
        ),
    ];
    for (case, limit, clause) in refused {
        let answer = emulator
            .start_performance_query(name, start_body(Some(*limit), Vec::new()))
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with body {}",
            answer.status, answer.body
        );
        assert!(
            answer.is_error("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?} / body {}",
            answer.error_type,
            answer.body
        );
        let expected = format!(
            "1 validation error detected: Value '{limit}' at 'limit' failed to satisfy \
             constraint: {clause}"
        );
        assert_eq!(
            answer.sentence(),
            expected,
            "case {case:?}: expected the message {expected:?}, got {:?}",
            answer.sentence()
        );
        assert!(
            answer.text("queryId").is_empty(),
            "case {case:?}: a refused start mints nothing, got {:?}",
            answer.text("queryId")
        );
    }
}
