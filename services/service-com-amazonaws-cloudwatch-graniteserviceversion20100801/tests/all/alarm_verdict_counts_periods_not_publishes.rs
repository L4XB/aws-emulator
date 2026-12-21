// SPDX-License-Identifier: CC0-1.0

//! WHAT a metric alarm's verdict waits for: the PERIODS its own declaration names, and not the
//! number of observations the workload publishes into each of them.
//!
//! ONE rule, asserted over a table: **an alarm reports `ALARM` once each of the periods it
//! evaluates holds observations that breach its threshold, and reports the cleared state while
//! one of them does not — whatever number of observations each of those periods holds.** A period
//! is folded into ONE datapoint out of every observation stamped inside it ("CloudWatch aggregates
//! all data points with time stamps that fall within each one-hour period",
//! `smithy_query(query="doc",shape="GetMetricStatistics")`), and `EvaluationPeriods` is "the number
//! of periods over which data is compared to the specified threshold"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="EvaluationPeriods")`) — so what
//! stands between a workload that starts breaching and the verdict a client polls for is
//! `EvaluationPeriods` periods of the alarm's own `Period`, which a publisher that writes once a
//! period and one that writes thirty times a period reach alike.
//!
//! That is what makes such a verdict attributable to the SERIES rather than to how chatty the
//! workload is: a client diagnosing a breach reads the same state from a once-a-period publisher
//! and from a once-a-second one, and a client that has to wait for it waits for the declaration's
//! own periods and for nothing else.
//!
//! The rows differ along what the rule generalises over: the cadence the alarm is declared at (a
//! sub-minute `Period` and the minute, the two `PutMetricAlarmInput$Period` admits — "Valid values
//! are 10, 20, 30, and any multiple of 60"), how many periods it evaluates, HOW MANY OBSERVATIONS
//! each period holds (one, a handful, one a second), the resolution the series is stored at ("Setting
//! this to 1 specifies this metric as a high-resolution metric […] Setting this to 60 specifies this
//! metric as a regular-resolution metric", `smithy_query(query="doc",shape="MetricDatum",
//! member="StorageResolution")`), the statistic the window is folded by (a percentile and an
//! aggregate) and whether every period it evaluates breaches or only some of them.
//!
//! Every observation below is stamped into a period that has already CLOSED, so nothing here waits
//! for the wall clock to carry a window over: what each row asserts is the verdict of the windows it
//! filled, read once every alarm's first evaluation is due.

use serde_json::{json, Value};

use crate::harness::{build_router, graded_window_stamp, ok, wait_for_evaluation,
    wait_for_period_room};

/// The namespace and metric every row of the table publishes into and declares its alarm over.
const NAMESPACE: &str = "Custom/VerdictCountsPeriods";
const METRIC: &str = "Time";

/// The dimension a row's observations carry its own case under, so no row reads another's series.
const CASE_DIMENSION: &str = "Case";

/// The unit every observation carries and every alarm selects, so each alarm grades the series its
/// own declaration names.
const UNIT: &str = "Milliseconds";

/// The threshold every alarm compares against, and the reading each observation carries: well over
/// the threshold, so every period a row fills breaches it under either statistic.
const THRESHOLD: f64 = 15_000.0;
const BREACHING_READING: f64 = 19_500.0;

/// How much of the shortest window a row is anchored in must still be ahead when the table
/// publishes: enough for every publish and for the read that follows the first evaluations, so
/// every row's observations stay in the windows it placed them relative to.
const ANCHOR_PERIOD_SECS: f64 = 30.0;
const ANCHOR_ROOM_SECS: f64 = 8.0;

/// One row of the table.
struct Row {
    /// What this row is about, named by every assertion it makes, and the dimension value and
    /// alarm name that make it its own series.
    key: &'static str,
    /// The alarm's `Period`, in seconds.
    period: f64,
    /// The alarm's `EvaluationPeriods`.
    evaluation_periods: i64,
    /// The alarm's `Statistic`, for a row that folds a window with one.
    statistic: Option<&'static str>,
    /// The alarm's `ExtendedStatistic`, for a row that folds a window with a percentile.
    extended_statistic: Option<&'static str>,
    /// `MetricDatum$StorageResolution` every observation of this row is published with.
    storage_resolution: i64,
    /// How many observations this row publishes into EACH window it fills.
    observations_per_window: i64,
    /// How many of the newest closed windows this row fills, counting back from the newest window
    /// an evaluation grades.
    filled_windows: i64,
    /// The state the evaluation must put the alarm in.
    state: &'static str,
}

/// The table: the cadences, the per-window observation counts and the two directions of the rule.
const ROWS: &[Row] = &[
    Row {
        key: "sub-minute-one-reading-a-window",
        period: 30.0,
        evaluation_periods: 3,
        statistic: None,
        extended_statistic: Some("p90"),
        storage_resolution: 1,
        observations_per_window: 1,
        filled_windows: 5,
        state: "ALARM",
    },
    Row {
        key: "sub-minute-a-reading-a-second",
        period: 30.0,
        evaluation_periods: 3,
        statistic: None,
        extended_statistic: Some("p90"),
        storage_resolution: 1,
        observations_per_window: 30,
        filled_windows: 5,
        state: "ALARM",
    },
    Row {
        key: "sub-minute-one-period-short",
        period: 30.0,
        evaluation_periods: 3,
        statistic: None,
        extended_statistic: Some("p90"),
        storage_resolution: 1,
        observations_per_window: 30,
        filled_windows: 2,
        state: "OK",
    },
    Row {
        key: "the-minute-one-reading-a-window",
        period: 60.0,
        evaluation_periods: 2,
        statistic: Some("Average"),
        extended_statistic: None,
        storage_resolution: 60,
        observations_per_window: 1,
        filled_windows: 4,
        state: "ALARM",
    },
    Row {
        key: "the-minute-many-readings-a-window",
        period: 60.0,
        evaluation_periods: 2,
        statistic: Some("Average"),
        extended_statistic: None,
        storage_resolution: 60,
        observations_per_window: 12,
        filled_windows: 4,
        state: "ALARM",
    },
    Row {
        key: "the-minute-one-period-short",
        period: 60.0,
        evaluation_periods: 2,
        statistic: Some("Average"),
        extended_statistic: None,
        storage_resolution: 60,
        observations_per_window: 12,
        filled_windows: 1,
        state: "OK",
    },
];

/// The instant the newest window an evaluation of `period` grades BEGINS at.
fn newest_graded_window_start(period: f64) -> f64 {
    graded_window_stamp(period) - period / 2.0
}

/// The observations one row publishes: `observations_per_window` of them spread inside each of the
/// `filled_windows` newest closed windows, each stamped at the middle of the slot it occupies in
/// its window so no observation can fall into a neighbouring one.
fn observations(row: &Row) -> Vec<Value> {
    let newest_start = newest_graded_window_start(row.period);
    let mut data: Vec<Value> = Vec::new();
    for back in 0..row.filled_windows {
        #[allow(clippy::cast_precision_loss)]
        let window_start = newest_start - (back as f64) * row.period;
        #[allow(clippy::cast_precision_loss)]
        let slot = row.period / (row.observations_per_window as f64);
        for index in 0..row.observations_per_window {
            #[allow(clippy::cast_precision_loss)]
            let at = window_start + (index as f64 + 0.5) * slot;
            data.push(json!({
                "MetricName": METRIC,
                "Dimensions": [{ "Name": CASE_DIMENSION, "Value": row.key }],
                "Value": BREACHING_READING,
                "Unit": UNIT,
                "StorageResolution": row.storage_resolution,
                "Timestamp": at,
            }));
        }
    }
    data
}

/// The alarm one row declares over its own series.
fn alarm_of(row: &Row) -> Value {
    let mut alarm = json!({
        "AlarmName": row.key,
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": [{ "Name": CASE_DIMENSION, "Value": row.key }],
        "Period": row.period,
        "EvaluationPeriods": row.evaluation_periods,
        "Threshold": THRESHOLD,
        "ComparisonOperator": "GreaterThanThreshold",
        // The arm a deployed latency alarm is declared with: a period its series holds nothing for
        // "counts as not breaching", so a row one period short of its declaration reports the
        // cleared state rather than being left undecided.
        "TreatMissingData": "notBreaching",
        "Unit": UNIT,
        "ActionsEnabled": false,
    });
    if let Some(statistic) = row.statistic {
        alarm["Statistic"] = json!(statistic);
    }
    if let Some(percentile) = row.extended_statistic {
        alarm["ExtendedStatistic"] = json!(percentile);
    }
    alarm
}

/// How many observations the series of `row` really holds inside the windows it filled, read back
/// through `GetMetricStatistics`: "The number of data points used for the statistical calculation"
/// (`smithy_query(query="doc",shape="Datapoint",member="SampleCount")`), summed over the windows the
/// read lays over that span.
async fn stored_observations(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
) -> f64 {
    let newest_start = newest_graded_window_start(row.period);
    #[allow(clippy::cast_precision_loss)]
    let oldest_start = newest_start - (row.filled_windows as f64) * row.period;
    let read = ok(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": [{ "Name": CASE_DIMENSION, "Value": row.key }],
            "StartTime": oldest_start,
            "EndTime": newest_start + 2.0 * row.period,
            "Period": row.period,
            "Statistics": ["SampleCount"],
            "Unit": UNIT,
        }),
    )
    .await;
    read["Datapoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|datapoint| datapoint["SampleCount"].as_f64())
        .sum()
}

#[tokio::test]
async fn an_alarms_verdict_counts_the_periods_it_declares_and_not_the_publishes_in_them() {
    let router = build_router();
    // Every row is anchored on the window the clock is in, so the whole table is published and read
    // inside one of them: a boundary crossed in between would carry every row's observations one
    // window further back than the row placed them.
    wait_for_period_room(ANCHOR_PERIOD_SECS, ANCHOR_ROOM_SECS).await;
    for row in ROWS {
        ok(
            &router,
            "PutMetricData",
            &json!({ "Namespace": NAMESPACE, "MetricData": observations(row) }),
        )
        .await;
        ok(&router, "PutMetricAlarm", &alarm_of(row)).await;
    }
    // "the alarm state is immediately set to INSUFFICIENT_DATA. The alarm is then evaluated and its
    // state is set appropriately" (`PutMetricAlarm`), so the states below are read once every one of
    // those first evaluations is due. One wait serves the whole table.
    wait_for_evaluation();

    for row in ROWS {
        let case = row.key;
        // The verdict rests on observations the series really holds: as many as this row published,
        // in the windows it published them into.
        #[allow(clippy::cast_precision_loss)]
        let published = (row.observations_per_window * row.filled_windows) as f64;
        let stored = stored_observations(&router, row).await;
        assert!(
            (stored - published).abs() < f64::EPSILON,
            "case {case:?}: expected the series to hold the {published} observation(s) the row \
             published, got {stored:?}"
        );

        let described = ok(
            &router,
            "DescribeAlarms",
            &json!({ "AlarmNames": [row.key], "AlarmTypes": ["MetricAlarm"] }),
        )
        .await;
        let alarms = described["MetricAlarms"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            alarms.len(),
            1,
            "case {case:?}: expected exactly the alarm {case:?} to be reported, got {described}"
        );
        let reported = alarms.into_iter().next().unwrap_or(Value::Null);
        assert_eq!(
            reported["StateValue"].as_str(),
            Some(row.state),
            "case {case:?}: expected an alarm over {} period(s) of {} s with {} of them breaching \
             to report {:?}, got {reported}",
            row.evaluation_periods,
            row.period,
            row.filled_windows,
            row.state
        );
        // ...and the declaration the verdict was computed under is the one it was written with: a
        // transition reads the series, it does not rewrite the alarm.
        assert_eq!(
            reported["Period"].as_f64(),
            Some(row.period),
            "case {case:?}: expected the alarm to still report the Period it was declared with \
             ({}), got {reported}",
            row.period
        );
        assert_eq!(
            reported["EvaluationPeriods"].as_i64(),
            Some(row.evaluation_periods),
            "case {case:?}: expected the alarm to still report the EvaluationPeriods it was \
             declared with ({}), got {reported}",
            row.evaluation_periods
        );
    }
}
