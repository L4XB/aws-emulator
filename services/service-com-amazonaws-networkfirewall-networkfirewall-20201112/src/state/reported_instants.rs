// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is carried at.
//!
//! Every timestamp member of this API targets a plain `timestamp` with no
//! `@timestampFormat` override: `FirewallPolicyResponse$LastModifiedTime`,
//! `FirewallPolicyV2Response$LastModifiedTime` and
//! `RuleGroupResponse$LastModifiedTime` all target
//! `com.amazonaws.networkfirewall#LastUpdateTime`
//! (`smithy_query(query="shape",shape="LastUpdateTime")`), and
//! `FlowOperationMetadata$FlowRequestTimestamp` its own `timestamp` — so the
//! `awsJson1_0` protocol this service speaks carries one in the body as a JSON
//! number of SECONDS since the epoch whose fractional part would be the
//! sub-second remainder. Network Firewall states the instant a resource was last
//! changed, or a command accepted, to the WHOLE SECOND: that number carries no
//! fractional part.
//!
//! The host clock a record is stamped from reads far finer than that (a
//! `SystemTime` on Linux carries nanoseconds), so the remainder has to be dropped
//! somewhere, or the number on the wire carries digits no reader of this API ever
//! sees: a client that round-trips the value through a second-resolution type,
//! compares two responses, or checksums a response body against the real
//! service's diverges here.
//!
//! [`as_date_time`] is where it is dropped — the ONE conversion every projection
//! of a stored instant in this crate goes through, so no member, no read path and
//! no generation of the firewall-policy surface reports a finer resolution than
//! another.

use std::time::SystemTime;

/// Render a stored `SystemTime` as the modelled timestamp type, at the
/// whole-second resolution this service reports its instants at.
///
/// The sub-second remainder is dropped towards the epoch — reduced, never
/// rounded up — so a reported instant never runs ahead of the clock that stamped
/// it, and the epoch-seconds number it is serialized as carries no fractional
/// digits.
#[must_use]
pub fn as_date_time(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    ::aws_smithy_types::DateTime::from_secs(
        i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX),
    )
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::as_date_time;

    /// How many fractional digits the rendered number `rendered` carries.
    fn fractional_digits(rendered: &str) -> usize {
        rendered
            .split_once('.')
            .map_or(0, |(_whole, fraction)| fraction.len())
    }

    /// RULE: a reported instant keeps the whole second it falls in and drops
    /// every finer digit.
    ///
    /// The rows differ along the sub-second remainder the clock handed over —
    /// none, a millisecond remainder, a microsecond remainder, a nanosecond
    /// remainder and the largest remainder a second holds — which is what the
    /// rule generalises over.
    #[test]
    fn a_reported_instant_is_truncated_to_the_second_it_falls_in() {
        let rows: [(&str, Duration); 5] = [
            ("an instant on the second", Duration::from_secs(1_700_000_000)),
            (
                "a millisecond remainder",
                Duration::from_secs(1_700_000_000) + Duration::from_millis(12),
            ),
            (
                "a microsecond remainder",
                Duration::from_secs(1_700_000_000) + Duration::from_micros(12_345),
            ),
            (
                "a nanosecond remainder",
                Duration::from_secs(1_700_000_000) + Duration::from_nanos(12_345_678),
            ),
            (
                "the largest remainder a second holds",
                Duration::from_secs(1_700_000_000) + Duration::from_nanos(999_999_999),
            ),
        ];

        for (case, since_epoch) in rows {
            let reported = as_date_time(UNIX_EPOCH + since_epoch);
            assert_eq!(
                reported.secs(),
                1_700_000_000,
                "case {case:?}: expected the whole second the instant falls in, got {reported:?}"
            );
            assert_eq!(
                reported.subsec_nanos(),
                0,
                "case {case:?}: expected no sub-second remainder, got {}",
                reported.subsec_nanos()
            );
        }
    }

    /// RULE: the epoch-seconds number a reported instant is serialized as
    /// carries no fractional digits, whatever remainder the clock it came from
    /// read.
    ///
    /// The rows differ along where the instant comes from: the epoch itself, an
    /// instant before the epoch (which no clock of this service reads, and which
    /// still has to render as a number), a fixed instant carrying a nanosecond
    /// remainder, and the host clock this service actually stamps its records
    /// from.
    #[test]
    fn a_reported_instant_serializes_with_no_fractional_digits() {
        let rows: [(&str, SystemTime); 4] = [
            ("the epoch", UNIX_EPOCH),
            (
                "an instant before the epoch",
                UNIX_EPOCH - Duration::from_nanos(1_500_000_000),
            ),
            (
                "a fixed instant with a nanosecond remainder",
                UNIX_EPOCH + Duration::from_nanos(1_796_818_369_012_344_100),
            ),
            ("the host clock", SystemTime::now()),
        ];

        for (case, at) in rows {
            let rendered = format!("{}", as_date_time(at).as_secs_f64());
            assert_eq!(
                fractional_digits(&rendered),
                0,
                "case {case:?}: expected whole epoch seconds, got {rendered}"
            );
        }
    }
}
