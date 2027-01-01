// SPDX-License-Identifier: CC0-1.0

//! What ONE window of a grid folds: the observations stamped inside it, the window a change of
//! regime falls INSIDE included — the bucket a latency drill-down keeps when it reads the series
//! before the change has left that bucket.
//!
//! RULE: a `GetMetricStatistics` datapoint aggregates exactly the observations whose own time
//! stamps fall inside its `Period`-long window — "CloudWatch aggregates data points based on the
//! length of the period that you specify […] CloudWatch aggregates all data points with time stamps
//! that fall within each one-hour period" (`GetMetricStatistics`), with `Average` "the average of
//! the metric values that correspond to the data point" and `SampleCount` "the number of metric
//! values that contributed to the aggregate value" (`Datapoint`). So one window of a coarser grid
//! reports exactly what the FINEST windows inside it report together: its `SampleCount` is their
//! counts summed, and its `Average` is their averages weighted by those counts — and the one window
//! a change of regime falls inside therefore reports a value BETWEEN what its own seconds of each
//! regime hold, while the window after it reports the new band alone (the sibling suite
//! [`crate::degraded_flip_period_windows`] asserts that half over every period).
//!
//! Why it matters: a drill-down keeps the NEWEST datapoint of the series to attribute a breach. For
//! as long as the window the change falls inside is still the newest one, that datapoint is the
//! blend of both regimes and stands under the threshold the breaching regime stands above; it is
//! the next window that reports the breach alone. A reader that took the blend for a defect of the
//! aggregation would be reading a window the change had not yet left.
//!
//! The rows span what the rule generalises over: the PERIOD the coarser grid is laid at, WHICH
//! series is read (the dependency's own, in its own namespace, and the end-to-end reading composed
//! from it), and which window of each grid is held against its seconds — every closed one,
//! including the window the change falls inside.
//!
//! Nothing here reaches into a state struct, and every wait polls for its CONDITION until a
//! generous deadline passes.
//!
//! Member and doc sources:
//! `smithy_query(query="operation",operation="GetMetricStatistics,PutMetricData")` and
//! `smithy_query(query="shape",shape="Datapoint,MetricDatum")`.

use std::time::Instant;

use serde_json::Value;

use crate::degraded_flip_period_windows::{
    dependency_dimensions, frame_dimensions, launch_the_publisher, now_secs, one_second_frames,
    rewrite_the_latency_flag, windows, Window, DEGRADED_BAND, DEGRADED_MODE, DEPENDENCY_METRIC,
    DEPENDENCY_NAMESPACE, END_TO_END, HEALTHY_BAND, INTERNAL_CEILING, INTERNAL_FLOOR, METRIC,
    NAMESPACE, POLL_BUDGET, POLL_INTERVAL,
};

/// The cluster, the family, the log group and the two flags this suite's own copy of the publisher
/// stack runs under — its own names, over an engine of its own.
const CLUSTER: &str = "flipminute";
const FAMILY: &str = "flipminute";
const LOG_GROUP: &str = "/emulator/ecs/flipminute";
const LATENCY_FLAG: &str = "/flipminute/prod/quartz-latency-mode";
const PUBLISH_FLAG: &str = "/flipminute/prod/publish-dependency-metrics";

/// How many frames stand before the rewrite and how many after it, so the grids below hold closed
/// windows on both sides of it.
const FRAMES_BEFORE: usize = 6;
const FRAMES_AFTER: usize = 8;

/// The periods the coarser grids are laid at, each a division of a minute a high-resolution series
/// may be read at ("if the `StorageResolution` field in the metric is 1, […] valid values are 1, 5,
/// 10, 20, 30", `GetMetricStatisticsInput$Period`).
const PERIODS_SECS: [i64; 2] = [5, 10];

/// How far two readings of one aggregate may differ and still be the same number: the frames are
/// whole milliseconds, so only the arithmetic's own last bits may differ.
const SLACK_MS: f64 = 1e-6;

/// One series the rule is read over, with the two bands a reading of it falls in under the two
/// regimes — the dependency's own bands, and those bands plus the internal pipeline for the
/// end-to-end reading composed out of it.
struct Series {
    case: &'static str,
    namespace: &'static str,
    metric: &'static str,
    dimensions: fn() -> Value,
    healthy: (f64, f64),
    degraded: (f64, f64),
}

fn end_to_end_dimensions() -> Value {
    frame_dimensions(END_TO_END)
}

const SERIES: &[Series] = &[
    Series {
        case: "the dependency's own share, in its own namespace",
        namespace: DEPENDENCY_NAMESPACE,
        metric: DEPENDENCY_METRIC,
        dimensions: dependency_dimensions,
        healthy: HEALTHY_BAND,
        degraded: DEGRADED_BAND,
    },
    Series {
        case: "the end-to-end lag the frame is measured by",
        namespace: NAMESPACE,
        metric: METRIC,
        dimensions: end_to_end_dimensions,
        healthy: (
            HEALTHY_BAND.0 + INTERNAL_FLOOR,
            HEALTHY_BAND.1 + INTERNAL_CEILING,
        ),
        degraded: (
            DEGRADED_BAND.0 + INTERNAL_FLOOR,
            DEGRADED_BAND.1 + INTERNAL_CEILING,
        ),
    },
];

/// The windows of `held` that are CLOSED at `read_at` — the only ones two reads made a moment apart
/// must agree about, since a frame published between them lands in the window the clock is still
/// inside.
fn closed_at(held: &[Window], period: i64, read_at: i64) -> Vec<Window> {
    held.iter()
        .copied()
        .filter(|window| window.at + period as f64 <= read_at as f64)
        .collect()
}

/// RULE: every closed window of a grid reports the `SampleCount` and the `Average` of exactly the
/// one-second windows inside it — the window the latency flag's rewrite falls inside included,
/// which is why that one window reports a value between what its own seconds of each regime hold.
#[tokio::test]
async fn a_window_reports_what_its_own_seconds_hold() {
    let case = "the window a rewrite falls inside";
    let router =
        launch_the_publisher(CLUSTER, FAMILY, LOG_GROUP, LATENCY_FLAG, PUBLISH_FLAG, case).await;

    // ---- the frames published while the flag still reads healthy.
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let frames = one_second_frames(&router, case).await;
        if frames.len() >= FRAMES_BEFORE {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {FRAMES_BEFORE} frames before the rewrite, got {frames:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // ---- the one write of the run, and the frames that read it.
    rewrite_the_latency_flag(&router, LATENCY_FLAG, case).await;
    let deadline = Instant::now() + POLL_BUDGET;
    let crossed = loop {
        let frames = one_second_frames(&router, case).await;
        let degraded: Vec<f64> = frames
            .iter()
            .filter(|window| window.average >= DEGRADED_BAND.0)
            .map(|window| window.at)
            .collect();
        if degraded.len() >= FRAMES_AFTER {
            break degraded[0];
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {FRAMES_AFTER} frames drawn from the degraded band once the \
             flag was rewritten to {DEGRADED_MODE:?}, got {frames:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    // ---- every closed window of every grid, held against the seconds it folded.
    for row in SERIES {
        let read_at = now_secs();
        let seconds = windows(
            &router,
            row.case,
            row.namespace,
            row.metric,
            (row.dimensions)(),
            1,
        )
        .await;
        for period in PERIODS_SECS {
            let held = windows(
                &router,
                row.case,
                row.namespace,
                row.metric,
                (row.dimensions)(),
                period,
            )
            .await;
            let closed = closed_at(&held, period, read_at);
            assert!(
                !closed.is_empty(),
                "case {:?} at period {period}: expected closed windows by {read_at}, got {held:?}",
                row.case
            );
            let mut straddling = 0_usize;
            for window in &closed {
                let inside: Vec<Window> = seconds
                    .iter()
                    .copied()
                    .filter(|second| {
                        second.at >= window.at && second.at < window.at + period as f64
                    })
                    .collect();
                let samples: f64 = inside.iter().map(|second| second.samples).sum();
                let total: f64 = inside
                    .iter()
                    .map(|second| second.average * second.samples)
                    .sum();
                assert!(
                    (window.samples - samples).abs() <= SLACK_MS,
                    "case {:?} at period {period}: expected the window at {} to stand for the \
                     {samples} observations its own seconds hold, got {window:?} over {inside:?}",
                    row.case,
                    window.at
                );
                assert!(
                    (window.average * window.samples - total).abs() <= SLACK_MS * window.samples,
                    "case {:?} at period {period}: expected the window at {} to average the \
                     observations its own seconds hold ({}), got {window:?} over {inside:?}",
                    row.case,
                    window.at,
                    total / samples
                );
                // At most ONE window of a grid holds readings of both regimes — the one the single
                // rewrite of the run fell inside — and which one that is follows from the frames'
                // own stamps, so it is recognised by them rather than assumed. What that window
                // must REPORT needs no rule of its own: the assertion above already holds it to
                // the sample-weighted blend of exactly the seconds it folds, which for a window
                // holding both regimes is a value strictly between what its healthy seconds hold
                // and what its degraded ones do. Nothing band-shaped is asserted here, because
                // how far the blend sits off the healthy mean is the RATIO of the two regimes
                // inside the window — which second of the grid the rewrite landed on — a fact
                // about the host's timing rather than about the aggregation.
                let holds_both = inside.iter().any(|second| second.average >= row.degraded.0)
                    && inside.iter().any(|second| second.average <= row.healthy.1);
                if holds_both {
                    straddling += 1;
                }
            }
            assert!(
                straddling <= 1,
                "case {:?} at period {period}: expected at most ONE window to hold both regimes \
                 (the rewritten flag was first read by the frame at {crossed}), got {straddling} \
                 in {closed:?}",
                row.case
            );
        }
    }
}
