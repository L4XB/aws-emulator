// SPDX-License-Identifier: CC0-1.0

//! The PRECISION every instant this service reports is kept to, and the one
//! conversion that turns a stored instant into a wire timestamp.
//!
//! WHAT THE SERVICE REPORTS. This API reports an instant to at most MILLISECOND
//! precision — three fractional digits of a second — whichever wire form the member
//! takes. A member targeting the prelude `smithy.api#Timestamp` carries no
//! `@timestampFormat`, so `restJson1` renders it in the protocol's default form, an
//! epoch-seconds NUMBER; a member targeting this service's `DateTimestamp` carries
//! `@timestampFormat("date-time")`, so it renders as an RFC 3339 string (see
//! `crate::ops::types::date_time_wire`). Both renderings write out every fractional
//! digit the value holds, trimming trailing zeros only, so the precision of what
//! reaches the wire is the precision of the value handed to the encoder.
//!
//! WHY THE CONVERSION TRUNCATES. A record keeps the instant it was written at as a
//! [`SystemTime`] read off this host's clock, which resolves to NANOSECONDS. Handed
//! to the encoder as-is, such an instant goes onto the wire with six or seven
//! fractional digits — a value this API never emits, which a client that round-trips
//! the number, hashes it, or parses it into a millisecond-precision date type cannot
//! hold without changing it. So the sub-millisecond remainder is dropped HERE, at the
//! one place a stored instant becomes a wire timestamp, rather than per operation:
//! every timestamp member of every response of this service is encoded from the value
//! this module hands back, so one rule covers all of them.
//!
//! Truncation and not rounding: the instant a timestamp names never moves FORWARD, so
//! a reported `createdAt` still precedes everything that happened after the write it
//! belongs to.
//!
//! The stored [`SystemTime`] keeps its full resolution: it is what the clock-owed
//! transitions are compared against, and rounding the store would blunt those
//! comparisons for no gain.

use std::time::SystemTime;

use ::aws_smithy_types::DateTime;

/// A stored instant as the wire timestamp its member renders: the same instant, with
/// its sub-millisecond remainder dropped (see the module note).
///
/// Counted in whole milliseconds rather than through a seconds-since-the-epoch FLOAT:
/// an `f64` holds about sixteen significant digits, so a present-day instant resolves
/// to a few hundred nanoseconds in that form and a value a fraction below a
/// millisecond boundary would come back one millisecond EARLIER than it was written.
pub fn timestamp(at: SystemTime) -> DateTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    // `as_millis` truncates, which is the quantisation the module note calls for.
    DateTime::from_millis(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ::aws_smithy_types::date_time::Format;

    use super::*;

    /// A second whose instants are well inside the range both wire forms render.
    const BASE_SECS: u64 = 1_700_000_000;

    /// Nanoseconds in one millisecond, the quantum a reported instant is kept to.
    const NANOS_PER_MILLI: u32 = 1_000_000;

    /// The fractional-second digits a rendering carries: the digits that follow the
    /// decimal point, in an epoch-seconds number and in the seconds field of an
    /// RFC 3339 date-time alike (the latter's zone designator ends them).
    fn fractional_digits(rendered: &str) -> usize {
        rendered
            .split_once('.')
            .map(|(_, tail)| tail.chars().take_while(|c| c.is_ascii_digit()).count())
            .unwrap_or_default()
    }

    /// Every instant this service reports is rendered at millisecond precision, in
    /// both of the wire forms its members take.
    ///
    /// The rows span the sub-second remainder a host's clock can hand over: none at
    /// all, a remainder below one millisecond (which rounds to nothing), the largest
    /// such remainder, exactly one millisecond, a remainder with digits in every
    /// decimal place, one just under a whole millisecond boundary, and the largest a
    /// nanosecond clock can produce.
    #[test]
    fn a_reported_instant_carries_at_most_three_fractional_digits() {
        let rows: [(&str, u32); 7] = [
            ("a whole second", 0),
            ("one nanosecond", 1),
            ("just under one millisecond", 999_999),
            ("exactly one millisecond", 1_000_000),
            ("digits in every decimal place", 123_456_789),
            ("just under a millisecond boundary", 499_999_999),
            ("the largest remainder a nanosecond clock gives", 999_999_999),
        ];

        for (case, nanos) in rows {
            let at = SystemTime::UNIX_EPOCH + Duration::new(BASE_SECS, nanos);
            let reported = timestamp(at);

            assert_eq!(
                reported.subsec_nanos() % NANOS_PER_MILLI,
                0,
                "case {case:?}: expected a reported instant to hold whole milliseconds, got \
                 {} subsecond nanoseconds",
                reported.subsec_nanos()
            );
            assert_eq!(
                reported.secs(),
                i64::try_from(BASE_SECS).expect("a representable second"),
                "case {case:?}: expected the whole second to survive, got {}",
                reported.secs()
            );
            assert_eq!(
                reported.subsec_nanos(),
                nanos / NANOS_PER_MILLI * NANOS_PER_MILLI,
                "case {case:?}: expected the remainder truncated and never rounded up, got {}",
                reported.subsec_nanos()
            );

            for format in [Format::EpochSeconds, Format::DateTime] {
                let rendered = reported
                    .fmt(format)
                    .unwrap_or_else(|error| panic!("case {case:?}: {format:?} renders ({error})"));
                assert!(
                    fractional_digits(&rendered) <= 3,
                    "case {case:?}: expected at most three fractional digits in the {format:?} \
                     form, got {rendered:?}"
                );
            }
        }
    }
}
