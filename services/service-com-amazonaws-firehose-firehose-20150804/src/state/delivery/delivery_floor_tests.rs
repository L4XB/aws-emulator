// SPDX-License-Identifier: CC0-1.0

//! WHEN a buffer comes due for one destination once the span this emulator holds every buffer
//! for at the least is out of the way: the rule [`DeliveryFloor`] carries, read off
//! [`destination_due_with`] with no stream and no destination to deliver to.
//!
//! The span itself is [`super::window_tests`]' subject — this module is only about what it
//! decides for the two callers, the put and a later request of its own.

use std::time::{Duration, SystemTime};

use super::{
    destination_due_with, BufferingHints, DeliveryFloor, BYTES_PER_MIB,
    FULL_BUFFER_DELIVERY_SPAN, UNSTATED_BUFFER_DELIVERY_SPAN,
};

/// RULE: the span this emulator holds every buffer for at the least is there so a delivery is
/// never owed before the put that fed it has been ANSWERED, so it decides the due instant of a
/// buffer NOTHING ELSE is holding — a destination that asked for no window of its own
/// (`IntervalInSeconds` 0, the minimum of that member's published range) and one whose buffer
/// has reached its `SizeInMBs` — and nothing else: for the put and its pump such a buffer is due
/// that span after it opened, while for a request of its own (a read of the destination, served
/// after the put was answered) it is due at once. A window the CONFIGURATION asked for is not
/// that span and is untouched by which caller asks: the same instant either way.
#[test]
fn the_floor_decides_only_a_buffer_nothing_else_is_holding() {
    // The instant the buffer opened, and the anchor of its stream's flush cadence: both fixed,
    // so each row's expectation is an instant and not a span of the test's own run.
    let anchor = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let opened_at = anchor + Duration::from_secs(10);
    // What `SizeInMBs` 1 is reached by, which is the other condition that leaves the floor as
    // the only thing holding a buffer.
    let full = BYTES_PER_MIB;

    // (case, the hints as `(SizeInMBs, IntervalInSeconds)` with `None` for no hints at all, the
    // bytes the buffer holds, whether the floor is what holds it). The rows span what the rule
    // generalises over: the shortest interval the member admits, a buffer at its size threshold
    // under an interval of minutes, a configuration stating no buffering at all, and configured
    // intervals of a second and of the longest the member admits
    // (`smithy_query(query="shape", shape="BufferingHints,SizeInMBs,IntervalInSeconds")` gives
    // the ranges 1..128 and 0..900).
    type Hints = Option<(i32, i32)>;
    let rows: Vec<(&str, Hints, usize, bool)> = vec![
        ("the shortest interval the member admits", Some((1, 0)), 1, true),
        (
            "the same interval under the largest size the member admits",
            Some((128, 0)),
            1,
            true,
        ),
        (
            "a buffer at the size it asked to be flushed at, inside an interval of minutes",
            Some((1, 900)),
            full,
            true,
        ),
        (
            "a buffer past that size, inside the same interval",
            Some((1, 900)),
            full + 1,
            true,
        ),
        ("no hints at all", None, 1, false),
        ("an interval of one second", Some((128, 1)), 1, false),
        (
            "the longest interval the member admits",
            Some((1, 900)),
            1,
            false,
        ),
    ];

    for (case, stated, buffered, floor_decides) in rows {
        let hints = stated.map(|(size_in_m_bs, interval_in_seconds)| BufferingHints {
            size_in_m_bs: Some(size_in_m_bs),
            interval_in_seconds: Some(interval_in_seconds),
        });
        let for_the_put = destination_due_with(
            anchor,
            opened_at,
            hints.as_ref(),
            buffered,
            None,
            DeliveryFloor::HeldForThePut,
        );
        let for_a_later_request = destination_due_with(
            anchor,
            opened_at,
            hints.as_ref(),
            buffered,
            None,
            DeliveryFloor::SpentByALaterRequest,
        );
        if floor_decides {
            assert_eq!(
                for_the_put,
                opened_at + FULL_BUFFER_DELIVERY_SPAN,
                "case {case:?}: the put holds such a buffer for the span this emulator holds \
                 every buffer for, got {for_the_put:?}"
            );
            assert_eq!(
                for_a_later_request, opened_at,
                "case {case:?}: a later request is owed such a buffer at once, got \
                 {for_a_later_request:?}"
            );
        } else {
            assert_eq!(
                for_a_later_request, for_the_put,
                "case {case:?}: a window the configuration asked for is the same instant \
                 whoever asks, got {for_a_later_request:?} against {for_the_put:?}"
            );
            assert!(
                for_the_put >= opened_at + FULL_BUFFER_DELIVERY_SPAN,
                "case {case:?}: no buffer is due inside the span this emulator holds every \
                 buffer for, got {for_the_put:?}"
            );
        }
    }

    // And the window a configuration states nothing at all for is the one the SERVICE applies,
    // counted from the instant the buffer opened, whichever caller asks: the floor is not what
    // holds such a buffer, so spending it changes nothing about when it is written.
    let unstated = destination_due_with(
        anchor,
        opened_at,
        None,
        1,
        None,
        DeliveryFloor::SpentByALaterRequest,
    );
    assert_eq!(
        unstated,
        opened_at + UNSTATED_BUFFER_DELIVERY_SPAN,
        "case \"no hints at all, asked for by a later request\": expected the window the service \
         applies, got {unstated:?}"
    );
}
