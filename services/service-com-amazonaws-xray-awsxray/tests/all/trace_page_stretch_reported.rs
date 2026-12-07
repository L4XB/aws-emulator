// SPDX-License-Identifier: CC0-1.0

//! The stretch of time each page of a `GetTraceSummaries` query reports reading,
//! end to end over the wire (the `Xray` harness in [`super::xray_wire`]).
//!
//! One rule: `ApproximateTime` is "the start time of this page of results"
//! (`smithy_query(query="shape",shape="GetTraceSummariesResult",
//! model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`)
//! — where the stretch of time that page reads its results out of begins, which
//! is its own step of the requested window. A step a whole page-length long is
//! read out of the page-length bucket of the clock it ends in, so the page
//! reports the start of that bucket; a step shorter than that — the step that
//! reaches the requested `StartTime`, and a whole window narrower than a
//! page-length — is read out as the stretch it is, so the page reports where
//! that stretch begins. The member is a function of the requested bounds and the
//! cursor ALONE: one bucket earlier per page while the steps are whole buckets,
//! the same on every page cut out of ONE step, the same whatever the store holds
//! and through whichever `TimeRangeType` the window is applied, and never the
//! clock the response was built at.
//!
//! The rows differ along what the rule generalises over: the width of the window
//! on both sides of one page-length (a second, minutes, a second short of a
//! page-length, exactly one, a second more, several, the widest the read
//! serves), where its bounds sit relative to the clock's own buckets (both on a
//! boundary, start on one, end on one, neither, straddling one), the
//! `TimeRangeType` the window is applied through, and how many traces the window
//! holds (none, three, more than one page carries).
//!
//! The rule itself is written out once, in
//! [`super::trace_summaries_reported_instant::reported_instant`], and imported
//! here: it is written independently of the service, and kept in one place so no
//! two suites drift apart on the arithmetic.

use serde_json::json;

use service_com_amazonaws_xray_awsxray::ops::get_trace_summaries::TRACE_SUMMARIES_PAGE_SIZE;

use super::trace_summaries_reported_instant::{reported_instant, step_of};
use super::xray_wire::{close, root_document, summaries_body, trace_id, Answer, Xray, ALIGNED, HOUR};

/// The `ApproximateTime` of one answer.
fn reported_at(answer: &Answer) -> Option<f64> {
    answer.get("ApproximateTime").as_f64()
}

/// One window the rule is read over: its bounds as offsets from the hour
/// boundary [`ALIGNED`], and how many pages a query over it is served in.
struct Row {
    label: &'static str,
    start: f64,
    end: f64,
    pages: usize,
}

/// Windows spanning both branches of the rule and every placement of a bound on
/// the clock's own buckets. `pages` counts the steps the window is cut into,
/// which is what decides how many pages an empty store answers it in.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "a second, both bounds inside one bucket",
            start: 900.0,
            end: 901.0,
            pages: 1,
        },
        Row {
            label: "ten minutes straddling a boundary",
            start: -300.0,
            end: 300.0,
            pages: 1,
        },
        Row {
            label: "a second short of one page-length, starting on a boundary",
            start: 0.0,
            end: HOUR - 1.0,
            pages: 1,
        },
        Row {
            label: "exactly one page-length, both bounds on a boundary",
            start: 0.0,
            end: HOUR,
            pages: 1,
        },
        Row {
            label: "exactly one page-length, neither bound on a boundary",
            start: 1_500.0,
            end: 1_500.0 + HOUR,
            pages: 1,
        },
        Row {
            label: "a second more than one page-length, starting on a boundary",
            start: 0.0,
            end: HOUR + 1.0,
            pages: 2,
        },
        Row {
            label: "two page-lengths and a half, ending on a boundary",
            start: -2.5 * HOUR,
            end: 0.0,
            pages: 3,
        },
        Row {
            label: "four page-lengths, neither bound on a boundary",
            start: 2_700.0,
            end: 2_700.0 + 4.0 * HOUR,
            pages: 4,
        },
        Row {
            label: "the widest window the read serves",
            start: -24.0 * HOUR,
            end: 0.0,
            pages: 24,
        },
    ]
}

#[tokio::test]
async fn each_page_reports_the_stretch_of_the_window_it_reads() {
    for row in rows() {
        let xray = Xray::new();
        let (label, start, end) = (row.label, ALIGNED + row.start, ALIGNED + row.end);

        let pages = xray
            .trace_summary_pages(&summaries_body(start, end, None))
            .await;
        assert_eq!(
            pages.len(),
            row.pages,
            "case {label:?}: the window must be served in {} pages, got {pages:?}",
            row.pages
        );
        let mut previous: Option<f64> = None;
        for (index, page) in pages.iter().enumerate() {
            let at = reported_at(page);
            let expected = reported_instant(start, end, index);
            assert!(
                at.is_some_and(|at| close(at, expected)),
                "case {label:?}: page {index} must report {expected}, got {at:?}"
            );
            assert!(
                at.is_some_and(|at| at >= start && at < end),
                "case {label:?}: page {index} must report an instant inside [{start}, {end}), \
                 got {at:?}"
            );
            // Which branch this page falls in, asserted on the answered value:
            // a whole-bucket step reports a boundary of the clock, a shorter
            // stretch where it begins.
            let (step_start, step_end) = step_of(start, end, index);
            if step_end - step_start < HOUR {
                assert!(
                    at.is_some_and(|at| close(at, step_start)),
                    "case {label:?}: page {index} reads a stretch shorter than one page-length, \
                     so it must report {step_start}, got {at:?}"
                );
            } else {
                assert!(
                    at.is_some_and(|at| close(at % HOUR, 0.0)),
                    "case {label:?}: page {index} reads a whole bucket, so it must report a \
                     bucket boundary of the clock, got {at:?}"
                );
                if let Some(previous) = previous {
                    assert!(
                        at.is_some_and(|at| close(previous - at, HOUR)),
                        "case {label:?}: page {index} must report one bucket before the page \
                         before it ({previous}), got {at:?}"
                    );
                }
            }
            previous = at;
        }
    }
}

#[tokio::test]
async fn the_stretch_read_does_not_move_with_the_store_or_the_range_type() {
    // Three traces a minute apart around a boundary, read over a window a
    // page-length and a half wide that holds them: what a page reports reading
    // is its own step of the window, so it does not change as traces are
    // written, nor with which instant of a trace the window is applied to.
    let xray = Xray::new();
    let start = ALIGNED - HOUR;
    let end = ALIGNED + 0.5 * HOUR;
    let expected = reported_instant(start, end, 0);

    let empty = xray.summaries(start, end, None).await;
    assert_eq!(
        empty.status, 200,
        "the window must be answered over an empty store, got {empty:?}"
    );
    assert!(
        reported_at(&empty).is_some_and(|at| close(at, expected)),
        "an empty store must report {expected}, got {empty:?}"
    );

    for index in 0..3u32 {
        let offset = f64::from(index) * 60.0 - 60.0;
        let document = root_document(
            &format!("{:016x}", index + 1),
            &trace_id(index + 1),
            "svc",
            ALIGNED + offset,
            Some(ALIGNED + offset + 0.5),
        )
        .to_string();
        let put = xray.put_segments(&[document]).await;
        assert_eq!(
            put.status, 200,
            "seeding the trace at {offset} must succeed, got {put:?}"
        );
    }

    for range in ["TraceId", "Event", "Service"] {
        let mut body = summaries_body(start, end, None);
        body["TimeRangeType"] = json!(range);
        let answered = xray.call("/TraceSummaries", &body).await;
        assert_eq!(
            answered.status, 200,
            "case {range:?}: the window must be answered, got {answered:?}"
        );
        assert!(
            reported_at(&answered).is_some_and(|at| close(at, expected)),
            "case {range:?}: the stretch read must stay {expected}, got {answered:?}"
        );
    }
}

#[tokio::test]
async fn the_pages_cut_out_of_one_step_all_report_that_step() {
    // More summaries than one page carries, all inside a window that is exactly
    // one step: the step itself is what pages, and every one of those pages
    // reports the one stretch it reads rather than how far into it the page
    // reached.
    let xray = Xray::new();
    let total = TRACE_SUMMARIES_PAGE_SIZE + 3;
    for index in 0..total {
        let offset = {
            #[allow(clippy::cast_precision_loss)]
            let index = index as f64;
            index + 10.0
        };
        let document = root_document(
            &format!("{:016x}", index + 1),
            &trace_id(u32::try_from(index + 1).expect("the case is small")),
            "svc",
            ALIGNED + offset,
            Some(ALIGNED + offset + 0.5),
        )
        .to_string();
        let put = xray.put_segments(&[document]).await;
        assert_eq!(
            put.status, 200,
            "seeding the trace at {offset} must succeed, got {put:?}"
        );
    }
    let start = ALIGNED;
    let end = ALIGNED + HOUR;
    let expected = reported_instant(start, end, 0);

    let pages = xray
        .trace_summary_pages(&summaries_body(start, end, None))
        .await;
    assert!(
        pages.len() > 1,
        "{total} summaries in one step must take more than one page, got {pages:?}"
    );
    for (index, page) in pages.iter().enumerate() {
        let at = reported_at(page);
        assert!(
            at.is_some_and(|at| close(at, expected)),
            "page {index} must report the one stretch {expected} it was cut from, got {at:?}"
        );
    }
}
