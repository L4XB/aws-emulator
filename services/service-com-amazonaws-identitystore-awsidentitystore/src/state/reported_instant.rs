// SPDX-License-Identifier: CC0-1.0

//! The WIRE FORM of every instant this service reports.
//!
//! A stored record keeps the instant it was written at as a `SystemTime`, which reads at
//! whatever resolution the host clock offers — nanoseconds on most hosts. Every modelled
//! instant this service reports (`CreatedAt`, `UpdatedAt` on a user, a group and a group
//! membership) targets `DateType`, a plain timestamp carrying no `@timestampFormat`
//! (`smithy_query(query="shape",shape="DateType")`), so under this service's `awsJson1_1`
//! protocol each one goes on the wire as an epoch-seconds NUMBER whose fractional part is
//! as wide as the value the serializer was handed.
//!
//! IAM Identity Center publishes those instants at MILLISECOND resolution, so a reported
//! number carries at most three fractional digits whatever the clock that minted it read
//! at. [`as_date_time`] is the one conversion from a stored instant to the modelled value,
//! so every read path — the single-resource describes and the listings alike — reports one
//! and the same form, and a record's two instants compare and round-trip as the published
//! value rather than as the clock's.

use std::time::{SystemTime, UNIX_EPOCH};

/// The instant `at`, as the modelled `DateType` a read reports: epoch time TRUNCATED to
/// whole milliseconds.
///
/// Truncated rather than rounded, so the reported instant never sits ahead of the one the
/// record was written at: a read is a report of something that has already happened. An
/// instant before the epoch, which no record this service mints carries, reports the epoch
/// itself rather than a negative instant.
pub fn as_date_time(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let millis = at
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    ::aws_smithy_types::DateTime::from_millis(millis)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ::aws_smithy_types::date_time::Format;

    use super::*;

    /// The most fractional-second digits a reported instant may carry: the resolution the
    /// instants are published at, as a reader of the response body sees it.
    const MAX_FRACTIONAL_DIGITS: usize = 3;

    /// Nanoseconds in one millisecond, so a sub-millisecond remainder is a value that
    /// resolution does not carry.
    const NANOS_PER_MILLISECOND: u32 = 1_000_000;

    /// `SystemTime` for `seconds` since the epoch plus `nanos` nanoseconds.
    fn at(seconds: u64, nanos: u32) -> SystemTime {
        UNIX_EPOCH + Duration::new(seconds, nanos)
    }

    /// The rows span what the conversion generalises over — the INSTANT's sub-second part:
    /// none at all, whole milliseconds, every sub-millisecond resolution a host clock
    /// reads at (microseconds, nanoseconds), the last nanosecond before the next second,
    /// and instants at the epoch, just past it and far past the 32-bit epoch. Each row
    /// names the epoch milliseconds the report must carry.
    fn rows() -> Vec<(&'static str, SystemTime, i64)> {
        vec![
            ("the epoch itself", at(0, 0), 0),
            ("whole seconds", at(1_700_000_000, 0), 1_700_000_000_000),
            (
                "whole milliseconds",
                at(1_700_000_000, 250_000_000),
                1_700_000_000_250,
            ),
            (
                "microsecond resolution",
                at(1_762_000_000, 123_456_000),
                1_762_000_000_123,
            ),
            (
                "nanosecond resolution",
                at(1_798_716_936, 246_547_500),
                1_798_716_936_246,
            ),
            (
                "the last nanosecond of a second",
                at(1_709_164_800, 999_999_999),
                1_709_164_800_999,
            ),
            ("one nanosecond past the epoch", at(0, 1), 0),
            (
                "past the 32-bit epoch",
                at(2_200_000_000, 875_000_001),
                2_200_000_000_875,
            ),
        ]
    }

    #[test]
    fn a_reported_instant_is_the_stored_one_truncated_to_whole_milliseconds() {
        for (case, stored, want_millis) in rows() {
            let reported = as_date_time(stored);
            let reported_millis = reported.to_millis().expect("an instant inside the range");
            assert_eq!(
                reported_millis, want_millis,
                "case {case:?}: expected {want_millis} epoch milliseconds, got {reported:?}"
            );
            assert_eq!(
                reported.subsec_nanos() % NANOS_PER_MILLISECOND,
                0,
                "case {case:?}: expected no sub-millisecond part, got {} nanoseconds",
                reported.subsec_nanos()
            );
            // Truncated, never rounded: the report never sits ahead of the stored instant.
            let stored_millis = i64::try_from(
                stored
                    .duration_since(UNIX_EPOCH)
                    .expect("an instant at or after the epoch")
                    .as_millis(),
            )
            .expect("whole milliseconds of a stored instant");
            assert!(
                reported_millis <= stored_millis,
                "case {case:?}: expected a report at or before the stored instant \
                 ({stored_millis} ms), got {reported_millis} ms"
            );
        }
    }

    /// The epoch-seconds NUMBER the protocol renders such an instant as carries at most
    /// three fractional digits.
    #[test]
    fn a_reported_instant_renders_at_most_three_fractional_digits() {
        for (case, stored, _) in rows() {
            let reported = as_date_time(stored);
            let rendered = reported
                .fmt(Format::EpochSeconds)
                .expect("an instant renders as epoch seconds");
            let digits = rendered
                .split_once('.')
                .map_or(0, |(_, fraction)| fraction.len());
            assert!(
                digits <= MAX_FRACTIONAL_DIGITS,
                "case {case:?}: expected at most {MAX_FRACTIONAL_DIGITS} fractional digits, \
                 got {digits} in {rendered:?}"
            );
        }
    }
}
