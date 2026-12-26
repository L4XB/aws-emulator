// SPDX-License-Identifier: CC0-1.0

//! A metric alarm that declares NO action at all, over the metric a CloudWatch Logs metric filter
//! publishes: the two services that own the chain, mounted on the one engine the router assembles
//! them on.
//!
//! The RULE under test: **a metric alarm is evaluated against the series its `Namespace`,
//! `MetricName` and `Dimensions` name, whatever ingest path wrote the datapoints of that series —
//! a Logs metric filter's extraction as much as a client's own `PutMetricData` — so once the
//! datapoints the evaluation grades breach the alarm's `Threshold` in the direction its
//! `ComparisonOperator` names it leaves the `INSUFFICIENT_DATA` a create sets for `ALARM`, once
//! they do not it leaves it for `OK`, and either transition is recorded as a `StateUpdate` history
//! item whose `HistoryData` names the state before and the state after. The alarm's action switch
//! governs only the EXECUTION of actions ("Indicates whether actions should be executed during any
//! changes to the alarm state", `MetricAlarm$ActionsEnabled`), so an alarm with `ActionsEnabled`
//! off and no action list at all is evaluated and transitions exactly the same way — a client that
//! only READS such an alarm is the one this suite stands in for. An alarm whose series holds no
//! datapoint at all is decided by its `TreatMissingData` instead ("missing | ignore | breaching |
//! notBreaching"): `notBreaching` substitutes a datapoint for the empty window and `missing` leaves
//! the alarm with nothing to grade, which is the one case `INSUFFICIENT_DATA` survives.**
//!
//! Two services have to agree for that to hold — CloudWatch Logs ingests the lines and extracts the
//! metric data, CloudWatch holds the series and evaluates the alarm — and the extraction is an
//! in-process write into the other service's own store, so only a mounted pair can show it. The
//! suites this one divides the rule with, so the overlap stays visible:
//! `core/router/tests/all/logs_metric_filter_periods_drive_an_m_of_n_alarm.rs` pins WHICH periods an
//! ingestion fills and the m-of-n predicate decided over them, with the notification that follows,
//! and `core/router/tests/all/cfn_declared_log_alarm_evaluates_on_ingested_lines.rs` pins the same
//! estate as a stack DECLARES it. What only this suite reaches is the alarm a client reads and
//! nothing else: no action to deliver, no topic to observe, the transition and its history item the
//! only evidence the evaluation ran — the shape of every deployment gate, runbook and test that
//! waits on `DescribeAlarms` alone.
//!
//! The rows differ along what the rule generalises over: the form of the `filterPattern` (a JSON
//! pattern over a member, a JSON pattern with a numeric comparison, a space-delimited field list),
//! the form of the `metricValue` (a literal count, a JSON selector, a space-delimited field),
//! whether the transformation declares a `defaultValue`, the `Statistic` the window is aggregated
//! with, the direction of the `ComparisonOperator` and whether the aggregate crosses the threshold,
//! and the `TreatMissingData` an empty series is decided by. Every aggregate a row expects is
//! computed from the row's own messages, never from a recording.
//!
//! Nothing is waited out: the lines are stamped into a period window that has already CLOSED, so the
//! datapoint is one the next evaluation grades, and every state is polled until the evaluation the
//! alarm's own clock owes has been materialised. No assertion is made about how long that took.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::logs_and_cloudwatch_wire::{build_router, cloudwatch, logs};

/// How wide one period window is, in seconds: the granularity the series below is read at and the
/// `Period` every alarm here grades with.
const PERIOD_SECS: i64 = 60;

/// The three values of `StateValue` (`smithy_query(query="shape",shape="StateValue")`): the state a
/// breaching evaluation puts an alarm in, the state a non-breaching one does, and the state a create
/// sets and an evaluation with nothing to grade leaves.
const STATE_ALARM: &str = "ALARM";
const STATE_OK: &str = "OK";
const STATE_INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// The two `HistoryItemType` values this suite reads
/// (`smithy_query(query="shape",shape="HistoryItemType")`): the item a transition writes, and the
/// item an executed action writes — which an alarm that fires nothing never has.
const STATE_UPDATE: &str = "StateUpdate";
const ACTION: &str = "Action";

/// How long a row keeps looking for a state the alarm's own clock owes before calling it unreached.
///
/// Generous on purpose, and never measured: what a row asserts is WHICH state the evaluation
/// computed, never how long it took to materialise. The deadline only decides when a state that is
/// not coming is a failure rather than a hang.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll round pauses before looking again. It PACES the loop — without it the loop would
/// hammer the router — and decides nothing: what ends the loop is the condition.
const POLL: Duration = Duration::from_millis(50);

/// One alarm of a row: the comparison it grades its series with and the state the row's own
/// messages put it in.
struct AlarmUnderTest {
    /// Its `ComparisonOperator`.
    comparison: &'static str,
    /// Its `Threshold`.
    threshold: f64,
    /// Its `TreatMissingData`.
    treat_missing: &'static str,
    /// The `StateValue` the row's messages imply for it.
    expected_state: &'static str,
}

/// One row: the filter to store, the lines to ingest, what the series must then report, and the two
/// actionless alarms over it.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The filter's `filterPattern`.
    pattern: &'static str,
    /// The transformation's `metricValue`.
    metric_value: &'static str,
    /// The transformation's `defaultValue`, where the row declares one.
    default_value: Option<f64>,
    /// The lines ingested into one closed period window.
    messages: &'static [&'static str],
    /// The `Statistic` the alarms aggregate that window with, and the one the metric read asks for.
    statistic: &'static str,
    /// What that statistic must be over the window, or `None` where the row's lines publish no
    /// datapoint at all.
    expected_aggregate: Option<f64>,
    /// The alarm whose threshold the row's aggregate — or its missing-data treatment — moves.
    subject: AlarmUnderTest,
    /// A second alarm on the SAME series, so the state the subject reaches is a state the
    /// evaluation computed rather than one every alarm here ends up in.
    control: AlarmUnderTest,
}

const ROWS: &[Row] = &[
    Row {
        case: "a counting filter with a zero default value crosses a zero threshold",
        pattern: r#"{ $.event = "order.written" }"#,
        metric_value: "1",
        default_value: Some(0.0),
        messages: &[r#"{"event":"order.read"}"#, r#"{"event":"order.written"}"#],
        statistic: "Sum",
        // The matching line publishes its `metricValue` and the other the `defaultValue`.
        expected_aggregate: Some(1.0),
        subject: AlarmUnderTest {
            comparison: "GreaterThanThreshold",
            threshold: 0.0,
            treat_missing: "missing",
            expected_state: STATE_ALARM,
        },
        control: AlarmUnderTest {
            comparison: "GreaterThanThreshold",
            threshold: 5.0,
            treat_missing: "missing",
            expected_state: STATE_OK,
        },
    },
    Row {
        case: "a selected JSON member graded by Maximum at the threshold",
        pattern: "{ $.ms > 0 }",
        metric_value: "$.ms",
        default_value: None,
        messages: &[r#"{"ms":120}"#, r#"{"ms":300}"#],
        statistic: "Maximum",
        expected_aggregate: Some(300.0),
        subject: AlarmUnderTest {
            comparison: "GreaterThanOrEqualToThreshold",
            threshold: 300.0,
            treat_missing: "notBreaching",
            expected_state: STATE_ALARM,
        },
        control: AlarmUnderTest {
            comparison: "GreaterThanThreshold",
            threshold: 300.0,
            treat_missing: "notBreaching",
            expected_state: STATE_OK,
        },
    },
    Row {
        case: "a space-delimited field graded by Minimum below a threshold",
        pattern: "[ip, status, size]",
        metric_value: "$size",
        default_value: None,
        messages: &["10.0.0.1 500 2048", "10.0.0.2 200 512"],
        statistic: "Minimum",
        expected_aggregate: Some(512.0),
        subject: AlarmUnderTest {
            comparison: "LessThanThreshold",
            threshold: 1_000.0,
            treat_missing: "missing",
            expected_state: STATE_ALARM,
        },
        control: AlarmUnderTest {
            comparison: "LessThanOrEqualToThreshold",
            threshold: 100.0,
            treat_missing: "missing",
            expected_state: STATE_OK,
        },
    },
    Row {
        case: "lines the pattern matches none of publish nothing, so only the missing-data \
               treatment decides",
        pattern: r#"{ $.event = "order.written" }"#,
        metric_value: "1",
        default_value: None,
        messages: &[r#"{"event":"order.read"}"#, r#"{"event":"order.listed"}"#],
        statistic: "Sum",
        expected_aggregate: None,
        subject: AlarmUnderTest {
            comparison: "GreaterThanThreshold",
            threshold: 0.0,
            treat_missing: "notBreaching",
            expected_state: STATE_OK,
        },
        control: AlarmUnderTest {
            comparison: "GreaterThanThreshold",
            threshold: 0.0,
            treat_missing: "missing",
            expected_state: STATE_INSUFFICIENT_DATA,
        },
    },
];

/// Wall-clock now as whole epoch seconds.
fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_secs(),
    )
    .expect("the epoch seconds fit in an i64")
}

/// The start of the period window a row ingests into: the most recent one that has already CLOSED,
/// so the datapoint it publishes is one an evaluation grades rather than one still being published
/// into.
fn closed_period_start() -> i64 {
    (now_secs() / PERIOD_SECS - 1) * PERIOD_SECS
}

/// A log group with one stream, the metric filter of `row` over it, and `row`'s lines ingested into
/// one closed period window of it.
async fn given_filtered_group(
    router: &MultiServiceRouter,
    row: &Row,
    group: &str,
    namespace: &str,
    metric: &str,
) {
    let case = row.case;
    let stream = "events";
    logs(router, case, "CreateLogGroup", &json!({"logGroupName": group})).await;
    logs(
        router,
        case,
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": stream}),
    )
    .await;
    let mut transformation = json!({
        "metricName": metric,
        "metricNamespace": namespace,
        "metricValue": row.metric_value,
    });
    if let Some(default_value) = row.default_value {
        transformation["defaultValue"] = json!(default_value);
    }
    logs(
        router,
        case,
        "PutMetricFilter",
        &json!({
            "logGroupName": group,
            "filterName": "extract",
            "filterPattern": row.pattern,
            "metricTransformations": [transformation],
        }),
    )
    .await;
}

/// Ingest `row`'s lines as one batch stamped inside the window starting at `period_start`, each a
/// second apart so the batch is in chronological order.
async fn ingest(router: &MultiServiceRouter, row: &Row, group: &str, period_start: i64) {
    let case = row.case;
    let events: Vec<Value> = row
        .messages
        .iter()
        .enumerate()
        .map(|(offset, message)| {
            let within = i64::try_from(offset).expect("the batch length fits in an i64") + 1;
            assert!(
                within < PERIOD_SECS,
                "case {case:?}: a batch must fit inside one period window"
            );
            json!({"timestamp": (period_start + within) * 1_000, "message": message})
        })
        .collect();
    let accepted = logs(
        router,
        case,
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": "events",
            "logEvents": events,
        }),
    )
    .await;
    assert!(
        accepted.get("rejectedLogEventsInfo").is_none(),
        "case {case:?}: the batch must be accepted whole, got {accepted}"
    );
}

/// What `GetMetricStatistics` reports for `row`'s statistic over the window starting at
/// `period_start`, or `None` where it reports no datapoint for that window at all.
#[allow(clippy::cast_precision_loss)]
async fn reported_aggregate(
    router: &MultiServiceRouter,
    row: &Row,
    namespace: &str,
    metric: &str,
    period_start: i64,
) -> Option<f64> {
    let answered = cloudwatch(
        router,
        row.case,
        "GetMetricStatistics",
        &json!({
            "Namespace": namespace,
            "MetricName": metric,
            "StartTime": period_start as f64,
            "EndTime": (period_start + PERIOD_SECS) as f64,
            "Period": PERIOD_SECS,
            "Statistics": [row.statistic],
        }),
    )
    .await;
    let points = answered["Datapoints"].as_array().cloned().unwrap_or_default();
    assert!(
        points.len() <= 1,
        "case {:?}: one window reports at most one datapoint, got {points:?}",
        row.case
    );
    points.first().map(|point| {
        point[row.statistic].as_f64().unwrap_or_else(|| {
            panic!(
                "case {:?}: a datapoint carries a numeric {}, got {point}",
                row.case, row.statistic
            )
        })
    })
}

/// Create one alarm over `namespace`/`metric` that declares NO action and whose `ActionsEnabled` is
/// off, so the only thing it can do about a transition is report it.
async fn given_actionless_alarm(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    namespace: &str,
    metric: &str,
    statistic: &str,
    alarm: &AlarmUnderTest,
) {
    cloudwatch(
        router,
        case,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": namespace,
            "MetricName": metric,
            "Statistic": statistic,
            "Period": PERIOD_SECS,
            "EvaluationPeriods": 1,
            "Threshold": alarm.threshold,
            "ComparisonOperator": alarm.comparison,
            "TreatMissingData": alarm.treat_missing,
            "ActionsEnabled": false,
        }),
    )
    .await;
}

/// What `DescribeAlarms` reports as `name`'s `StateValue`.
async fn alarm_state(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let described = cloudwatch(router, case, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
    let alarms = described["MetricAlarms"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        alarms.len(),
        1,
        "case {case:?}: DescribeAlarms must report the one alarm {name:?}, got {described}"
    );
    alarms[0]["StateValue"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the alarm {name:?} reports a StateValue, got {}",
                alarms[0]
            )
        })
        .to_string()
}

/// `name`'s `StateValue`, looked at again until it is `wanted` or [`SETTLE_DEADLINE`] passes.
///
/// Every round is itself a read of the alarm, which materialises whatever its clock has made due, so
/// the loop waits on the CONDITION and never on a span of this host's clock.
async fn settled_state(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    wanted: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let state = alarm_state(router, case, name).await;
        if state == wanted || Instant::now() >= deadline {
            return state;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The history items of `name` of one `HistoryItemType`.
async fn history_items(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    item_type: &str,
) -> Vec<Value> {
    let answered = cloudwatch(
        router,
        case,
        "DescribeAlarmHistory",
        &json!({"AlarmName": name, "HistoryItemType": item_type}),
    )
    .await;
    answered["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Assert `name` reached `alarm.expected_state` and that its history records exactly the transition
/// that reaching it implies — one `StateUpdate` out of `INSUFFICIENT_DATA` where the state moved,
/// none at all where the missing-data treatment left it where the create put it — and no `Action`
/// item either way.
async fn assert_state_and_history(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    alarm: &AlarmUnderTest,
) {
    let state = settled_state(router, case, name, alarm.expected_state).await;
    assert_eq!(
        state, alarm.expected_state,
        "case {case:?}: the alarm {name:?} ({} {} with TreatMissingData {}) must report \
         {:?}, got {state:?}",
        alarm.comparison, alarm.threshold, alarm.treat_missing, alarm.expected_state
    );

    let updates = history_items(router, case, name, STATE_UPDATE).await;
    if alarm.expected_state == STATE_INSUFFICIENT_DATA {
        assert!(
            updates.is_empty(),
            "case {case:?}: the alarm {name:?} never left {STATE_INSUFFICIENT_DATA}, so it \
             records no {STATE_UPDATE} item, got {updates:?}"
        );
    } else {
        let transition = updates
            .iter()
            .find(|item| {
                let data: Value = item["HistoryData"]
                    .as_str()
                    .and_then(|raw| serde_json::from_str(raw).ok())
                    .unwrap_or(Value::Null);
                data["oldState"]["stateValue"].as_str() == Some(STATE_INSUFFICIENT_DATA)
                    && data["newState"]["stateValue"].as_str() == Some(alarm.expected_state)
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the alarm {name:?} must record a {STATE_UPDATE} item moving it \
                     from {STATE_INSUFFICIENT_DATA} to {:?}, got {updates:?}",
                    alarm.expected_state
                )
            });
        assert_eq!(
            transition["AlarmName"].as_str(),
            Some(name),
            "case {case:?}: a history item names the alarm it is about, got {transition}"
        );
    }

    let actions = history_items(router, case, name, ACTION).await;
    assert!(
        actions.is_empty(),
        "case {case:?}: the alarm {name:?} declares no action and has ActionsEnabled off, so it \
         records no {ACTION} item, got {actions:?}"
    );
}

/// An alarm that declares no action at all is evaluated against the metric a Logs metric filter
/// publishes, and leaves `INSUFFICIENT_DATA` for the state those datapoints imply, recording the
/// transition in its history.
#[tokio::test]
async fn an_actionless_alarm_over_a_metric_filter_metric_leaves_insufficient_data() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One emulator per row, so the series a row grades is that row's alone.
        let router = build_router();

        let group = format!("/metric-filter-actionless-alarm/{index}");
        let namespace = format!("Custom/ActionlessAlarm{index}");
        let metric = "Extracted";
        let subject = format!("actionless-subject-{index}");
        let control = format!("actionless-control-{index}");

        // 1. The group, the filter whose matches publish the series, and the two alarms over it,
        //    created BEFORE anything is ingested so the state each reports is one an evaluation
        //    reached rather than one its create settled on.
        given_filtered_group(&router, row, &group, &namespace, metric).await;
        given_actionless_alarm(
            &router,
            case,
            &subject,
            &namespace,
            metric,
            row.statistic,
            &row.subject,
        )
        .await;
        given_actionless_alarm(
            &router,
            case,
            &control,
            &namespace,
            metric,
            row.statistic,
            &row.control,
        )
        .await;
        for (name, alarm) in [(&subject, &row.subject), (&control, &row.control)] {
            // An alarm whose series holds nothing cannot have been graded into ALARM yet, whatever
            // the row goes on to ingest.
            if alarm.expected_state == STATE_ALARM {
                let before = alarm_state(&router, case, name).await;
                assert_ne!(
                    before, STATE_ALARM,
                    "case {case:?}: the alarm {name:?} must not be in {STATE_ALARM} before any \
                     line is ingested, got {before:?}"
                );
            }
        }

        // 2. The lines, stamped into a window that has already closed.
        let period_start = closed_period_start();
        ingest(&router, row, &group, period_start).await;

        // 3. The metric leg: what the filter published is what CloudWatch reports for that window,
        //    computed from the row's own lines. The alarm leg below is about THIS series.
        let reported = reported_aggregate(&router, row, &namespace, metric, period_start).await;
        match (reported, row.expected_aggregate) {
            (Some(reported), Some(expected)) => assert!(
                (reported - expected).abs() <= 1e-9 * expected.abs().max(1.0),
                "case {case:?}: the window must report {} {expected}, got {reported}",
                row.statistic
            ),
            (reported, expected) => assert_eq!(
                reported.is_some(),
                expected.is_some(),
                "case {case:?}: the window must report {expected:?} as its {}, got {reported:?}",
                row.statistic
            ),
        }

        // 4. The alarm leg: each alarm reaches the state the series it watches implies, and says so
        //    in its history.
        assert_state_and_history(&router, case, &subject, &row.subject).await;
        assert_state_and_history(&router, case, &control, &row.control).await;
    }
}
