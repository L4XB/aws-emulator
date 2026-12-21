// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is written at.
//!
//! This service's timestamp shapes — `com.amazonaws.polly#DateTime`, the target of
//! `SynthesisTask$CreationTime` and `Voice$CreationTime`, and
//! `com.amazonaws.polly#LastModified`, the target of `LexiconAttributes$LastModified` —
//! carry no `@timestampFormat`, so restJson1 writes each of them as an epoch-seconds
//! NUMBER: whole seconds and a fractional part. The model says nothing about the
//! resolution of that fraction; the service's own answers do. Amazon Polly reports an
//! instant to the MILLISECOND and no finer — its published lexicon attributes read
//! `"LastModified": 1478542980.651` — so the finer remainder of whatever clock an instant
//! was read off is no part of the value a client receives.
//!
//! A host clock reads microseconds or nanoseconds, so the cut is made HERE, at the one
//! boundary where a stored instant becomes a reported timestamp, rather than at each
//! projection's own call site: no two members of this service can then go on the wire at
//! two different resolutions.
//!
//! Only the REPORTED value is cut. The stores keep every instant exactly as the clock
//! gave it (`SystemTime` throughout [`crate::state`]), because the spans this service
//! measures against them — a task's retention window, the total order a task listing pages
//! in, the instant a status transition falls due — are owed at that finer precision.

use std::time::SystemTime;

/// `at` as the timestamp a response reports it as: the instant cut down to the whole
/// millisecond it falls in.
///
/// Cut towards the past, never up, so a reported timestamp never names an instant that has
/// not happened yet, and monotonic: of two instants the later one is never reported
/// earlier, so the ORDER of a record's own instants survives the projection.
///
/// An instant so far from the epoch that its milliseconds do not fit the wire's own
/// integer is reported at the furthest value that does, rather than wrapping onto an
/// unrelated instant.
#[must_use]
pub fn reported_instant(at: SystemTime) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_millis(epoch_millis(at))
}

/// `at` in whole milliseconds since the epoch, negative for an instant before it.
///
/// Private to this module: what the rest of the crate reports is the wire timestamp
/// ([`reported_instant`]), and every record keeps the instant its clock gave it.
fn epoch_millis(at: SystemTime) -> i64 {
    match at.duration_since(SystemTime::UNIX_EPOCH) {
        // Past the epoch: drop the part of the elapsed span finer than a millisecond.
        Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
        // Before it, which only a clock set before 1970 reads: the cut is still towards
        // the past, so a sub-millisecond remainder counts as a whole millisecond BACK.
        Err(before) => {
            let since = before.duration();
            let millis = match since.subsec_nanos() % 1_000_000 {
                0 => since.as_millis(),
                _ => since.as_millis().saturating_add(1),
            };
            i64::try_from(millis).map_or(i64::MIN, |millis| -millis)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// The instant `seconds` and `nanos` past the epoch.
    fn at(seconds: u64, nanos: u32) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::new(seconds, nanos)
    }

    /// The whole milliseconds `reported` names.
    fn reported_millis(reported: &::aws_smithy_types::DateTime) -> i64 {
        reported.secs() * 1_000 + i64::from(reported.subsec_nanos()) / 1_000_000
    }

    /// RULE: a reported instant carries nothing finer than a millisecond, and names the
    /// millisecond the stored instant falls in.
    ///
    /// The rows span what the rule generalises over: the epoch itself, an instant already
    /// on a millisecond boundary, remainders at either end of a millisecond, the
    /// microsecond tail a host clock reads, and an instant before the epoch.
    #[test]
    fn a_reported_instant_is_a_whole_number_of_milliseconds() {
        let rows: &[(&str, SystemTime, i64)] = &[
            ("the epoch", SystemTime::UNIX_EPOCH, 0),
            ("a whole second", at(1_700_000_000, 0), 1_700_000_000_000),
            (
                "a whole millisecond",
                at(1_700_000_000, 651_000_000),
                1_700_000_000_651,
            ),
            (
                "one nanosecond past a millisecond",
                at(1_700_000_000, 651_000_001),
                1_700_000_000_651,
            ),
            (
                "one nanosecond short of the next millisecond",
                at(1_700_000_000, 651_999_999),
                1_700_000_000_651,
            ),
            (
                "the host clock's microsecond tail",
                at(1_797_466_160, 274_051_000),
                1_797_466_160_274,
            ),
            (
                "an instant before the epoch",
                SystemTime::UNIX_EPOCH - Duration::new(2, 500_500_000),
                -2_501,
            ),
        ];
        for (case, instant, expected_millis) in rows {
            let reported = reported_instant(*instant);
            assert_eq!(
                reported.subsec_nanos() % 1_000_000,
                0,
                "case {case:?}: a reported instant carries nothing finer than a \
                 millisecond, got {reported:?}"
            );
            assert_eq!(
                reported_millis(&reported),
                *expected_millis,
                "case {case:?}: expected {expected_millis} epoch milliseconds, got \
                 {reported:?}"
            );
        }
    }

    /// RULE: the projection never moves an instant forward, and never reports the later of
    /// two instants before the earlier one.
    #[test]
    fn the_projection_is_monotonic_and_never_names_a_future_instant() {
        let base = at(1_700_000_000, 123_456_789);
        let spans: &[(&str, Duration)] = &[
            ("no span at all", Duration::ZERO),
            ("one nanosecond", Duration::from_nanos(1)),
            ("one microsecond", Duration::from_micros(1)),
            ("one millisecond", Duration::from_millis(1)),
            ("half a second", Duration::from_millis(500)),
            ("a task's span", Duration::from_secs(3)),
            ("an hour", Duration::from_secs(3_600)),
        ];
        for (case, span) in spans {
            let later = base + *span;
            let reported = reported_instant(later);
            let named = SystemTime::UNIX_EPOCH
                + Duration::from_millis(u64::try_from(epoch_millis(later)).unwrap_or_default());
            assert!(
                named <= later,
                "case {case:?}: expected the reported instant not to follow {later:?}, got \
                 {named:?}"
            );
            assert!(
                reported_millis(&reported) >= reported_millis(&reported_instant(base)),
                "case {case:?}: expected the later instant not to be reported before {:?}, \
                 got {reported:?}",
                reported_instant(base)
            );
        }
    }
}
