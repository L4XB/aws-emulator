// SPDX-License-Identifier: CC0-1.0

//! `timestamp with time zone`: the INSTANT a value of the type denotes, and the zone a reading
//! of one is printed in.
//!
//! The type holds a point in time and nothing else: "for `timestamp with time zone`, the
//! internally stored value is always in UTC … an input value that has an explicit time zone
//! specified is converted to UTC using the appropriate offset for that time zone", and on output
//! "it is converted … to the current `TimeZone` zone" (PostgreSQL, "Date/Time Types" and "Time
//! Zones"). So the same instant written at any offset is ONE stored value, and what a client
//! reads back is that instant printed in the zone ITS OWN session reads the clock in — which is
//! what makes a value of the type a normalisation rather than a relabelling of the client's own
//! text.
//!
//! Two halves live here, and the three zone-less types beside this one are slices of the first
//! of them ([`super::date_time_types`], which reads every one of the types through it):
//!
//! * [`in_zone`] — the INSTANT a text names, printed in a zone: the reading every form of this
//!   server that holds a value of one of the types shares;
//! * [`as_the_column_reports_it`] — what a column of the type reports to the session reading it,
//!   which is the one place a session's zone decides what a client sees.
//!
//! The reading of a timestamp's own text is [`super::interval`]'s, shared with the interval
//! arithmetic and `EXTRACT` ([`super::extract`]), and the zone arithmetic is the workspace's own
//! ([`::service_common::sql_dialect_time`]) — so no second table of date and time formats lives
//! in this crate.

use rusqlite::types::ValueRef;

use super::super::sql_engine::ServerView;
use super::super::EngineWire;
use super::date_time_types::{declared_type, DateTimeType};

/// The instant `written` names, printed in `printed_in`: the text is read against its own
/// offset, and against `read_in` where it states none.
///
/// Text carrying no offset is a local time of the zone it is read in, which is how PostgreSQL
/// reads one ("if no time zone is stated …, it is assumed to be in the time zone indicated by
/// the system's `TimeZone` parameter"); the offset printed after the value is the one
/// `printed_in` was at THAT instant, so a zone observing daylight saving prints each instant at
/// the offset it really had.
///
/// `None` for text that is no date and time at all, and for an instant the calendar this reads
/// cannot hold.
#[must_use]
pub(super) fn in_zone(written: &str, read_in: &str, printed_in: &str) -> Option<String> {
    use ::service_common::sql_dialect_time::{offset_text, zone_offset_seconds};

    let (at, offset) = super::interval::instant_fields(written)?;
    let fields = at.and_utc().timestamp();
    // The zone the FIELDS are stated in: the text's own offset, or the zone it is read in.
    let stated = match offset.is_empty() {
        true => zone_offset_seconds(read_in, fields as f64),
        false => zone_offset_seconds(&offset, fields as f64),
    };
    let instant = fields - i64::from(stated);
    let printed = zone_offset_seconds(printed_in, instant as f64);
    let local = ::chrono::DateTime::from_timestamp(
        instant + i64::from(printed),
        at.and_utc().timestamp_subsec_nanos(),
    )?
    .naive_utc();
    Some(format!(
        "{}{}",
        super::interval::instant_text_of(&local),
        offset_text(printed)
    ))
}

/// The value a column of a date or time type REPORTS to the session reading it, or `None` for a
/// column this leaves exactly as the engine holds it.
///
/// This is the OUTPUT half of the zone-carrying type: what the column holds is the instant, and
/// an instant is converted to the reading session's own zone when it is read — so two sessions
/// on different zones read one stored value as the same instant printed each one's own way. The
/// zone-less types carry no zone to convert and are reported exactly as they are held, and so is
/// a value the engine holds that is no timestamp at all: a read answers what the column holds
/// and never a refusal of its own.
#[must_use]
pub fn as_the_column_reports_it(
    view: &ServerView,
    declared: &str,
    value: ValueRef<'_>,
) -> Option<String> {
    if view.wire != Some(EngineWire::Postgres)
        || declared_type(declared) != Some(DateTimeType::Timestamptz)
    {
        return None;
    }
    let ValueRef::Text(bytes) = value else {
        return None;
    };
    in_zone(
        String::from_utf8_lossy(bytes).trim(),
        &view.time_zone,
        &view.time_zone,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the instant a text names is read against the offset it carries — or against the
    /// zone it is read in, where it carries none — and printed at the offset the printing zone
    /// was at that instant.
    ///
    /// The rows span what the rule generalises over: the offset the text carries (none, `Z`, a
    /// whole hour, a half hour), the zone it is read in and the zone it is printed in (UTC, a
    /// named zone inside and outside daylight saving, a fixed offset), a fraction of a second, a
    /// date alone, and text that is no timestamp at all.
    #[test]
    fn an_instant_is_read_against_its_own_offset_and_printed_in_the_zone_asked_for() {
        // (case, the text, the zone it is read in, the zone it is printed in, the value)
        let rows: &[(&str, &str, &str, &str, Option<&str>)] = &[
            (
                "an instant written at another offset, printed in UTC",
                "2024-06-01 12:00:00-07",
                "UTC",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same instant written at UTC",
                "2024-06-01 19:00:00+00",
                "UTC",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same instant written with the Z designator",
                "2024-06-01T19:00:00Z",
                "UTC",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same instant written at a half-hour offset",
                "2024-06-02 00:30:00+05:30",
                "UTC",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same instant printed in a named zone under daylight saving",
                "2024-06-01 19:00:00+00",
                "UTC",
                "America/Los_Angeles",
                Some("2024-06-01 12:00:00-07"),
            ),
            (
                "an instant of the same zone's winter, which is an hour further from UTC",
                "2024-01-15 19:00:00+00",
                "UTC",
                "America/Los_Angeles",
                Some("2024-01-15 11:00:00-08"),
            ),
            (
                "the same instant printed at a fixed offset",
                "2024-06-01 19:00:00+00",
                "UTC",
                "+05:30",
                Some("2024-06-02 00:30:00+05:30"),
            ),
            (
                "text with no offset of its own, which is local to the zone it is read in",
                "2024-06-01 12:00:00",
                "America/Los_Angeles",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same text read in UTC",
                "2024-06-01 12:00:00",
                "UTC",
                "UTC",
                Some("2024-06-01 12:00:00+00"),
            ),
            (
                "a fraction of a second, which is kept",
                "2024-06-01 19:00:00.25+00",
                "UTC",
                "UTC",
                Some("2024-06-01 19:00:00.25+00"),
            ),
            (
                "a date alone, which is that day's midnight",
                "2024-06-01",
                "UTC",
                "UTC",
                Some("2024-06-01 00:00:00+00"),
            ),
            ("text that is no timestamp", "not a timestamp", "UTC", "UTC", None),
            ("no text at all", "", "UTC", "UTC", None),
        ];
        for (case, written, read_in, printed_in, expected) in rows {
            let found = in_zone(written, read_in, printed_in);
            assert_eq!(
                found.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: a stored instant is reported in the zone the READING session reads the clock in, and
    /// nothing else is reported by this half at all.
    #[test]
    fn a_stored_instant_is_reported_in_the_reading_sessions_zone() {
        let stored = "2024-06-01 19:00:00+00";
        // (case, the zone the reading session reads in, the value it reports)
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a session in UTC", "UTC", Some("2024-06-01 19:00:00+00")),
            (
                "one on a zone observing daylight saving",
                "America/Los_Angeles",
                Some("2024-06-01 12:00:00-07"),
            ),
            (
                "one at a fixed offset",
                "+05:30",
                Some("2024-06-02 00:30:00+05:30"),
            ),
        ];
        for (case, zone, expected) in rows {
            let view = ServerView {
                wire: Some(EngineWire::Postgres),
                time_zone: (*zone).to_string(),
                ..ServerView::default()
            };
            let found =
                as_the_column_reports_it(&view, "timestamptz", ValueRef::Text(stored.as_bytes()));
            assert_eq!(
                found.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
        // ... and a column with no zone to convert, a value that is no timestamp, and a session
        // on the other wire are each reported exactly as the engine holds them.
        let postgres = ServerView {
            wire: Some(EngineWire::Postgres),
            time_zone: "America/Los_Angeles".to_string(),
            ..ServerView::default()
        };
        for (case, declared, held) in [
            ("a timestamp without a zone", "timestamp", stored),
            ("a date", "date", "2024-06-01"),
            ("a column of no date or time type", "text", stored),
            ("a value that is no timestamp", "timestamptz", "kept"),
        ] {
            let found =
                as_the_column_reports_it(&postgres, declared, ValueRef::Text(held.as_bytes()));
            assert_eq!(
                found, None,
                "case {case:?}: expected the value as it is held, got {found:?}"
            );
        }
        let mysql = ServerView {
            wire: Some(EngineWire::MySql),
            time_zone: "America/Los_Angeles".to_string(),
            ..ServerView::default()
        };
        let found =
            as_the_column_reports_it(&mysql, "timestamptz", ValueRef::Text(stored.as_bytes()));
        assert_eq!(
            found, None,
            "a session on the MySQL wire has none of these types, got {found:?}"
        );
    }
}
