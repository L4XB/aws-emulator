// SPDX-License-Identifier: CC0-1.0

//! WHAT an evaluated alarm's decision record reports, through every reader that serves it, end to
//! end over the wire.
//!
//! ONE rule, asserted over a table: **a decision record ("An explanation for the alarm state, in
//! JSON format.", `MetricAlarm$StateReasonData`) reports what the evaluation really GRADED — the
//! per-period values it had under `recentDatapoints`, and one `evaluatedDatapoints` entry per
//! period the verdict rests on, each entry naming that period's instant and carrying, for a period
//! a datapoint was measured over, the sample count and the value measured over it; a period the
//! series held nothing over is named by its instant alone, because nothing was measured over it to
//! report.** The record is the same document wherever it is served: `DescribeAlarms` and
//! `DescribeAlarmsForMetric` report the member of the alarm they read
//! (`DescribeAlarmsForMetricOutput$MetricAlarms` is the same `MetricAlarm` shape,
//! `smithy_query(query="operation",operation="DescribeAlarmsForMetric")`), and the
//! `StateUpdate` item of `DescribeAlarmHistory` embeds the state the transition moved the alarm to,
//! that state's own record included ("Data about the alarm, in JSON format.",
//! `AlarmHistoryItem$HistoryData`).
//!
//! The rows differ along what the rule generalises over: how many of the alarm's evaluation periods
//! held a datapoint at all — every one of them, one of them, none of them — which is what decides
//! how many entries carry a measurement and how many name their period alone. Every row reaches
//! the same state, so what tells the rows apart is the record rather than the verdict.
//!
//! What this adds to the suites that already read a record: those pin the member NAMES and the
//! order they are written in (`crate::alarm_document_member_naming`) and the watermark the query
//! instant is (`crate::alarm_closed_period_grading`); this one pins what the entries CARRY, over
//! the three readers that serve the record.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    alarm_history_items, build_router, graded_window_stamp, ok, wait_for_evaluation,
    wait_for_period_room, AlarmKind,
};

/// The namespace every row watches.
const NAMESPACE: &str = "Custom/DecisionRecords";

/// The metric every row watches inside it; each row has its own dimension value, so one row's
/// series is no other's.
const METRIC: &str = "Latency";

/// The dimension that gives each row its own series.
const DIMENSION: &str = "Case";

/// The period every row is evaluated on, in seconds: the regular cadence.
const PERIOD: f64 = 60.0;

/// How many periods every row evaluates, and how many of them must breach for `ALARM`.
const EVALUATION_PERIODS: i64 = 3;

/// The threshold every row is compared against, and the value its datapoints carry: one breach
/// each, so every row reaches the same state and only the record tells them apart.
const THRESHOLD: f64 = 10.0;
const BREACHING: f64 = 40.0;

/// How much of the current window a row needs left to it: enough for the publish and the alarm
/// write to land in the window the row placed its newest datapoint in.
const WINDOW_ROOM_SECS: f64 = 15.0;

/// One row: how many of the evaluated periods its series holds a datapoint for.
struct Row {
    /// What this row varies, named by every assertion it makes.
    case: &'static str,
    /// How many of the alarm's evaluation periods carry a datapoint, counting back from the
    /// newest period an evaluation grades.
    measured_periods: usize,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "every evaluated period measured",
        measured_periods: 3,
    },
    Row {
        case: "one period measured and the rest stood in for",
        measured_periods: 1,
    },
    Row {
        case: "no period measured at all",
        measured_periods: 0,
    },
];

/// The dimension set the row at `index` publishes and watches.
fn dimensions(index: usize) -> Value {
    json!([{"Name": DIMENSION, "Value": format!("row-{index}")}])
}

/// Publish the row's datapoints, one per measured period, into the periods an evaluation grades:
/// the newest closed window and the windows before it.
async fn publish(router: &MultiServiceRouter, row: &Row, index: usize) {
    if row.measured_periods == 0 {
        return;
    }
    let base = graded_window_stamp(PERIOD);
    #[allow(clippy::cast_precision_loss)]
    let data: Vec<Value> = (0..row.measured_periods)
        .map(|back| {
            json!({
                "MetricName": METRIC,
                "Dimensions": dimensions(index),
                "Value": BREACHING,
                "Timestamp": base - back as f64 * PERIOD,
            })
        })
        .collect();
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": data}),
    )
    .await;
}

/// Configure the row's alarm over its own series: every evaluated period must breach, and a period
/// the series holds nothing over counts as a breach ("breaching — missing data points are treated
/// as breaching the threshold",
/// `smithy_query(query="doc",shape="PutMetricAlarmInput",member="TreatMissingData")`), so every row
/// reaches `ALARM` however many of its periods were measured.
async fn given_alarm(router: &MultiServiceRouter, index: usize, name: &str) {
    ok(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": dimensions(index),
            "Statistic": "Average",
            "Period": PERIOD,
            "EvaluationPeriods": EVALUATION_PERIODS,
            "DatapointsToAlarm": EVALUATION_PERIODS,
            "Threshold": THRESHOLD,
            "ComparisonOperator": "GreaterThanThreshold",
            "TreatMissingData": "breaching",
            "ActionsEnabled": false,
        }),
    )
    .await;
}

/// RULE: every reader of the record reports what the evaluation graded.
#[tokio::test]
async fn a_decision_record_reports_the_measurements_the_verdict_rests_on() {
    let router = build_router();
    let mut names: Vec<String> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("decision-record-{index}");
        wait_for_period_room(PERIOD, WINDOW_ROOM_SECS).await;
        publish(&router, row, index).await;
        given_alarm(&router, index, &name).await;
        names.push(name);
    }
    wait_for_evaluation();

    for (index, (row, name)) in ROWS.iter().zip(&names).enumerate() {
        let case = row.case;
        // The three readers of the one record: the alarm read by name, the alarm read by the
        // metric it watches, and the transition the alarm's history recorded.
        let by_name = described(&router, case, name).await;
        assert_eq!(
            by_name.get("StateValue").and_then(Value::as_str),
            Some("ALARM"),
            "case {case:?}: expected every row to reach ALARM, got {by_name}"
        );
        let by_metric = for_metric(&router, case, index).await;
        let records = vec![
            ("DescribeAlarms", record_of(case, &by_name)),
            ("DescribeAlarmsForMetric", record_of(case, &by_metric)),
            (
                "DescribeAlarmHistory",
                recorded_transition(&router, case, name).await,
            ),
        ];
        for (reader, record) in records {
            assert_record(case, reader, row, &record);
        }
    }
}

/// Assert the record `document` reports what an evaluation of `row` graded.
fn assert_record(case: &str, reader: &str, row: &Row, document: &Value) {
    // The values the evaluation really had: one per period the series holds a datapoint for, and
    // none at all for a row whose periods held nothing.
    let recent: Vec<f64> = document
        .get("recentDatapoints")
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    assert_eq!(
        recent,
        vec![BREACHING; row.measured_periods],
        "case {case:?} through {reader}: expected the values the evaluation had, got {document}"
    );

    // One entry per period the verdict rests on, each naming its own period; the measured ones
    // carry what was measured over that period, and the periods the treatment stood in for carry
    // nothing besides their instant.
    let entries = document
        .get("evaluatedDatapoints")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        EVALUATION_PERIODS as usize,
        "case {case:?} through {reader}: the verdict rests on every evaluated period, got \
         {document}"
    );
    let mut measured = 0_usize;
    for entry in &entries {
        assert!(
            entry
                .get("timestamp")
                .and_then(Value::as_str)
                .is_some_and(|instant| !instant.is_empty()),
            "case {case:?} through {reader}: every entry names its period, got {entry}"
        );
        let value = entry.get("value").and_then(Value::as_f64);
        let samples = entry.get("sampleCount").and_then(Value::as_f64);
        match (value, samples) {
            (Some(value), Some(samples)) => {
                assert!(
                    (value - BREACHING).abs() < f64::EPSILON && samples > 0.0,
                    "case {case:?} through {reader}: a measured period reports what was measured \
                     over it, got {entry}"
                );
                measured += 1;
            }
            (None, None) => {}
            _ => panic!(
                "case {case:?} through {reader}: a period reports a measurement by halves, got \
                 {entry}"
            ),
        }
    }
    assert_eq!(
        measured, row.measured_periods,
        "case {case:?} through {reader}: expected {} of the entries to carry a measurement, got \
         {document}",
        row.measured_periods
    );
}

/// The record an alarm reports, parsed.
fn record_of(case: &str, alarm: &Value) -> Value {
    let raw = alarm
        .get("StateReasonData")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a decision record, got {alarm}"));
    serde_json::from_str(raw)
        .unwrap_or_else(|_| panic!("case {case:?}: expected the record to be JSON, got {raw}"))
}

/// The alarm `name` as `DescribeAlarms` reports it.
async fn described(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let body = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
    body.pointer("/MetricAlarms/0")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected {name} to be reported, got {body}"))
}

/// The alarm on the row's series as `DescribeAlarmsForMetric` reports it: the same alarm, read by
/// the metric it watches rather than by its name.
async fn for_metric(router: &MultiServiceRouter, case: &str, index: usize) -> Value {
    let body = ok(
        router,
        "DescribeAlarmsForMetric",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": dimensions(index),
        }),
    )
    .await;
    body.pointer("/MetricAlarms/0")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the metric's alarm, got {body}"))
}

/// The record the alarm's own history recorded for the transition: the state the alarm moved TO,
/// as the `StateUpdate` item embeds it.
async fn recorded_transition(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let items = alarm_history_items(router, AlarmKind::Metric, name, "StateUpdate").await;
        if let Some(item) = items.first() {
            let raw = item
                .get("HistoryData")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected HistoryData, got {item}"));
            let document: Value = serde_json::from_str(raw).unwrap_or_else(|_| {
                panic!("case {case:?}: expected the history record to be JSON, got {raw}")
            });
            return document
                .pointer("/newState/stateReasonData")
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the new state's own record, got {raw}")
                });
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the transition to be recorded"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
