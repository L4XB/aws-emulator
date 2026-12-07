// SPDX-License-Identifier: CC0-1.0

//! The instant `GetTraceSummaries` labels a page with, read against the window
//! the request named, end to end over the wire (the `Xray` harness in
//! [`super::xray_wire`]).
//!
//! One rule: `ApproximateTime` is "the start time of this page of results"
//! (`smithy_query(query="shape",shape="GetTraceSummariesResult",
//! model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`)
//! — where the stretch of time THAT PAGE reads its results out of begins, which
//! is its own step of the requested window. A step a whole page-length long is
//! read out of the page-length bucket of the clock it ends in, so it is labelled
//! by the start of that bucket; a step shorter than that — the step that reaches
//! the requested `StartTime`, and a whole window narrower than a page-length —
//! is read out as the stretch it is, so it is labelled by where that stretch
//! begins. Either way the label lies inside the window asked about and follows
//! from the requested bounds alone, never from the clock the answer was built
//! at. The rule itself is written out once, in
//! [`super::trace_summaries_reported_instant::reported_instant`], and imported
//! here, so the two suites cannot drift apart on the arithmetic.
//!
//! The rows differ along what the rule generalises over: the WIDTH of the window
//! (a minute, ten minutes, part of an hour, exactly one page-length, an hour and
//! a half, two page-lengths) and how it sits relative to the absolute hour grid
//! (a boundary inside it, a boundary just past its end, wholly inside one hour,
//! starting on a boundary, ending on one), and whether the window holds a stored
//! trace at all. Which branch of the rule each PAGE falls in is asserted on the
//! answered value: a stretch shorter than a page-length is NOT snapped to a
//! boundary it straddles, and a whole-bucket step IS read off that grid.

use super::trace_summaries_reported_instant::{bucket_start, reported_instant, step_of};
use super::xray_wire::{
    array, close, root_document, summaries_body, trace_id, Xray, ALIGNED, HOUR,
};

/// One requested window, and what the rule says each page of a query over it is
/// labelled with.
struct Case {
    label: &'static str,
    /// The window's bounds, as offsets from the hour boundary [`ALIGNED`].
    start: f64,
    end: f64,
    /// Whether a trace is stored inside the window.
    seeded: bool,
}

/// The windows every row below asks about: each is minutes to hours wide and
/// placed so that which branch of the rule each of its pages falls in, and
/// whether that branch reads the clock grid, is visible in the row itself.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a minute straddling an hour boundary",
            start: -30.0,
            end: 30.0,
            seeded: true,
        },
        Case {
            label: "ten minutes ending just before an hour boundary",
            start: -601.0,
            end: -1.0,
            seeded: true,
        },
        Case {
            label: "ten minutes beginning just after an hour boundary",
            start: 1.0,
            end: 601.0,
            seeded: true,
        },
        Case {
            label: "part of an hour, holding no trace",
            start: 1_234.0,
            end: 2_345.0,
            seeded: false,
        },
        Case {
            label: "a window starting exactly on an hour boundary",
            start: 0.0,
            end: 900.0,
            seeded: true,
        },
        Case {
            label: "exactly one page-length, off the grid by ten minutes",
            start: 600.0,
            end: 600.0 + HOUR,
            seeded: true,
        },
        Case {
            label: "an hour and a half, ending exactly on an hour boundary",
            start: -1.5 * HOUR,
            end: 0.0,
            seeded: true,
        },
        Case {
            label: "two page-lengths, off the grid by ten minutes",
            start: 600.0,
            end: 600.0 + 2.0 * HOUR,
            seeded: true,
        },
    ]
}

#[tokio::test]
async fn a_page_is_labelled_with_the_start_of_the_stretch_it_reads() {
    for case in cases() {
        let xray = Xray::new();
        let label = case.label;
        let start = ALIGNED + case.start;
        let end = ALIGNED + case.end;
        if case.seeded {
            let id = trace_id(11);
            let at = (start + end) / 2.0;
            let put = xray
                .put_segments(&[root_document(
                    "00000000000000b1",
                    &id,
                    "svc",
                    at,
                    Some(at + 0.25),
                )
                .to_string()])
                .await;
            assert_eq!(
                put.status, 200,
                "case {label:?}: seeding the trace must succeed, got {put:?}"
            );
        }

        let pages = xray
            .trace_summary_pages(&summaries_body(start, end, None))
            .await;
        for (index, page) in pages.iter().enumerate() {
            let at = page
                .get("ApproximateTime")
                .as_f64()
                .unwrap_or_else(|| panic!("case {label:?}: page {index} reports an instant"));
            let expected = reported_instant(start, end, index);
            assert!(
                close(at, expected),
                "case {label:?}: page {index} must be labelled {expected} (the start of the \
                 stretch it reads), got {at}"
            );
            assert!(
                at >= start && at <= end,
                "case {label:?}: page {index} must be labelled inside [{start}, {end}], got {at}"
            );
            // WHICH branch of the rule this page falls in, asserted on the
            // answered value: a step shorter than one page-length reports where
            // its own stretch begins, which the grid boundary it straddles is
            // not unless the request named that instant too; a whole-bucket
            // step reports the boundary its own end falls past.
            let (step_start, step_end) = step_of(start, end, index);
            let bucket = bucket_start(step_end);
            if step_end - step_start < HOUR {
                assert!(
                    close(at, step_start) && (!close(at, bucket) || close(step_start, bucket)),
                    "case {label:?}: page {index} must be labelled by the start {step_start} of \
                     the stretch it reads, not by the bucket {bucket}, got {at}"
                );
            } else {
                assert!(
                    close(at, bucket) && close(at % HOUR, 0.0),
                    "case {label:?}: page {index} must be labelled by the bucket {bucket} its \
                     step ends in, got {at}"
                );
            }
        }

        // The traces the window holds are still served, so labelling the answer
        // moved nothing off its page.
        let served: usize = pages
            .iter()
            .map(|page| array(&page.body, "TraceSummaries").len())
            .sum();
        assert_eq!(
            served,
            usize::from(case.seeded),
            "case {label:?}: the window must still serve its own traces, got {pages:?}"
        );
    }
}
