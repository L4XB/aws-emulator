// SPDX-License-Identifier: CC0-1.0

//! The DATE/TIME readings of Athena's own SQL library that the engine under [`super`] has no
//! implementation of: the ISO 8601 text of an instant, read as the instant it names, and an
//! instant rendered by a format.
//!
//! Athena's SQL is Trino's, whose date and time functions chapter carries
//! `from_iso8601_timestamp`, `from_iso8601_date`, `date_format` and `format_datetime`. The
//! engine under
//! [`super`] (SQLite) carries none of those names and resolves a call of one as no function
//! at all, so a statement AWS answers — the daily rollup of an event log whose timestamp
//! column holds ISO 8601 text is the standard one — was refused as naming a function that
//! does not exist.
//!
//! Each reading is registered as a function of the engine, under the name Athena's own SQL
//! calls it by, exactly as the aggregates beside it are ([`super::trino_aggregates`]): a
//! statement that writes the call is planned and run by the engine like any other call, and
//! nothing rewrites or matches on the submitted text.
//!
//! A value of a date/time type is carried as the CALENDAR TEXT of the instant it names, which
//! is how every date/time value in this engine is carried ([`super::typed_literals`]) and
//! what Athena renders such a value as. ISO timestamp readings preserve the source offset.
//! Their comparison keys use instants, while formatting still sees the stated calendar.

use ::chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use ::rusqlite::functions::Context;
use ::rusqlite::types::{Value, ValueRef};

/// `from_iso8601_timestamp(string)`: "Parses the ISO 8601 formatted date string, optionally
/// with time and ZONE, into a timestamp."
pub(super) const FROM_ISO8601_TIMESTAMP: &str = "from_iso8601_timestamp";

/// `from_iso8601_date(string)`: "Parses the ISO 8601 formatted date string into a date."
pub(super) const FROM_ISO8601_DATE: &str = "from_iso8601_date";

/// `date_format(timestamp, format)`: "Formats timestamp as a string using format."
pub(super) const DATE_FORMAT: &str = "date_format";

/// `date_parse(string, format)`: "Parses string into a timestamp using format."
pub(super) const DATE_PARSE: &str = "date_parse";

/// `format_datetime(timestamp, format)`: "Formats timestamp as a string using format", where
/// the format is written in the DATETIME PATTERN notation of the JVM's datetime formatter
/// rather than in the directives [`DATE_FORMAT`] takes.
pub(super) const FORMAT_DATETIME: &str = "format_datetime";

/// `parse_datetime(string, format)`: "Parses string into a timestamp using format", read the
/// other way round under the same notation as [`FORMAT_DATETIME`].
pub(super) const PARSE_DATETIME: &str = "parse_datetime";

/// `from_unixtime(unixtime)`: "Returns the UNIX timestamp unixtime as a timestamp."
pub(super) const FROM_UNIXTIME: &str = "from_unixtime";

/// How many digits after the point a timestamp this reading answers carries.
///
/// Source: Trino's own signature for the function, `from_iso8601_timestamp(string) →
/// timestamp(3) with time zone`: the value carries three fractional digits, so its calendar text
/// of one carries three whatever the text it was read from wrote.
const TIMESTAMP_FRACTIONAL_DIGITS: usize = 3;

/// What Athena's message for a text it cannot read as a value opens with: the class of a text
/// that names no value of the type the reading answers.
///
/// The same class the typed-literal reading beside this one reports
/// ([`super::typed_literals`]), because it is the same mistake: a text that names no value.
const INVALID_LITERAL: &str = "INVALID_LITERAL";

/// Register every date/time reading of this module on `connection`.
pub(super) fn register_trino_datetime(
    connection: &::rusqlite::Connection,
) -> ::rusqlite::Result<()> {
    let flags = super::READING_FLAGS;
    connection.create_scalar_function(FROM_ISO8601_TIMESTAMP, 1, flags, |context| {
        read_iso8601(context, Read::Timestamp)
    })?;
    connection.create_scalar_function(FROM_ISO8601_DATE, 1, flags, |context| {
        read_iso8601(context, Read::Date)
    })?;
    connection.create_scalar_function(DATE_FORMAT, 2, flags, formatted_value)?;
    connection.create_scalar_function(DATE_PARSE, 2, flags, parsed_value)?;
    connection.create_scalar_function(FORMAT_DATETIME, 2, flags, patterned_text)?;
    connection.create_scalar_function(PARSE_DATETIME, 2, flags, patterned_instant)?;
    connection.create_scalar_function(FROM_UNIXTIME, 1, flags, unix_instant)
}

/// `date_parse(string, format)`: the instant the text names under the format it was written
/// in, answered as the calendar text Athena renders a timestamp as.
fn parsed_value(context: &Context<'_>) -> ::rusqlite::Result<Value> {
    let Some(text) = value_text(context, 0) else {
        return Ok(Value::Null);
    };
    let Some(format) = format_argument(context, 1, DATE_PARSE, READ_UNDER_A_FORMAT)? else {
        return Ok(Value::Null);
    };
    match parsed_by(&text, &format) {
        Some(instant) => Ok(Value::Text(timestamp_text(instant))),
        None => Err(refused(not_a_value(&text, Read::Timestamp))),
    }
}

/// `from_unixtime(unixtime)`: the instant that many seconds after the epoch, answered as the
/// calendar text Athena renders a timestamp as.
///
/// The count may carry a fraction of a second, which is a part of the instant it names, and
/// the instant is the one on the UTC calendar — the zone this engine carries every date/time
/// value in (see the module docs).
fn unix_instant(context: &Context<'_>) -> ::rusqlite::Result<Value> {
    let seconds = match context.get_raw(0) {
        ValueRef::Null => return Ok(Value::Null),
        #[allow(clippy::cast_precision_loss)]
        ValueRef::Integer(number) => number as f64,
        ValueRef::Real(number) => number,
        ValueRef::Text(bytes) => String::from_utf8_lossy(bytes)
            .trim()
            .parse::<f64>()
            .map_err(|_| {
                refused(not_a_value(&String::from_utf8_lossy(bytes), Read::Timestamp))
            })?,
        ValueRef::Blob(..) => {
            return Err(refused(format!(
                "{FROM_UNIXTIME} takes a count of seconds since the epoch"
            )))
        }
    };
    let whole = seconds.floor();
    #[allow(clippy::cast_possible_truncation)]
    let nanos = ((seconds - whole) * 1e9).round() as u32;
    #[allow(clippy::cast_possible_truncation)]
    let whole = whole as i64;
    let instant = ::chrono::DateTime::from_timestamp(whole, nanos.min(999_999_999))
        .ok_or_else(|| refused(not_a_value(&seconds.to_string(), Read::Timestamp)))?;
    Ok(Value::Text(timestamp_text(instant.naive_utc())))
}

/// Which value an ISO 8601 reading answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    /// A calendar day with a time of day.
    Timestamp,
    /// A calendar day.
    Date,
}

impl Read {
    /// The name a refusal names this reading's type by.
    fn named(self) -> &'static str {
        match self {
            Self::Timestamp => "timestamp",
            Self::Date => "date",
        }
    }
}

/// The engine's own refusal, carrying the sentence the execution reports.
fn refused(message: String) -> ::rusqlite::Error {
    ::rusqlite::Error::UserFunctionError(message.into())
}

/// Athena's message for a text that names no value of the type the reading answers: the class
/// it belongs to, then fixed text either side of the text as it reads and the type it was
/// read at.
fn not_a_value(text: &str, read: Read) -> String {
    format!(
        "{INVALID_LITERAL}: '{text}' is not a valid {} literal",
        read.named()
    )
}

/// One ISO 8601 text as the value it names, answered as the calendar text Athena renders that
/// value as — and refused in Athena's own words where the text names no such value.
fn read_iso8601(context: &Context<'_>, read: Read) -> ::rusqlite::Result<Value> {
    let text = match context.get_raw(0) {
        // NULL is a value of every type, and the reading of one is NULL.
        ValueRef::Null => return Ok(Value::Null),
        ValueRef::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => number.to_string(),
        ValueRef::Blob(bytes) => String::from_utf8_lossy(bytes).into_owned(),
    };
    let Some(instant) = iso8601_instant(&text) else {
        // A text of this FORM whose calendar field is outside that field's own range is
        // refused for the FIELD rather than as a text that names no value at all.
        return Err(refused(
            out_of_range_field(&text).unwrap_or_else(|| not_a_value(&text, read)),
        ));
    };
    Ok(Value::Text(match read {
        Read::Timestamp => {
            // Validate the offset separately from the wall clock. A missing zone uses
            // the emulator's UTC session. A signed offset is part of the result.
            let (_, zone) = super::temporal_values::split_zone(text.trim());
            let suffix = text
                .trim()
                .split_once(['T', 't', ' '])
                .map(|(_, t)| t.trim());
            if zone.is_none() && suffix.is_some_and(|t| t.contains(['+', '-'])) {
                return Err(refused(not_a_value(&text, read)));
            }
            let name = match zone {
                Some(zone) if zone.named() != "+00:00" => zone.named(),
                _ => "UTC".to_owned(),
            };
            format!("{} {name}", timestamp_text(instant))
        }
        // A date reading answers the calendar DAY the text names, with no time of day at
        // all: a value of that type carries none.
        Read::Date => day_text(instant.date()),
    }))
}

/// What Athena's message for an ARGUMENT a reading cannot take opens with: the class a text of
/// this form whose calendar field is outside that field's own range belongs to.
///
/// A different class from [`INVALID_LITERAL`], and a different mistake: the text IS of the
/// form this reading takes, and the value one of its fields states is not a value that field
/// has. A client branches on the class, so the two are reported apart. The one class name the
/// crate holds for it ([`super::trino_math::INVALID_FUNCTION_ARGUMENT`]), so every reading
/// that refuses an argument names it alike.
const INVALID_FUNCTION_ARGUMENT: &str = super::trino_math::INVALID_FUNCTION_ARGUMENT;

/// One calendar field of an ISO 8601 text, as a refusal about it names it: the field's own
/// name and the range it is held to.
///
/// The names and the ranges are the ones Athena's engine publishes for the fields of a
/// date/time value — `monthOfYear` in `[1,12]`, `hourOfDay` in `[0,23]`, `minuteOfHour` and
/// `secondOfMinute` in `[0,59]` — and the day of the month is held to the length of the month
/// the text states ([`days_in_month`]), which is the range that field has in that month.
struct CalendarField {
    /// The field's own name, as a refusal about it spells it.
    name: &'static str,
    /// The smallest value the field takes.
    low: u32,
    /// The largest value it takes.
    high: u32,
    /// The value this text stated for it.
    stated: u32,
}

impl CalendarField {
    /// Whether the value this text stated is one the field takes.
    fn in_range(&self) -> bool {
        (self.low..=self.high).contains(&self.stated)
    }
}

/// Athena's message for the FIRST field of `text` whose value that field does not take, and
/// `None` for a text that is not of this form at all or whose every field is in range.
///
/// The fields are judged from the largest down, which is the order a date/time value's fields
/// are built in: a text naming a month that does not exist is refused for the month, whatever
/// its day says.
fn out_of_range_field(text: &str) -> Option<String> {
    let fields = calendar_fields(text.trim())?;
    let offending = fields.into_iter().find(|field| !field.in_range())?;
    Some(format!(
        "{INVALID_FUNCTION_ARGUMENT}: Cannot parse \"{}\": Value {} for {} must be in the \
         range [{},{}]",
        text.trim(),
        offending.stated,
        offending.name,
        offending.low,
        offending.high
    ))
}

/// The calendar fields `text` states, in the order they are judged, or `None` for a text that
/// is not of this form — one whose day is not three numbers separated by `-`, or whose time of
/// day is not numbers separated by `:`. Such a text names no value of this type at all, which
/// is the other refusal ([`not_a_value`]).
///
/// The text is read for its fields only AFTER the date library has refused it
/// ([`iso8601_instant`], which is what parses an ISO 8601 text here and stays the only parser
/// of one): that library answers whether a text names an instant, not WHICH field of it is out
/// of range and what range that field has, which is what a refusal about an argument states.
/// The calendar itself is still the library's — the length of a month is asked of it
/// ([`days_in_month`]) rather than derived here.
fn calendar_fields(text: &str) -> Option<Vec<CalendarField>> {
    let (dated, timed) = dated_and_timed(text)?;
    let [year, month, day] = *dated.split('-').collect::<Vec<&str>>().as_slice() else {
        return None;
    };
    let year: i32 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    let day: u32 = day.parse().ok()?;
    let mut fields = vec![
        CalendarField {
            name: "monthOfYear",
            low: 1,
            high: 12,
            stated: month,
        },
        CalendarField {
            name: "dayOfMonth",
            low: 1,
            // The length of the month the text states, where that month exists; a month that
            // does not is the offending field above, and the day beside it is never reached.
            high: days_in_month(year, month),
            stated: day,
        },
    ];
    let Some(timed) = timed else {
        return Some(fields);
    };
    // The time of day is written as its fields separated by `:`, the last of which may carry
    // the fraction of a second after a point — a field of its own, which this reading holds to
    // no range: every fraction a text can write is a fraction of a second.
    let (whole, _) = timed.split_once('.').unwrap_or((timed, ""));
    for (name, high, stated) in whole
        .split(':')
        .zip(["hourOfDay", "minuteOfHour", "secondOfMinute"])
        .zip([23u32, 59, 59])
        .map(|((stated, name), high)| (name, high, stated))
    {
        fields.push(CalendarField {
            name,
            low: 0,
            high,
            stated: stated.parse().ok()?,
        });
    }
    Some(fields)
}

/// How many days the month `month` of the year `year` has, and the longest a month can be for
/// a month outside the calendar's own range — such a month is itself the offending field, so
/// the day beside it is never judged against this.
///
/// Read off the calendar rather than from a table written here: the day before the first of
/// the following month is the last day of this one, which is what the date library answers.
fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year.saturating_add(1), 1)
    } else {
        (year, month.saturating_add(1))
    };
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|first| first.pred_opt())
        .map_or(31, |last| last.day())
}

/// The instant an ISO 8601 text names, or `None` for a text that names none.
///
/// ISO 8601 writes the calendar day, and optionally a time of day after a `T` (or a space,
/// which Trino's own reading takes as well), and optionally a zone after that. The zone is
/// READ — a text carrying one is a text of this form — and the instant is the calendar fields
/// the text states (see the module docs). A text that states only the day names the start of
/// that day, which is the instant a timestamp of a date is.
fn iso8601_instant(text: &str) -> Option<NaiveDateTime> {
    let (dated, timed) = dated_and_timed(text)?;
    let day = NaiveDate::parse_from_str(dated, "%Y-%m-%d").ok()?;
    let Some(timed) = timed else {
        return Some(day.and_time(NaiveTime::MIN));
    };
    let time = NaiveTime::parse_from_str(timed, "%H:%M:%S%.f")
        .or_else(|_| NaiveTime::parse_from_str(timed, "%H:%M"))
        .or_else(|_| NaiveTime::parse_from_str(timed, "%H"))
        .ok()?;
    Some(day.and_time(time))
}

/// The two halves an ISO 8601 text is read in: the calendar day, and the time of day with the
/// zone it may close with removed — `None` for that half where the text states only a day.
/// `None` for a text whose tail is no zone at all ([`without_zone`]), which is a text of no
/// such form.
///
/// ONE place decides what counts as a text of this form, so the reading that answers the
/// instant ([`iso8601_instant`]) and the one that names the field out of its range
/// ([`calendar_fields`]) cannot come to different answers about the same text.
fn dated_and_timed(text: &str) -> Option<(&str, Option<&str>)> {
    let text = text.trim();
    let (dated, timed) = match text.split_once(['T', 't', ' ']) {
        Some((dated, timed)) => (dated, Some(timed)),
        None => (text, None),
    };
    match timed {
        None => Some((dated.trim(), None)),
        Some(timed) => Some((dated.trim(), Some(without_zone(timed.trim())?))),
    }
}

/// The time of day with the ZONE a text may close with split off, or `None` where what
/// follows the time is no zone at all.
///
/// A zone is written as `Z`, or as a sign and an offset; everything else after the time of
/// day belongs to no text of this form.
fn without_zone(timed: &str) -> Option<&str> {
    if let Some(zoneless) = timed.strip_suffix(['Z', 'z']) {
        return Some(zoneless.trim_end());
    }
    // The sign is looked for after the first character, so the `-` of a negative hour is
    // never read as the start of an offset.
    let signed = timed
        .char_indices()
        .skip(1)
        .find(|(_, character)| *character == '+' || *character == '-');
    let Some((at, _)) = signed else {
        return Some(timed);
    };
    let (zoneless, zone) = timed.split_at(at);
    let offset = zone.get(1..)?;
    let readable = !offset.is_empty()
        && offset
            .chars()
            .all(|character| character.is_ascii_digit() || character == ':');
    readable.then(|| zoneless.trim_end())
}

/// One instant as the calendar text Athena renders a timestamp as: the day, the time of day
/// and the fractional digits a value of that type carries, zero-padded.
fn timestamp_text(instant: NaiveDateTime) -> String {
    let fraction = instant.nanosecond() / 1_000_000;
    format!(
        "{} {}.{:0width$}",
        day_text(instant.date()),
        time_text(instant.time()),
        fraction,
        width = TIMESTAMP_FRACTIONAL_DIGITS
    )
}

/// One calendar day as Athena renders a `date`: the year, month and day, zero-padded.
///
/// Rendered from the day's own parts rather than through a format of the date library, which
/// writes a year outside four digits with a sign in front of it.
fn day_text(day: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day())
}

/// One time of day as Athena renders the whole-second part of it; see [`day_text`].
fn time_text(time: NaiveTime) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        time.hour(),
        time.minute(),
        time.second()
    )
}

/// `date_format(timestamp, format)`: the instant rendered by the format it was called with.
fn formatted_value(context: &Context<'_>) -> ::rusqlite::Result<Value> {
    let Some(instant) = instant_argument(context, 0)? else {
        return Ok(Value::Null);
    };
    let Some(format) = format_argument(context, 1, DATE_FORMAT, RENDERED_BY_A_FORMAT)? else {
        return Ok(Value::Null);
    };
    Ok(Value::Text(rendered_by(instant, &format)))
}

/// What a RENDERING reading takes, as its refusal states it where the format is not text.
const RENDERED_BY_A_FORMAT: &str = "takes an instant and the format to render it by";

/// What a READING of a text states instead: the text and the format it is written in.
const READ_UNDER_A_FORMAT: &str = "takes a text and the format it is written in";

/// The text the value argument at `index` reads as — every storage class this engine holds a
/// value in reads as the text it writes — and `None` for the NULL whose reading is NULL.
fn value_text(context: &Context<'_>, index: usize) -> Option<String> {
    match context.get_raw(index) {
        ValueRef::Null => None,
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
        ValueRef::Integer(number) => Some(number.to_string()),
        ValueRef::Real(number) => Some(number.to_string()),
    }
}

/// The instant the argument at `index` names, `None` for the NULL every reading of one
/// answers NULL for — refused in Athena's own words for a value naming no instant.
fn instant_argument(
    context: &Context<'_>,
    index: usize,
) -> ::rusqlite::Result<Option<NaiveDateTime>> {
    let Some(text) = value_text(context, index) else {
        return Ok(None);
    };
    calendar_instant(&text)
        .map(Some)
        .ok_or_else(|| refused(not_a_value(&text, Read::Timestamp)))
}

/// The FORMAT the argument at `index` carries, `None` for NULL — refused where the argument is
/// no text at all, with `takes` saying what the reading `named` takes there.
fn format_argument(
    context: &Context<'_>,
    index: usize,
    named: &str,
    takes: &str,
) -> ::rusqlite::Result<Option<String>> {
    match context.get_raw(index) {
        ValueRef::Null => Ok(None),
        ValueRef::Text(bytes) => Ok(Some(String::from_utf8_lossy(bytes).into_owned())),
        _ => Err(refused(format!("{named} {takes}"))),
    }
}

/// `format_datetime(timestamp, format)`: the instant rendered by the DATETIME PATTERN it was
/// called with.
///
/// The pattern is the JVM datetime formatter's — `yyyy-MM-dd HH:mm:ss.SSS`, where a run of one
/// letter names one field and the run's length says how wide it is written — which is a
/// different notation from the per-cent directives [`DATE_FORMAT`] takes, and the reason both
/// readings exist. It is read through the ONE translation of that notation this workspace has
/// ([`::service_common::java_date_pattern`]), so a letter means here what it means wherever
/// else a caller-supplied datetime pattern is read.
fn patterned_text(context: &Context<'_>) -> ::rusqlite::Result<Value> {
    let Some(instant) = instant_argument(context, 0)? else {
        return Ok(Value::Null);
    };
    let Some(pattern) = format_argument(context, 1, FORMAT_DATETIME, RENDERED_BY_A_FORMAT)?
    else {
        return Ok(Value::Null);
    };
    let format = translated_pattern(&pattern)?;
    rendered_under(instant, &format)
        .map(Value::Text)
        .ok_or_else(|| refused(not_a_pattern(&pattern)))
}

/// `parse_datetime(string, format)`: the instant the text names under the DATETIME PATTERN it
/// was written in, answered as the calendar text Athena renders a timestamp as.
///
/// The same notation [`patterned_text`] renders by, read the other way round — so a text this
/// reading wrote is read back by the pattern it was written under. A pattern naming the text's
/// own offset from UTC reads it and carries the value at the calendar fields the text states,
/// which is how every date/time value in this engine is carried (see the module docs).
fn patterned_instant(context: &Context<'_>) -> ::rusqlite::Result<Value> {
    let Some(text) = value_text(context, 0) else {
        return Ok(Value::Null);
    };
    let Some(pattern) = format_argument(context, 1, PARSE_DATETIME, READ_UNDER_A_FORMAT)? else {
        return Ok(Value::Null);
    };
    let format = translated_pattern(&pattern)?;
    match instant_under(&text, &format) {
        Some(instant) => Ok(Value::Text(timestamp_text(instant))),
        None => Err(refused(not_a_value(&text, Read::Timestamp))),
    }
}

/// `pattern`, written in the JVM datetime formatter's notation, as the format the date library
/// renders and reads with — refused where that notation gives the pattern no meaning.
fn translated_pattern(pattern: &str) -> ::rusqlite::Result<String> {
    ::service_common::java_date_pattern::chrono_format(pattern)
        .map(|translated| translated.format)
        .ok_or_else(|| refused(not_a_pattern(pattern)))
}

/// Athena's message for a datetime pattern that names no datetime: the class it belongs to,
/// then the pattern as it reads.
fn not_a_pattern(pattern: &str) -> String {
    format!("{INVALID_FUNCTION_ARGUMENT}: Invalid format: '{pattern}'")
}

/// `instant` rendered by the translated `format`, or `None` where the date library wrote
/// nothing for it.
///
/// Rendered at the UTC calendar, which is the zone this engine carries every date/time value
/// in (see the module docs): a pattern naming the zone or the offset of the instant it renders
/// therefore writes that zone rather than one nothing here holds.
fn rendered_under(instant: NaiveDateTime, format: &str) -> Option<String> {
    use ::std::fmt::Write;

    let mut rendered = String::new();
    write!(&mut rendered, "{}", instant.and_utc().format(format)).ok()?;
    Some(rendered)
}

/// The instant `text` names when read under the translated `format`, or `None` for a text that
/// does not read as that format at all.
///
/// A format naming no time of day names the start of the day, which is the instant a timestamp
/// of a date is.
fn instant_under(text: &str, format: &str) -> Option<NaiveDateTime> {
    use ::chrono::format::{parse, Parsed, StrftimeItems};

    let mut parsed = Parsed::new();
    parse(&mut parsed, text.trim(), StrftimeItems::new(format)).ok()?;
    let date = parsed.to_naive_date().ok()?;
    let time = parsed.to_naive_time().unwrap_or(NaiveTime::MIN);
    Some(date.and_time(time))
}

/// The instant a CALENDAR TEXT names: the text this engine carries a date/time value as,
/// which is the ISO 8601 form with the day and the time of day separated by a space.
fn calendar_instant(text: &str) -> Option<NaiveDateTime> {
    super::temporal_values::Kind::ZonedTimestamp
        .read(text)
        .map(|moment| moment.at)
        .or_else(|| iso8601_instant(text))
}

/// `instant` rendered by `format`, one directive at a time.
///
/// The directives are the ones Athena's own reference lists for this function — MySQL's, which
/// Trino's `date_format` takes: `%a`, `%b`, `%c`, `%d`, `%e`, `%f`, `%H`, `%h`, `%I`, `%i`,
/// `%j`, `%k`, `%l`, `%M`, `%m`, `%p`, `%r`, `%S`, `%s`, `%T`, `%v`, `%W`, `%Y`, `%y` and
/// `%%`. Any other character is written as itself, and so is a character after a `%` that
/// names no directive of that list.
fn rendered_by(instant: NaiveDateTime, format: &str) -> String {
    let mut rendered = String::with_capacity(format.len());
    let mut characters = format.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            rendered.push(character);
            continue;
        }
        let Some(directive) = characters.next() else {
            rendered.push('%');
            break;
        };
        match directive_of(instant, directive) {
            Some(text) => rendered.push_str(&text),
            None => {
                rendered.push('%');
                rendered.push(directive);
            }
        }
    }
    rendered
}

/// The text one directive renders, or `None` for a character that names no directive.
fn directive_of(instant: NaiveDateTime, directive: char) -> Option<String> {
    let day = instant.date();
    let time = instant.time();
    let twelve_hour = match time.hour() % 12 {
        0 => 12,
        hour => hour,
    };
    Some(match directive {
        'a' => day.format("%a").to_string(),
        'b' => day.format("%b").to_string(),
        'c' => day.month().to_string(),
        'd' => format!("{:02}", day.day()),
        'e' => day.day().to_string(),
        // The fraction of a second, as the six digits a microsecond precision writes.
        'f' => format!("{:06}", instant.nanosecond() / 1_000),
        'H' => format!("{:02}", time.hour()),
        'h' | 'I' => format!("{twelve_hour:02}"),
        'i' => format!("{:02}", time.minute()),
        'j' => format!("{:03}", day.ordinal()),
        'k' => time.hour().to_string(),
        'l' => twelve_hour.to_string(),
        'M' => day.format("%B").to_string(),
        'm' => format!("{:02}", day.month()),
        'p' => meridiem(time).to_string(),
        'r' => format!(
            "{twelve_hour:02}:{:02}:{:02} {}",
            time.minute(),
            time.second(),
            meridiem(time)
        ),
        'S' | 's' => format!("{:02}", time.second()),
        'T' => time_text(time),
        // The ISO week of the year, which is the week Monday opens.
        'v' => format!("{:02}", day.iso_week().week()),
        'W' => day.format("%A").to_string(),
        'Y' => format!("{:04}", day.year()),
        'y' => format!("{:02}", day.year().rem_euclid(100)),
        '%' => "%".to_string(),
        _ => return None,
    })
}

/// Which half of the day a time of day is in, as this rendering writes it.
fn meridiem(time: NaiveTime) -> &'static str {
    if time.hour() < 12 {
        "AM"
    } else {
        "PM"
    }
}

/// The fields one format-directed parse has read off a text; see [`parsed_by`].
#[derive(Debug, Clone, Default)]
struct Fields {
    /// The year, four digits or two.
    year: Option<i32>,
    /// The month of the year.
    month: Option<u32>,
    /// The day of the month.
    day: Option<u32>,
    /// The hour, on whichever clock the directive named.
    hour: Option<u32>,
    /// The minute.
    minute: Option<u32>,
    /// The second.
    second: Option<u32>,
    /// The fraction of the second, in nanoseconds.
    nanosecond: Option<u32>,
    /// Which half of the day a 12-hour clock named, where the format named one.
    afternoon: Option<bool>,
}

impl Fields {
    /// The instant these fields state, or `None` when they state no instant on the calendar.
    ///
    /// A field the format did not name takes the value the start of the epoch's first day has
    /// for it, which is what a format-directed parse of a text carrying only some of an
    /// instant's fields answers.
    fn instant(&self) -> Option<NaiveDateTime> {
        let mut hour = self.hour.unwrap_or(0);
        if let Some(afternoon) = self.afternoon {
            // A 12-hour clock names the hour inside its half of the day, so the half decides
            // which hour of the day it is: twelve is the hour the half opens with.
            hour = hour % 12 + if afternoon { 12 } else { 0 };
        }
        NaiveDate::from_ymd_opt(
            self.year.unwrap_or(1970),
            self.month.unwrap_or(1),
            self.day.unwrap_or(1),
        )?
        .and_hms_nano_opt(
            hour,
            self.minute.unwrap_or(0),
            self.second.unwrap_or(0),
            self.nanosecond.unwrap_or(0),
        )
    }
}

/// How many digits of a fraction of a second a format-directed parse reads.
///
/// The nanosecond is the finest field an instant carries here, so nine digits is every digit
/// such a fraction can state; a text carrying more of them in that field names no instant.
const MAX_FRACTION_DIGITS: usize = 9;

/// The MONTH names a parse reads, in month order: the full name and the abbreviation each
/// month is written by, which are the names [`rendered_by`]'s `%M` and `%b` write.
const MONTH_NAMES: [(&str, &str); 12] = [
    ("January", "Jan"),
    ("February", "Feb"),
    ("March", "Mar"),
    ("April", "Apr"),
    ("May", "May"),
    ("June", "Jun"),
    ("July", "Jul"),
    ("August", "Aug"),
    ("September", "Sep"),
    ("October", "Oct"),
    ("November", "Nov"),
    ("December", "Dec"),
];

/// The WEEKDAY names a parse reads: the full name and the abbreviation each day is written
/// by. A weekday is read and discarded — the day of the month and the month decide which day
/// it is.
const WEEKDAY_NAMES: [(&str, &str); 7] = [
    ("Monday", "Mon"),
    ("Tuesday", "Tue"),
    ("Wednesday", "Wed"),
    ("Thursday", "Thu"),
    ("Friday", "Fri"),
    ("Saturday", "Sat"),
    ("Sunday", "Sun"),
];

/// The instant `text` names under `format`, or `None` when the text does not read as that
/// format at all.
///
/// The directives are the ones [`rendered_by`] writes — the same list, read the other way —
/// so a text this crate rendered by a format is read back by that format. A character of the
/// format that is not a directive must stand in the text where the format puts it, and a run
/// of whitespace matches any run of it.
fn parsed_by(text: &str, format: &str) -> Option<NaiveDateTime> {
    let mut fields = Fields::default();
    let mut rest = text;
    let mut directives = format.chars();
    while let Some(character) = directives.next() {
        if character != '%' {
            if character.is_whitespace() {
                rest = rest.trim_start();
                continue;
            }
            rest = rest.strip_prefix(character)?;
            continue;
        }
        let directive = directives.next()?;
        rest = read_directive(rest, directive, &mut fields)?;
    }
    // A text carrying more than the format accounts for names no instant under it.
    if !rest.trim().is_empty() {
        return None;
    }
    fields.instant()
}

/// Read what one directive names off the front of `rest`, into `fields`, and answer what is
/// left — `None` where the text carries no such field there.
fn read_directive<'t>(
    rest: &'t str,
    directive: char,
    fields: &mut Fields,
) -> Option<&'t str> {
    match directive {
        'Y' => {
            let (year, rest) = number(rest, 4)?;
            fields.year = Some(i32::try_from(year).ok()?);
            Some(rest)
        }
        'y' => {
            let (year, rest) = number(rest, 2)?;
            // A two-digit year names a year of this century, which is how a parse of such a
            // text reads one.
            fields.year = Some(i32::try_from(year).ok()? + 2_000);
            Some(rest)
        }
        'm' | 'c' => {
            let (month, rest) = number(rest, 2)?;
            fields.month = Some(u32::try_from(month).ok()?);
            Some(rest)
        }
        'd' | 'e' => {
            let (day, rest) = number(rest, 2)?;
            fields.day = Some(u32::try_from(day).ok()?);
            Some(rest)
        }
        'H' | 'k' | 'h' | 'I' | 'l' => {
            let (hour, rest) = number(rest, 2)?;
            fields.hour = Some(u32::try_from(hour).ok()?);
            Some(rest)
        }
        'i' => {
            let (minute, rest) = number(rest, 2)?;
            fields.minute = Some(u32::try_from(minute).ok()?);
            Some(rest)
        }
        'S' | 's' => {
            let (second, rest) = number(rest, 2)?;
            fields.second = Some(u32::try_from(second).ok()?);
            Some(rest)
        }
        'f' => {
            // Bounded at the digits a fraction of a second carries: a text with more of them
            // than that names no value of the type, and the read is capped whatever the text
            // holds.
            let digits: String = rest
                .chars()
                .take_while(char::is_ascii_digit)
                .take(MAX_FRACTION_DIGITS + 1)
                .collect();
            if digits.is_empty() || digits.len() > MAX_FRACTION_DIGITS {
                return None;
            }
            // The digits are a fraction of a second, so they are read at the scale they were
            // written at: one digit is a tenth, six are microseconds.
            let scaled = format!("{digits:0<9}");
            fields.nanosecond = scaled.get(..9)?.parse().ok();
            rest.get(digits.len()..)
        }
        'p' => {
            let (afternoon, rest) = half_of_the_day(rest)?;
            fields.afternoon = Some(afternoon);
            Some(rest)
        }
        'T' => {
            let rest = read_clock(rest, fields)?;
            Some(rest)
        }
        'r' => {
            let rest = read_clock(rest, fields)?;
            let rest = rest.trim_start();
            let (afternoon, rest) = half_of_the_day(rest)?;
            fields.afternoon = Some(afternoon);
            Some(rest)
        }
        'M' | 'b' => {
            let (month, rest) = named(rest, &MONTH_NAMES)?;
            fields.month = Some(u32::try_from(month).ok()? + 1);
            Some(rest)
        }
        'W' | 'a' => named(rest, &WEEKDAY_NAMES).map(|(_, rest)| rest),
        'j' => {
            let (ordinal, rest) = number(rest, 3)?;
            let day = NaiveDate::from_yo_opt(
                fields.year.unwrap_or(1970),
                u32::try_from(ordinal).ok()?,
            )?;
            fields.month = Some(day.month());
            fields.day = Some(day.day());
            Some(rest)
        }
        '%' => rest.strip_prefix('%'),
        _ => None,
    }
}

/// Read an `hh:mm:ss` clock off the front of `rest` into `fields`.
fn read_clock<'t>(rest: &'t str, fields: &mut Fields) -> Option<&'t str> {
    let (hour, rest) = number(rest, 2)?;
    let rest = rest.strip_prefix(':')?;
    let (minute, rest) = number(rest, 2)?;
    let rest = rest.strip_prefix(':')?;
    let (second, rest) = number(rest, 2)?;
    fields.hour = Some(u32::try_from(hour).ok()?);
    fields.minute = Some(u32::try_from(minute).ok()?);
    fields.second = Some(u32::try_from(second).ok()?);
    Some(rest)
}

/// Read which half of the day the front of `rest` names, and what is left.
fn half_of_the_day(rest: &str) -> Option<(bool, &str)> {
    let opening = rest.get(..2)?;
    if opening.eq_ignore_ascii_case("AM") {
        return Some((false, rest.get(2..)?));
    }
    if opening.eq_ignore_ascii_case("PM") {
        return Some((true, rest.get(2..)?));
    }
    None
}

/// Read one of the `names` off the front of `rest`: its position in the list, and what is
/// left. The full name is looked for first, so the abbreviation never matches half of it.
fn named<'t>(rest: &'t str, names: &[(&str, &str)]) -> Option<(usize, &'t str)> {
    for (position, (full, short)) in names.iter().enumerate() {
        for name in [full, short] {
            if rest
                .get(..name.len())
                .is_some_and(|opening| opening.eq_ignore_ascii_case(name))
            {
                return Some((position, rest.get(name.len()..)?));
            }
        }
    }
    None
}

/// Read a number of up to `width` digits off the front of `rest`: the number, and what is
/// left. At least one digit, so a field the text does not carry reads as nothing.
fn number(rest: &str, width: usize) -> Option<(u64, &str)> {
    let digits: String = rest
        .chars()
        .take_while(char::is_ascii_digit)
        .take(width)
        .collect();
    if digits.is_empty() {
        return None;
    }
    Some((digits.parse().ok()?, rest.get(digits.len()..)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a text is read by the directives of its format, so a text this rendering wrote
    /// by a format is read back by that same format, and a text the format does not account
    /// for names no instant at all.
    ///
    /// The rows span the numeric and the named directives, the composite clock directives,
    /// the half of the day a 12-hour clock names, the fraction of a second at several scales,
    /// a literal in the format, and the texts that do not read as their format.
    #[test]
    fn a_text_is_read_by_the_directives_of_its_format() {
        // (the text, the format, the instant it names: `None` where it names none)
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            ("2024-03-02", "%Y-%m-%d", Some("2024-03-02 00:00:00.000")),
            ("2024/03/02", "%Y/%m/%d", Some("2024-03-02 00:00:00.000")),
            (
                "2024-03-02 06:07:08",
                "%Y-%m-%d %H:%i:%S",
                Some("2024-03-02 06:07:08.000"),
            ),
            (
                "2024-03-02 06:07:08",
                "%Y-%m-%d %T",
                Some("2024-03-02 06:07:08.000"),
            ),
            (
                "2024-03-02 06:07:08 PM",
                "%Y-%m-%d %r",
                Some("2024-03-02 18:07:08.000"),
            ),
            (
                "2024-03-02 12:00:00 AM",
                "%Y-%m-%d %r",
                Some("2024-03-02 00:00:00.000"),
            ),
            (
                "2024-03-02 06:07:08.123",
                "%Y-%m-%d %H:%i:%S.%f",
                Some("2024-03-02 06:07:08.123"),
            ),
            (
                "2024-03-02 06:07:08.5",
                "%Y-%m-%d %H:%i:%S.%f",
                Some("2024-03-02 06:07:08.500"),
            ),
            ("2 March 2024", "%e %M %Y", Some("2024-03-02 00:00:00.000")),
            ("2 Mar 2024", "%e %b %Y", Some("2024-03-02 00:00:00.000")),
            (
                "Saturday 2 March 2024",
                "%W %e %M %Y",
                Some("2024-03-02 00:00:00.000"),
            ),
            ("24-03-02", "%y-%m-%d", Some("2024-03-02 00:00:00.000")),
            ("2024 062", "%Y %j", Some("2024-03-02 00:00:00.000")),
            ("2024%", "%Y%%", Some("2024-01-01 00:00:00.000")),
            // The text does not read as the format: a separator the format does not write, a
            // field it does not account for, a day on no calendar, and no digits at all.
            ("2024-03-02", "%Y/%m/%d", None),
            ("2024-03-02 06:07:08", "%Y-%m-%d", None),
            ("2023-02-29", "%Y-%m-%d", None),
            ("not a date", "%Y-%m-%d", None),
        ];

        for (text, format, expected) in &cases {
            let actual = parsed_by(text, format).map(timestamp_text);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case ({text:?}, {format:?}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an ISO 8601 text names the instant its calendar fields state, whichever of the
    /// optional parts it writes, and every other text names no instant at all.
    ///
    /// The rows span the forms the standard writes — day alone, day and time either side of a
    /// `T` or a space, with and without seconds and fractional digits, with a `Z` and with a
    /// signed offset — and the texts that name no instant.
    #[test]
    fn an_iso8601_text_names_the_instant_its_fields_state() {
        // (the text, the timestamp it names: `None` where it names none)
        let cases: Vec<(&str, Option<&str>)> = vec![
            ("2024-01-02", Some("2024-01-02 00:00:00.000")),
            ("2024-01-02T03:04:05", Some("2024-01-02 03:04:05.000")),
            ("2024-01-02 03:04:05", Some("2024-01-02 03:04:05.000")),
            ("2024-01-02T03:04", Some("2024-01-02 03:04:00.000")),
            ("2024-01-02T03:04:05.123", Some("2024-01-02 03:04:05.123")),
            // The digits past the precision of the type are dropped, as a value of it
            // carries three.
            ("2024-01-02T03:04:05.123456", Some("2024-01-02 03:04:05.123")),
            ("2024-01-02T03:04:05Z", Some("2024-01-02 03:04:05.000")),
            ("2024-01-02T03:04:05+02:00", Some("2024-01-02 03:04:05.000")),
            ("2024-01-02T03:04:05-05:30", Some("2024-01-02 03:04:05.000")),
            ("  2024-01-02T03:04:05  ", Some("2024-01-02 03:04:05.000")),
            ("2024-02-29T00:00:00", Some("2024-02-29 00:00:00.000")),
            // 2023 is no leap year, so that day is on no calendar.
            ("2023-02-29", None),
            ("2024-13-02", None),
            ("2024-01-02T25:00:00", None),
            ("2024-01-02T03:04:05 somewhere", None),
            ("yesterday", None),
            ("", None),
        ];

        for (text, expected) in &cases {
            let actual = iso8601_instant(text).map(timestamp_text);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {text:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: each directive of the format renders the field of the instant it names, and a
    /// character that names no directive is written as itself.
    ///
    /// The rows span the directives Athena's reference lists for this function, an instant in
    /// each half of the day, and the formats that carry no directive at all.
    #[test]
    fn a_format_renders_the_fields_of_the_instant_it_names() {
        let morning = iso8601_instant("2024-01-02T03:04:05.123456").expect("an instant");
        let evening = iso8601_instant("2024-12-31T18:07:08").expect("an instant");

        // (the instant, the format, the text it renders)
        let cases: Vec<(NaiveDateTime, &str, &str)> = vec![
            (morning, "%Y-%m-%d", "2024-01-02"),
            (morning, "%Y", "2024"),
            (morning, "%y", "24"),
            (morning, "%c/%e", "1/2"),
            (morning, "%H:%i:%S", "03:04:05"),
            (morning, "%k:%i", "3:04"),
            (morning, "%h:%i %p", "03:04 AM"),
            (morning, "%l", "3"),
            (morning, "%r", "03:04:05 AM"),
            (morning, "%T", "03:04:05"),
            (morning, "%f", "123456"),
            (morning, "%j", "002"),
            (morning, "%M %b", "January Jan"),
            (morning, "%W %a", "Tuesday Tue"),
            (morning, "100%%", "100%"),
            (morning, "no directive at all", "no directive at all"),
            (evening, "%Y-%m-%d %H:%i:%S", "2024-12-31 18:07:08"),
            (evening, "%h:%i %p", "06:07 PM"),
            (evening, "%r", "06:07:08 PM"),
            (evening, "%j", "366"),
            (evening, "%v", "01"),
        ];

        for (instant, format, expected) in &cases {
            let actual = rendered_by(*instant, format);
            assert_eq!(
                actual, *expected,
                "case ({instant}, {format:?}): expected {expected:?}, got {actual:?}"
            );
        }
    }
}
