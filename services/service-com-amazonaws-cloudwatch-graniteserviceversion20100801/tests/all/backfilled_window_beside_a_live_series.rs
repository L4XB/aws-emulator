// SPDX-License-Identifier: CC0-1.0

//! A BACKFILL of one window of a series that is already being published into, and what the two
//! readers of that series — `GetMetricStatistics` and the alarm watching it — answer afterwards.
//!
//! ONE rule, asserted over a table: **every observation a publish carries is stored at its own
//! time stamp and ADDS to the window that time stamp falls in**, so
//!
//! * publishing a window a second time ACCUMULATES with the observations it already holds — the
//!   count and the sum of that window grow by what the second publish carried, while the
//!   statistic over its distribution is unchanged, because the distribution is;
//! * no OTHER window of the series changes, so the windows a verdict already rests on read the
//!   same after a backfill of an older window as before it, and the alarm over them keeps the
//!   state those windows decide.
//!
//! Source: "Publishes metric data to Amazon CloudWatch... If the specified metric does not exist,
//! CloudWatch creates the metric", `MetricDatum$Timestamp` ("The time the metric data was
//! received"), `MetricDatum$StorageResolution` ("Setting this to 1 specifies this metric as a
//! high-resolution metric... a default value of 60 is used") and `GetMetricStatistics`
//! ("CloudWatch aggregates all data points with time stamps that fall within each one-hour
//! period"), from `smithy_query(query="operation", operation="PutMetricData,GetMetricStatistics")`
//! and `smithy_query(query="shape", shape="MetricDatum")`; the alarm side is
//! `MetricAlarm$Period`, `$EvaluationPeriods`, `$ExtendedStatistic`, `$TreatMissingData` and
//! `$Unit` from `smithy_query(query="shape", shape="MetricAlarm")`.
//!
//! The rows differ along what the rule generalises over: the `StorageResolution` the series is
//! stored at, the `Period` a read asks for (sub-minute, the minute and several minutes), how many
//! observations a window holds, how far back the window sits, the alarm's own look-back, its
//! threshold, and which side of that threshold the live windows stand on.
//!
//! Why this shape: a client diagnosing a latency breach backfills a window of a component series
//! while the workload keeps publishing into the newest ones, and then reads both — the backfilled
//! window for the component's history and the newest windows for the breach the alarm is in. The
//! two must not contaminate each other.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, graded_window_stamp, ok, LOOK_INTERVAL};

/// The customer namespace every series below is published into.
const NAMESPACE: &str = "Custom/FrameDiagnosis";

/// The metric every series below is a time series of.
const METRIC: &str = "Time";

/// The unit every observation carries, and the one each alarm selects its observations by: "If
/// you specify a unit, the operation returns only data that was collected with that unit
/// specified" (`MetricAlarm$Unit`).
const UNIT: &str = "Milliseconds";

/// The comparison every alarm below is graded by, so a value ABOVE its threshold breaches.
const COMPARISON: &str = "GreaterThanThreshold";

/// The missing-data arm every alarm below configures: a window the series holds nothing for
/// "counts as not breaching".
const TREAT_MISSING: &str = "notBreaching";

/// The percentile every alarm below grades its windows by, and the one every read below asks for.
const PERCENTILE: &str = "p90";

/// The two states an alarm below is decided into.
const ALARM: &str = "ALARM";
const OK: &str = "OK";

/// How long a case keeps looking for the state the clock owes before calling it undelivered.
///
/// Generous on purpose: an evaluation is owed a span after the write that configured the alarm,
/// and nothing here asserts how fast the host runs — only a state that never arrives fails a
/// case.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How far two readings of one double may sit apart and still be the same number.
const VALUE_TOLERANCE: f64 = 1e-9;

/// How far two instants may sit apart and still name the same window.
const INSTANT_TOLERANCE_SECS: f64 = 0.001;

/// How many seconds apart the observations of a window sit, so a window holds a DISTRIBUTION
/// rather than one repeated number and a percentile of it means something.
const OBSERVATION_SPACING_SECS: f64 = 2.0;

/// The same spacing in whole seconds, for counting how many observations a window holds.
const SPACING_SECONDS: u32 = 2;

/// Where a healthy observation sits relative to its alarm's threshold, and where a breaching one
/// does: far enough either side that no jitter carries one across.
const HEALTHY_FACTOR: f64 = 0.3;
const BREACHING_FACTOR: f64 = 1.3;

/// How far the jitter of one observation reaches, as a factor of the threshold.
const JITTER_FACTOR: f64 = 0.01;

/// One observation of a series whose alarm has `threshold`, the `index`th of its window.
fn observation(threshold: f64, index: u32, breaching: bool) -> f64 {
    let base = if breaching {
        BREACHING_FACTOR
    } else {
        HEALTHY_FACTOR
    };
    threshold * (base + JITTER_FACTOR * f64::from(index % 5))
}

/// Publish `count` observations into the window starting at `start`, one every
/// [`OBSERVATION_SPACING_SECS`], under the dimension that makes `series` a series of its own.
async fn publish_window(
    router: &MultiServiceRouter,
    series: &str,
    storage_resolution: i32,
    start: f64,
    count: u32,
    threshold: f64,
    breaching: bool,
) {
    let data: Vec<Value> = (0..count)
        .map(|index| {
            json!({
                "MetricName": METRIC,
                "Dimensions": [{"Name": "Component", "Value": series}],
                "Value": observation(threshold, index, breaching),
                "Unit": UNIT,
                "StorageResolution": storage_resolution,
                "Timestamp": start + f64::from(index) * OBSERVATION_SPACING_SECS,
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

/// One `GetMetricStatistics` read of `series` over `[start, start + period)` at `period`, with
/// whichever statistic members `statistics` names, as the `(window start, value)` pairs of
/// `member` it answers.
async fn read_window(
    router: &MultiServiceRouter,
    series: &str,
    period: i32,
    start: f64,
    statistics: &Value,
    member: impl Fn(&Value) -> Option<f64>,
) -> Vec<(f64, f64)> {
    let mut request = json!({
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": [{"Name": "Component", "Value": series}],
        "StartTime": start,
        "EndTime": start + f64::from(period),
        "Period": period,
        "Unit": UNIT,
    });
    for (key, value) in statistics.as_object().cloned().unwrap_or_default() {
        request[key.as_str()] = value;
    }
    let answered = ok(router, "GetMetricStatistics", &request).await;
    answered["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|datapoint| {
            let at = datapoint.get("Timestamp").and_then(Value::as_f64)?;
            member(datapoint).map(|value| (at, value))
        })
        .collect()
}

/// The value the window starting at `start` reports for the basic statistic `name`.
async fn basic(
    router: &MultiServiceRouter,
    case: &str,
    series: &str,
    period: i32,
    start: f64,
    name: &str,
) -> f64 {
    let read = read_window(
        router,
        series,
        period,
        start,
        &json!({"Statistics": [name]}),
        |datapoint| datapoint.get(name).and_then(Value::as_f64),
    )
    .await;
    only_window(case, name, &read, start)
}

/// The same for the percentile [`PERCENTILE`], which travels on its own member: "you must specify
/// either Statistics or ExtendedStatistics, but not both"
/// (`GetMetricStatisticsInput$ExtendedStatistics`).
async fn percentile(
    router: &MultiServiceRouter,
    case: &str,
    series: &str,
    period: i32,
    start: f64,
) -> f64 {
    let read = read_window(
        router,
        series,
        period,
        start,
        &json!({"ExtendedStatistics": [PERCENTILE]}),
        |datapoint| {
            datapoint
                .pointer(&format!("/ExtendedStatistics/{PERCENTILE}"))
                .and_then(Value::as_f64)
        },
    )
    .await;
    only_window(case, PERCENTILE, &read, start)
}

/// The one value `read` reports for the window starting at `start`.
fn only_window(case: &str, what: &str, read: &[(f64, f64)], start: f64) -> f64 {
    read.iter()
        .find(|(at, _)| (at - start).abs() < INSTANT_TOLERANCE_SECS)
        .map(|(_, value)| *value)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a datapoint reporting {what} for the window at {start}, \
                 got {read:?}"
            )
        })
}

/// One row of the accumulation table: how the series is stored, the period it is read back at,
/// how many observations one publish of the window carries and how far back the window sits.
#[derive(Clone, Copy, Debug)]
struct Accumulation {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The `StorageResolution` every observation of the row is published with.
    storage_resolution: i32,
    /// The `Period` the row's window is read back at.
    period: i32,
    /// How many observations ONE publish of the window carries.
    count: u32,
    /// How many whole periods back from the newest closed one the window sits.
    periods_back: u32,
}

/// The accumulation table: one row per shape the rule generalises over.
const ACCUMULATIONS: &[Accumulation] = &[
    Accumulation {
        case: "a high-resolution window read back at a sub-minute period",
        storage_resolution: 1,
        period: 30,
        count: 6,
        periods_back: 4,
    },
    Accumulation {
        case: "a high-resolution window read back at the minute",
        storage_resolution: 1,
        period: 60,
        count: 12,
        periods_back: 3,
    },
    Accumulation {
        case: "a regular-resolution window read back at the minute",
        storage_resolution: 60,
        period: 60,
        count: 4,
        periods_back: 5,
    },
    Accumulation {
        case: "a regular-resolution window read back at five minutes",
        storage_resolution: 60,
        period: 300,
        count: 9,
        periods_back: 2,
    },
    Accumulation {
        case: "a window one single observation was backfilled into",
        storage_resolution: 1,
        period: 60,
        count: 1,
        periods_back: 6,
    },
];

/// The threshold the accumulation rows place their observations against: they are never graded by
/// an alarm, so one value serves for all of them.
const ACCUMULATION_THRESHOLD: f64 = 1_000.0;

#[tokio::test]
async fn a_second_publish_of_one_window_accumulates_and_leaves_every_other_window() {
    let router = build_router();
    for (index, row) in ACCUMULATIONS.iter().enumerate() {
        let case = row.case;
        let series = format!("accumulation-{index}");
        let period = f64::from(row.period);
        let newest = graded_window_stamp(period) - period / 2.0;
        let backfilled = newest - f64::from(row.periods_back) * period;

        // The window a live publisher is filling meanwhile: the newest closed one, which the
        // backfill below must leave exactly as it is.
        publish_window(
            &router,
            &series,
            row.storage_resolution,
            newest,
            row.count,
            ACCUMULATION_THRESHOLD,
            true,
        )
        .await;
        // ...and the window the client backfills, published once.
        publish_window(
            &router,
            &series,
            row.storage_resolution,
            backfilled,
            row.count,
            ACCUMULATION_THRESHOLD,
            false,
        )
        .await;

        let expected = f64::from(row.count);
        let first_samples =
            basic(&router, case, &series, row.period, backfilled, "SampleCount").await;
        assert!(
            (first_samples - expected).abs() < VALUE_TOLERANCE,
            "case {case:?}: expected the backfilled window to report {expected} samples, got \
             {first_samples}"
        );
        let first_sum = basic(&router, case, &series, row.period, backfilled, "Sum").await;
        let first_average = basic(&router, case, &series, row.period, backfilled, "Average").await;
        let first_percentile = percentile(&router, case, &series, row.period, backfilled).await;
        let live_before = basic(&router, case, &series, row.period, newest, "SampleCount").await;

        // The SAME window published a second time, carrying the same observations.
        publish_window(
            &router,
            &series,
            row.storage_resolution,
            backfilled,
            row.count,
            ACCUMULATION_THRESHOLD,
            false,
        )
        .await;

        let samples = basic(&router, case, &series, row.period, backfilled, "SampleCount").await;
        assert!(
            (samples - 2.0 * expected).abs() < VALUE_TOLERANCE,
            "case {case:?}: expected the twice-published window to report {} samples, got {samples}",
            2.0 * expected
        );
        let sum = basic(&router, case, &series, row.period, backfilled, "Sum").await;
        assert!(
            (sum - 2.0 * first_sum).abs() < VALUE_TOLERANCE * first_sum.abs().max(1.0),
            "case {case:?}: expected the sum to grow to {}, got {sum}",
            2.0 * first_sum
        );
        // The distribution is the same one twice over, so the statistics OVER it do not move.
        let average = basic(&router, case, &series, row.period, backfilled, "Average").await;
        assert!(
            (average - first_average).abs() < VALUE_TOLERANCE * first_average.abs().max(1.0),
            "case {case:?}: expected the average to stay {first_average}, got {average}"
        );
        let after = percentile(&router, case, &series, row.period, backfilled).await;
        assert!(
            (after - first_percentile).abs() < VALUE_TOLERANCE * first_percentile.abs().max(1.0),
            "case {case:?}: expected {PERCENTILE} to stay {first_percentile}, got {after}"
        );
        // ...and the window the publisher is filling is untouched by the backfill of another.
        let live_after = basic(&router, case, &series, row.period, newest, "SampleCount").await;
        assert!(
            (live_after - live_before).abs() < VALUE_TOLERANCE,
            "case {case:?}: expected the live window to keep its {live_before} samples, got \
             {live_after}"
        );
    }
}

/// One row of the alarm table: the look-back the alarm grades, the threshold it grades against,
/// and which side of it the windows the series really holds stand on.
#[derive(Clone, Copy, Debug)]
struct Watched {
    /// What this row is about.
    case: &'static str,
    /// The `StorageResolution` the watched series is stored at.
    storage_resolution: i32,
    /// The alarm's `Period`: the width of one graded window.
    period: i32,
    /// The alarm's `EvaluationPeriods`.
    evaluation_periods: i32,
    /// How many windows the row fills, oldest to newest — at least one more than the look-back.
    windows: u32,
    /// The alarm's `Threshold`.
    threshold: f64,
    /// Whether the filled windows breach it.
    breaching: bool,
    /// The state those windows decide.
    state: &'static str,
}

/// The alarm table: the two directions of the verdict, at a sub-minute period over a
/// high-resolution series and at the minute over a regular-resolution one.
const WATCHED: &[Watched] = &[
    Watched {
        case: "a sub-minute percentile alarm over breaching high-resolution windows",
        storage_resolution: 1,
        period: 30,
        evaluation_periods: 3,
        windows: 6,
        threshold: 15_000.0,
        breaching: true,
        state: ALARM,
    },
    Watched {
        case: "the same alarm over windows that stand under its threshold",
        storage_resolution: 1,
        period: 30,
        evaluation_periods: 3,
        windows: 6,
        threshold: 2_400.0,
        breaching: false,
        state: OK,
    },
    Watched {
        case: "a minute-period alarm over two breaching minutes of a regular-resolution series",
        storage_resolution: 60,
        period: 60,
        evaluation_periods: 2,
        windows: 3,
        threshold: 450.0,
        breaching: true,
        state: ALARM,
    },
    Watched {
        case: "the same minute-period alarm over minutes under its threshold",
        storage_resolution: 60,
        period: 60,
        evaluation_periods: 2,
        windows: 3,
        threshold: 8_000.0,
        breaching: false,
        state: OK,
    },
];

/// How far back the window a row backfills sits from the oldest window it filled: far enough to
/// be outside the look-back the alarm grades, which is what makes the backfill a reading of the
/// component's HISTORY rather than of the breach.
const BACKFILL_DISTANCE_SECS: f64 = 300.0;

/// How many observations one backfill of that window carries.
const BACKFILL_SAMPLES: u32 = 5;

/// The alarm `row` configures over its own series.
fn alarm_of(row: &Watched, name: &str) -> Value {
    json!({
        "AlarmName": name,
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": [{"Name": "Component", "Value": name}],
        "ExtendedStatistic": PERCENTILE,
        "Period": row.period,
        "EvaluationPeriods": row.evaluation_periods,
        "Threshold": row.threshold,
        "ComparisonOperator": COMPARISON,
        "TreatMissingData": TREAT_MISSING,
        "Unit": UNIT,
        "ActionsEnabled": false,
    })
}

/// The alarm as a read reports it, once its `StateValue` is `wanted` — looked for again until it
/// is, or until the deadline passes.
async fn settled(router: &MultiServiceRouter, case: &str, name: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
        let reported = described["MetricAlarms"][0].clone();
        if reported.get("StateValue").and_then(Value::as_str) == Some(wanted) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected StateValue {wanted:?}, got {reported}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The `StateValue` one read reports for `name`.
async fn state_of(router: &MultiServiceRouter, name: &str) -> String {
    let described = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
    described["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The two consecutive WHOLE minutes that lie inside `[start, end)`, newest last — the pair a
/// client reads when it asks whether the series has stood on one side of the threshold for two
/// minutes running.
fn two_consecutive_minutes(start: f64, end: f64) -> (f64, f64) {
    let newest = (end / 60.0).floor() * 60.0 - 60.0;
    assert!(
        newest - 60.0 >= start,
        "the filled span [{start}, {end}) must hold two whole minutes, got the pair at {} and \
         {newest}",
        newest - 60.0
    );
    (newest - 60.0, newest)
}

#[tokio::test]
async fn a_backfilled_window_moves_neither_the_live_minutes_nor_the_alarm_over_them() {
    let router = build_router();
    for (index, row) in WATCHED.iter().enumerate() {
        let case = row.case;
        let name = format!("watched-{index}");
        let period = f64::from(row.period);
        let newest = graded_window_stamp(period) - period / 2.0;
        let oldest = newest - f64::from(row.windows - 1) * period;
        let per_window = u32::try_from(row.period).unwrap_or(0) / SPACING_SECONDS;

        ok(&router, "PutMetricAlarm", &alarm_of(row, &name)).await;
        for window in 0..row.windows {
            publish_window(
                &router,
                &name,
                row.storage_resolution,
                oldest + f64::from(window) * period,
                per_window,
                row.threshold,
                row.breaching,
            )
            .await;
        }

        // The state the windows the series really holds decide.
        settled(&router, case, &name, row.state).await;

        // ...and the two consecutive minutes a client reads to see the same thing in the data:
        // the percentile of each stands on the side of the threshold the state stands for.
        let (earlier, later) = two_consecutive_minutes(oldest, newest + period);
        let mut before: Vec<(f64, f64, f64)> = Vec::new();
        for minute in [earlier, later] {
            let value = percentile(&router, case, &name, 60, minute).await;
            let samples = basic(&router, case, &name, 60, minute, "SampleCount").await;
            assert_eq!(
                value > row.threshold,
                row.breaching,
                "case {case:?}: expected the minute at {minute} to stand {} the threshold {}, \
                 got {PERCENTILE} {value}",
                if row.breaching { "above" } else { "under" },
                row.threshold
            );
            before.push((minute, value, samples));
        }

        // A backfill of a window well before the look-back, published TWICE, carrying the
        // observations of the OTHER side of the threshold.
        let backfilled = oldest - BACKFILL_DISTANCE_SECS;
        for _ in 0..2 {
            publish_window(
                &router,
                &name,
                row.storage_resolution,
                backfilled,
                BACKFILL_SAMPLES,
                row.threshold,
                !row.breaching,
            )
            .await;
        }
        let expected = f64::from(2 * BACKFILL_SAMPLES);
        let samples = basic(&router, case, &name, row.period, backfilled, "SampleCount").await;
        assert!(
            (samples - expected).abs() < VALUE_TOLERANCE,
            "case {case:?}: expected the twice-backfilled window to hold {expected} samples, got \
             {samples}"
        );

        // ...and neither the minutes the verdict rests on nor the verdict itself moved.
        for (minute, value, counted) in before {
            let now = percentile(&router, case, &name, 60, minute).await;
            assert!(
                (now - value).abs() < VALUE_TOLERANCE * value.abs().max(1.0),
                "case {case:?}: expected the minute at {minute} to keep {PERCENTILE} {value}, got \
                 {now}"
            );
            let samples = basic(&router, case, &name, 60, minute, "SampleCount").await;
            assert!(
                (samples - counted).abs() < VALUE_TOLERANCE,
                "case {case:?}: expected the minute at {minute} to keep its {counted} samples, \
                 got {samples}"
            );
        }
        let state = state_of(&router, &name).await;
        assert_eq!(
            state, row.state,
            "case {case:?}: expected the backfill of an older window to leave the alarm in \
             {:?}, got {state:?}",
            row.state
        );
    }
}
