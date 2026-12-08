// SPDX-License-Identifier: CC0-1.0

//! The PostgreSQL DATE AND TIME TYPES this data plane serves: a value of one of them is the
//! point in time its text DENOTES, held and reported as a value of that type rather than as
//! the text a client happened to write it in.
//!
//! `timestamp with time zone` holds an INSTANT: "for `timestamp with time zone`, the internally
//! stored value is always in UTC … an input value that has an explicit time zone specified is
//! converted to UTC using the appropriate offset for that time zone", and on output "it is
//! converted … to the current `TimeZone` zone" (PostgreSQL, "Date/Time Types" and "Time
//! Zones"). So the same instant written at any offset is one stored value, and what a client
//! reads back is that instant printed in the zone ITS OWN session reads the clock in.
//!
//! The three zone-less types hold the FIELDS they name and nothing more — a `date` has no time
//! of day and no offset, a `time` no date, a `timestamp` no zone — so a value read as one of
//! them answers the fields of the type it names out of the text it was given.
//!
//! The embedded engine has none of those types: a value handed to it for one of them is text,
//! and text is what it would hand back — offset, separator and all, exactly as the client wrote
//! it. So the reading lives here, in every half of a value's life:
//!
//! * a CAST to one of the types is rewritten into a call of that type's function
//!   ([`rewritten`]), which answers the value of the type — the instant for the zone-carrying
//!   one, and the fields the others name;
//! * a value a statement WRITES for a column DECLARED with one of the types goes in through the
//!   same call ([`normalised_writes`]), so what the column holds is the value of its type and
//!   not the text of one row's client;
//! * and a value READ back out of a column of the zone-carrying type is printed in the reading
//!   session's own zone ([`super::timestamptz::as_the_column_reports_it`]), which is the only
//!   place a session's zone decides what a client sees.
//!
//! The INSTANT a value's text names, and the zone a reading of one is printed in, are
//! [`super::timestamptz`]'s, and the reading of a timestamp's own text is [`super::interval`]'s
//! — so the forms of this server that hold a point in time cannot disagree about which one a
//! text denotes.

use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::functions::FunctionFlags;
use rusqlite::types::ValueRef;
use rusqlite::Connection;
use sqlparser::ast::{DataType, Expr, TimezoneInfo};

use super::super::sql_engine::{EngineError, EngineErrorKind, InstanceDatabase, ServerView};
use super::super::wire_session::SessionFacts;
use super::super::EngineWire;
use super::failed;
use super::timestamptz::in_zone;

/// The function a value of `timestamp with time zone` is read by: `pg_timestamptz(<value>)`.
pub const TIMESTAMPTZ_FUNCTION: &str = "pg_timestamptz";
/// ... of `timestamp without time zone`.
pub const TIMESTAMP_FUNCTION: &str = "pg_timestamp";
/// ... of `date`.
pub const DATE_FUNCTION: &str = "pg_date";
/// ... of `time without time zone`.
pub const TIME_FUNCTION: &str = "pg_time";

/// Which of the date and time types a value is being read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateTimeType {
    /// `timestamp with time zone`: the instant, printed with the offset of the zone it is
    /// printed in.
    Timestamptz,
    /// `timestamp without time zone`: the date and the time of day, and no zone.
    Timestamp,
    /// `date`: the day alone.
    Date,
    /// `time without time zone`: the time of day alone.
    Time,
}

impl DateTimeType {
    /// The engine function a value of this type is read by.
    #[must_use]
    fn function(self) -> &'static str {
        match self {
            Self::Timestamptz => TIMESTAMPTZ_FUNCTION,
            Self::Timestamp => TIMESTAMP_FUNCTION,
            Self::Date => DATE_FUNCTION,
            Self::Time => TIME_FUNCTION,
        }
    }

    /// The name the wire reports a column of this type under, which is what it maps to the
    /// type's own `pg_type` OID (`super::super::pg_wire::type_oid`).
    #[must_use]
    fn reported_name(self) -> &'static str {
        match self {
            Self::Timestamptz => "timestamptz",
            Self::Timestamp => "timestamp",
            Self::Date => "date",
            Self::Time => "time",
        }
    }

    /// The name PostgreSQL's own messages spell the type with, which is the name its refusal of
    /// a value the type cannot read carries.
    #[must_use]
    fn message_name(self) -> &'static str {
        match self {
            Self::Timestamptz => "timestamp with time zone",
            Self::Timestamp => "timestamp without time zone",
            Self::Date => "date",
            Self::Time => "time without time zone",
        }
    }
}

/// Every one of them, for the passes that walk the types.
const DATE_TIME_TYPES: [DateTimeType; 4] = [
    DateTimeType::Timestamptz,
    DateTimeType::Timestamp,
    DateTimeType::Date,
    DateTimeType::Time,
];

/// The type the engine function `function` answers a value of, or `None` for a name that is
/// none of them.
#[must_use]
pub fn read_type(function: &str) -> Option<DateTimeType> {
    DATE_TIME_TYPES
        .into_iter()
        .find(|named| function.eq_ignore_ascii_case(named.function()))
}

/// Whether `function` is one of them, which is what admits it on the engine's own connection
/// (`super::is_engine_function`).
#[must_use]
pub fn is_date_time_function(function: &str) -> bool {
    read_type(function).is_some()
}

/// Whether a call of `function` answers an INSTANT on the calendar, which is what makes the `-`
/// of two such calls the span between them and `+ interval` a shift of one
/// ([`super::interval`]).
#[must_use]
pub fn reads_an_instant(function: &str) -> bool {
    matches!(
        read_type(function),
        Some(DateTimeType::Timestamptz | DateTimeType::Timestamp | DateTimeType::Date)
    )
}

/// Whether a call of `function` answers a DATE, which is the operand the date arithmetic beside
/// this resolves its operators by ([`super::date_arithmetic`]).
#[must_use]
pub fn reads_a_date(function: &str) -> bool {
    read_type(function) == Some(DateTimeType::Date)
}

/// The type the wire reports for a column one of the functions produced.
#[must_use]
pub fn function_result_type(function: &str) -> Option<&'static str> {
    Some(read_type(function)?.reported_name())
}

/// `<value>::<type>` for one of the date and time types — and the `CAST(<value> AS <type>)`
/// that is the same cast written the other way — as the call this server computes it by;
/// `None` for every other expression.
#[must_use]
pub fn rewritten(expr: &Expr) -> Option<Expr> {
    let Expr::Cast {
        expr: value,
        data_type,
        ..
    } = expr
    else {
        return None;
    };
    let named = named_type(data_type)?;
    super::call(named.function(), &[value.to_string()])
}

/// The type `data_type` names, under either spelling PostgreSQL's grammar gives it, or `None`
/// for a type that is none of these.
///
/// A `time with time zone` is deliberately absent: that type carries an offset of its own, which
/// this reading does not hold, so a cast to it is left for the engine to answer.
fn named_type(data_type: &DataType) -> Option<DateTimeType> {
    match data_type {
        DataType::Timestamp(_, TimezoneInfo::Tz | TimezoneInfo::WithTimeZone) => {
            Some(DateTimeType::Timestamptz)
        }
        DataType::Timestamp(_, TimezoneInfo::None | TimezoneInfo::WithoutTimeZone) => {
            Some(DateTimeType::Timestamp)
        }
        DataType::Date => Some(DateTimeType::Date),
        DataType::Time(_, TimezoneInfo::None | TimezoneInfo::WithoutTimeZone) => {
            Some(DateTimeType::Time)
        }
        _ => None,
    }
}

/// The type the DECLARATION `declared` names, as a table declares a column of one of them, or
/// `None` for every other declaration — whose values the engine's own storage classes hold as
/// well as the type asks.
///
/// A declaration may carry the fractional-seconds precision the column keeps
/// (`timestamp(3) with time zone`), which says how many digits of the second it holds and not
/// which type it is: the type is the words around it.
#[must_use]
pub fn declared_type(declared: &str) -> Option<DateTimeType> {
    let lowered = declared.trim().to_ascii_lowercase();
    let mut words = String::with_capacity(lowered.len());
    let mut depth = 0usize;
    for character in lowered.chars() {
        match character {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => words.push(character),
            _ => {}
        }
    }
    let named = words.split_whitespace().collect::<Vec<&str>>().join(" ");
    match named.as_str() {
        "timestamptz" | "timestamp with time zone" => Some(DateTimeType::Timestamptz),
        "timestamp" | "timestamp without time zone" => Some(DateTimeType::Timestamp),
        "date" => Some(DateTimeType::Date),
        "time" | "time without time zone" => Some(DateTimeType::Time),
        _ => None,
    }
}

/// Register every one of the functions on `conn`, reading the session's zone off `view` — the
/// same view every other function of this endpoint answers from, so the zone is the one the
/// session running the statement reads the clock in.
pub fn register_date_time_functions(
    conn: &Connection,
    view: &Arc<Mutex<ServerView>>,
) -> Result<(), EngineError> {
    for named in DATE_TIME_TYPES {
        let zone = Arc::clone(view);
        conn.create_scalar_function(
            named.function(),
            1,
            FunctionFlags::SQLITE_UTF8,
            move |context| {
                let written = match context.get_raw(0) {
                    ValueRef::Null => return Ok(None),
                    other => text_of(other),
                };
                let session_zone = zone
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .time_zone
                    .clone();
                value_of(named, &written, &session_zone).map(Some)
            },
        )
        .map_err(|error| EngineError::new(EngineErrorKind::Internal, error.to_string()))?;
    }
    Ok(())
}

/// The value of the type `named` that `written` denotes, read by a session whose zone is
/// `session_zone`.
///
/// The ZONE-CARRYING type holds an instant: the text's own offset says which instant it names,
/// and text carrying none is a local time of the session's zone, which is how PostgreSQL reads
/// one ("if no time zone is stated …, it is assumed to be in the time zone indicated by the
/// system's `TimeZone` parameter").
///
/// The other three hold the FIELDS their type names and no zone at all — a `date` carries
/// neither a time of day nor an offset, a `time` carries no date, and a zone is no field of a
/// `timestamp without time zone` — so the fields are read as the text states them and nothing
/// moves them.
pub(super) fn value_of(
    named: DateTimeType,
    written: &str,
    session_zone: &str,
) -> rusqlite::Result<String> {
    let refused = || {
        failed(format!(
            "invalid input syntax for type {}: \"{written}\"",
            named.message_name()
        ))
    };
    // The value of an instant is the instant itself, which PostgreSQL holds in UTC: a session's
    // zone decides how a READING of one is printed
    // ([`super::timestamptz::as_the_column_reports_it`]) and never which point in time it is.
    if named == DateTimeType::Timestamptz {
        return in_zone(
            written,
            session_zone,
            ::service_common::sql_dialect_time::UTC_ZONE,
        )
        .ok_or_else(refused);
    }
    // A `time` may be written as a time of day ALONE, which no timestamp reading has a date
    // for: the value is that time, with the fraction of a second it carries.
    if named == DateTimeType::Time {
        if let Some(clock) = time_of_day(written) {
            return Ok(clock);
        }
    }
    let (at, _) = super::interval::instant_fields(written).ok_or_else(refused)?;
    Ok(part_of(named, &super::interval::instant_text_of(&at)))
}

/// The part of a rendered calendar value the type `named` holds: the fields the zone-less types
/// name, and the whole of it for the zone-carrying one, whose value is the instant
/// [`value_of`] has already read.
fn part_of(named: DateTimeType, rendered: &str) -> String {
    let (date, rest) = rendered.split_once(' ').unwrap_or((rendered, ""));
    let (clock, _) = ::service_common::sql_dialect_time::split_offset(rest);
    match named {
        DateTimeType::Timestamptz => rendered.to_string(),
        DateTimeType::Timestamp => format!("{date} {clock}"),
        DateTimeType::Date => date.to_string(),
        DateTimeType::Time => clock.to_string(),
    }
}

/// The time of day `written` names on its own, in the text form PostgreSQL prints a `time` in,
/// or `None` where it carries a date as well — or is no time at all.
fn time_of_day(written: &str) -> Option<String> {
    const FORMS: [&str; 3] = ["%H:%M:%S%.f", "%H:%M:%S", "%H:%M"];
    let written = written.trim();
    for form in FORMS {
        if let Ok(clock) = ::chrono::NaiveTime::parse_from_str(written, form) {
            // The date is only there to print the time through the one renderer this server
            // prints a calendar value with ([`super::interval`]).
            let at = ::chrono::NaiveDate::default().and_time(clock);
            let printed = super::interval::instant_text_of(&at);
            let (_, rest) = printed.split_once(' ')?;
            return Some(rest.to_string());
        }
    }
    None
}

/// How many values of one statement the write pass below reads, and how many BYTES of statement
/// it reads at all: the bounds the pass that holds an exact-decimal column's values to its
/// declaration reads a statement under (`super::super::exact_columns`).
const MAX_NORMALISED_VALUES: usize = 1_024;
const MAX_REWRITTEN_BYTES: usize = 64 * 1024;

/// The statement `sql` with every value it writes for a column of a date or time type passed
/// through that type's own function, or `None` for a statement that writes none — which is
/// handed to the engine exactly as it stood.
///
/// What such a column HOLDS is the value of its type: the instant for the zone-carrying one, so
/// every door onto the same storage reads one instant rather than one client's text, and the
/// fields the type names for the others. The reading therefore belongs to the WRITE, which is
/// why it is put in the statement here rather than onto every read of the column.
///
/// The statements read, and the values of them that are wrapped, are the ones the exact-column
/// pass reads (`super::super::exact_columns::held_exactly`): the value a statement writes for a
/// NAMED column, whether the client wrote it as a literal or bound it as a parameter. Only a
/// session on the PostgreSQL wire has these types at all.
#[must_use]
pub fn normalised_writes(
    database: &InstanceDatabase,
    facts: &SessionFacts,
    target: &str,
    sql: &str,
) -> Option<String> {
    if facts.wire != EngineWire::Postgres || sql.len() > MAX_REWRITTEN_BYTES {
        return None;
    }
    let mut statement = super::super::mysql_columns::one_statement(sql)?;
    let written = super::super::mysql_strict_mode::written_table(&statement)?;
    let declared = super::super::mysql_columns::declared(database, facts, target, &written);
    if !declared
        .iter()
        .any(|column| declared_type(&column.declared_type).is_some())
    {
        return None;
    }
    let mut wrapped = 0usize;
    super::super::mysql_strict_mode::written_values(
        &mut statement,
        &declared,
        |column, _, value| {
            let Some(named) = declared_type(&column.declared_type) else {
                return Ok(());
            };
            if wrapped >= MAX_NORMALISED_VALUES || is_already_read(value) {
                return Ok(());
            }
            if let Some(call) = super::call(named.function(), &[value.to_string()]) {
                *value = call;
                wrapped += 1;
            }
            Ok(())
        },
    )
    .ok()?;
    (wrapped > 0).then(|| statement.to_string())
}

/// Whether `value` is one the write pass leaves exactly as it stood: SQL NULL, a `DEFAULT`, and
/// a value already passed through one of these functions — a value is read once.
fn is_already_read(value: &Expr) -> bool {
    match value {
        Expr::Value(written) => matches!(written.value, ::sqlparser::ast::Value::Null),
        Expr::Function(function) => is_date_time_function(&function.name.to_string()),
        Expr::Identifier(name) => name.value.eq_ignore_ascii_case("DEFAULT"),
        _ => false,
    }
}

/// One value as the text it carries, as the functions beside this read one.
fn text_of(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => String::new(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => number.to_string(),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            String::from_utf8_lossy(bytes).trim().to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the value table: the case, the type read as, the value written, the session's
    /// zone, and the value the type holds.
    type ValueRow<'a> = (&'a str, DateTimeType, &'a str, &'a str, Option<&'a str>);

    /// RULE: a value of the zone-carrying type is the instant its text denotes — read against its
    /// own offset, or against the session's zone where it states none — and a value of one of the
    /// zone-less types carries the fields its own type names out of the text it was given.
    ///
    /// The rows span what the rule generalises over: which type the value is read as, the offset
    /// the text carries (none, `Z`, a whole hour, a half hour), the zone the session reads in
    /// (UTC, a named zone with daylight saving, a fixed offset), a fraction of a second, and
    /// text that is no value of the type at all.
    #[test]
    fn a_value_of_one_of_the_types_is_the_point_in_time_its_text_denotes() {
        let rows: &[ValueRow<'_>] = &[
            (
                "an instant written at another offset",
                DateTimeType::Timestamptz,
                "2024-06-01 12:00:00-07",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same instant written at UTC",
                DateTimeType::Timestamptz,
                "2024-06-01 19:00:00+00",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same instant written with the Z designator",
                DateTimeType::Timestamptz,
                "2024-06-01T19:00:00Z",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same instant written at a half-hour offset",
                DateTimeType::Timestamptz,
                "2024-06-02 00:30:00+05:30",
                "UTC",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                // The STORED instant is one value whatever zone the session writing it reads
                // in: the zone decides how a reading of it is printed, not what it is.
                "the same instant written by a session on another zone",
                DateTimeType::Timestamptz,
                "2024-06-01 12:00:00-07",
                "America/Los_Angeles",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "text with no offset of its own, which is local to the session's zone",
                DateTimeType::Timestamptz,
                "2024-06-01 12:00:00",
                "America/Los_Angeles",
                Some("2024-06-01 19:00:00+00"),
            ),
            (
                "the same text read by a session in UTC",
                DateTimeType::Timestamptz,
                "2024-06-01 12:00:00",
                "UTC",
                Some("2024-06-01 12:00:00+00"),
            ),
            (
                "the same text read by a session at a fixed offset",
                DateTimeType::Timestamptz,
                "2024-06-01 12:00:00",
                "+05:30",
                Some("2024-06-01 06:30:00+00"),
            ),
            (
                "a fraction of a second, which is kept",
                DateTimeType::Timestamptz,
                "2024-06-01 19:00:00.25+00",
                "UTC",
                Some("2024-06-01 19:00:00.25+00"),
            ),
            (
                "a date alone, which is that day's midnight",
                DateTimeType::Timestamptz,
                "2024-06-01",
                "UTC",
                Some("2024-06-01 00:00:00+00"),
            ),
            (
                "a value that is no timestamp",
                DateTimeType::Timestamptz,
                "not a timestamp",
                "UTC",
                None,
            ),
            // The zone-less types: the fields they name, and no zone.
            (
                "a timestamp without a zone keeps the fields it is read at",
                DateTimeType::Timestamp,
                "2024-06-01 12:00:00",
                "UTC",
                Some("2024-06-01 12:00:00"),
            ),
            (
                "an instant read as a timestamp without a zone, which has no zone to hold",
                DateTimeType::Timestamp,
                "2024-06-01 12:00:00-07",
                "UTC",
                Some("2024-06-01 12:00:00"),
            ),
            (
                "the date of a timestamp",
                DateTimeType::Date,
                "2024-06-01 12:00:00",
                "UTC",
                Some("2024-06-01"),
            ),
            (
                "a date written on its own",
                DateTimeType::Date,
                "2024-06-01",
                "UTC",
                Some("2024-06-01"),
            ),
            (
                "the date of a value whose text carries an offset, which a date does not hold",
                DateTimeType::Date,
                "2024-06-01 23:00:00-07",
                "UTC",
                Some("2024-06-01"),
            ),
            (
                "the time of day of the same value",
                DateTimeType::Time,
                "2024-06-01 23:00:00-07",
                "UTC",
                Some("23:00:00"),
            ),
            (
                "the time of day of a timestamp",
                DateTimeType::Time,
                "2024-06-01 12:30:45",
                "UTC",
                Some("12:30:45"),
            ),
            (
                "a time of day written on its own",
                DateTimeType::Time,
                "12:30:45",
                "UTC",
                Some("12:30:45"),
            ),
            (
                "a time of day with a fraction",
                DateTimeType::Time,
                "12:30:45.5",
                "UTC",
                Some("12:30:45.5"),
            ),
            (
                "a value that is no date",
                DateTimeType::Date,
                "not a date",
                "UTC",
                None,
            ),
            (
                "a value that is no time",
                DateTimeType::Time,
                "25:00",
                "UTC",
                None,
            ),
        ];
        for (case, named, written, zone, expected) in rows {
            let found = value_of(*named, written, zone).ok();
            assert_eq!(
                found.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: which type a DECLARATION names is the words of it, whatever precision it carries;
    /// every other declaration is the engine's own to hold.
    #[test]
    fn a_declaration_names_the_type_its_words_do() {
        let rows: &[(&str, &str, Option<DateTimeType>)] = &[
            ("the short spelling", "timestamptz", Some(DateTimeType::Timestamptz)),
            (
                "the standard's spelling",
                "timestamp with time zone",
                Some(DateTimeType::Timestamptz),
            ),
            (
                "one carrying a precision",
                "TIMESTAMP(3) WITH TIME ZONE",
                Some(DateTimeType::Timestamptz),
            ),
            ("a timestamp with no zone", "timestamp", Some(DateTimeType::Timestamp)),
            (
                "the standard's spelling of it",
                "timestamp without time zone",
                Some(DateTimeType::Timestamp),
            ),
            ("a date", "DATE", Some(DateTimeType::Date)),
            ("a time", "time", Some(DateTimeType::Time)),
            (
                "a time with no zone",
                "time without time zone",
                Some(DateTimeType::Time),
            ),
            // A type this reading does not hold, and types that are no date or time at all.
            ("a time carrying a zone", "time with time zone", None),
            ("an interval", "interval", None),
            ("text", "text", None),
            ("a number", "numeric(10,2)", None),
        ];
        for (case, declared, expected) in rows {
            let found = declared_type(declared);
            assert_eq!(
                found, *expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: a cast to one of the types is rewritten into that type's own call, and the column it
    /// produces is reported under that type.
    #[test]
    fn a_cast_to_one_of_the_types_is_that_types_call() {
        let expression = |sql: &str| {
            ::sqlparser::parser::Parser::new(&::sqlparser::dialect::GenericDialect {})
                .try_with_sql(sql)
                .expect("the expression tokenizes")
                .parse_expr()
                .expect("the expression parses")
        };
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a cast to the zone-carrying type", "'x'::timestamptz", Some(TIMESTAMPTZ_FUNCTION)),
            (
                "the same cast written as the standard spells it",
                "CAST('x' AS timestamp with time zone)",
                Some(TIMESTAMPTZ_FUNCTION),
            ),
            ("a cast to a timestamp with no zone", "'x'::timestamp", Some(TIMESTAMP_FUNCTION)),
            ("a cast to a date", "'x'::date", Some(DATE_FUNCTION)),
            ("a cast to a time", "'x'::time", Some(TIME_FUNCTION)),
            ("a cast to a type that is no date or time", "'x'::text", None),
            ("an expression that is no cast at all", "'x' || 'y'", None),
        ];
        for (case, sql, expected) in rows {
            let written = rewritten(&expression(sql));
            let called = written.as_ref().map(|written| match written {
                Expr::Function(function) => function.name.to_string(),
                other => other.to_string(),
            });
            assert_eq!(
                called.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {called:?}"
            );
            if let Some(called) = &called {
                assert!(
                    function_result_type(called).is_some(),
                    "case {case:?}: the call must carry a type the wire reports, got {called}"
                );
            }
        }
    }
}
