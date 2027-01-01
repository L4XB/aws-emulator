// SPDX-License-Identifier: CC0-1.0

//! The BUILT-IN FUNCTIONS of the engine a DB cluster RUNS, defined on the engine behind this
//! data plane.
//!
//! `ExecuteStatement` "runs a SQL statement against a database" of the cluster the call
//! addresses, so the statement is read in the dialect of the engine that cluster runs: a
//! function that engine's own reference documents as a built-in is a function the statement
//! may call, and the engine behind this data plane — which is neither of those products — has
//! none of them. This module is where they are given to it, and nothing else is: every value
//! below is computed by the engine, from this process's clock or from the DATABASE the call
//! addressed, and nothing from the statement's text.
//!
//! Three kinds live here:
//!
//! * the DATE AND TIME functions, which are the one table every surface of a cluster reads
//!   ([`::service_common::sql_dialect_time`]) — the cluster's engine endpoints serve exactly
//!   the same built-ins, so the two doors cannot disagree about which ones that cluster has;
//! * the SYSTEM INFORMATION functions that answer "which database am I in", whose value is
//!   the call's own `database` member and so belongs to this front end;
//! * `version()`, which answers which ENGINE the client is talking to — the version the
//!   cluster publishes, worded as that engine's own server words it
//!   ([`register_engine_version`]).
//!
//! This is also the ONE ENTRY POINT every other family's built-in is defined from, so a
//! connection carries exactly one family's at a time whenever the engine it serves is
//! answered: the STRING and DIGEST ones ([`super::text_builtins`]) and the one that WAITS
//! ([`super::sleep_builtin`]) are defined from here beside the two kinds above.
//!
//! A function belongs to a DIALECT: `DATABASE()` is the MySQL family's and no PostgreSQL
//! server has it, `current_database()` is PostgreSQL's and no MySQL server has it. So a call
//! of the OTHER family's function is refused as the engine refuses an undefined function, and
//! the caller is told it in the words of the engine the cluster runs
//! ([`super::Database::in_the_engines_words`]) — never in the backing engine's.

use ::rusqlite::functions::FunctionFlags;
use ::rusqlite::types::Value;
use ::rusqlite::Connection;
use ::service_common::sql_dialect_time::{
    self as dialect_time, SqlEngineFamily, UNDEFINED_FUNCTION_PREFIX,
};

use super::EngineFamily;

/// What a system-information function answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The DATABASE the statement runs against, under the name the cluster holds it by.
    Database,
    /// The SCHEMA an unqualified name is resolved in: `public` on PostgreSQL, which creates
    /// every database with it, and the database itself on MySQL, where a schema IS a
    /// database.
    Schema,
}

/// The system-information functions these engines define: the name a client calls, which
/// family defines it and what it answers.
///
/// Sources: the PostgreSQL documentation's "System Information Functions and Operators" —
/// `current_database()` ("name of current database") and `current_schema()` ("name of current
/// schema") — and the MySQL Reference Manual's "Information Functions": `DATABASE()` ("returns
/// the default (current) database name") and `SCHEMA()`, "a synonym for DATABASE()".
///
/// The function that answers WHICH BACKEND is serving the session is not one of these: its
/// value is the session's and not the connection's, so it is answered where the session is
/// known ([`super::postgres`]'s session values).
const INFORMATION_FUNCTIONS: &[(&str, SqlEngineFamily, Answer)] = &[
    (
        "current_database",
        SqlEngineFamily::PostgreSql,
        Answer::Database,
    ),
    (
        "current_schema",
        SqlEngineFamily::PostgreSql,
        Answer::Schema,
    ),
    ("database", SqlEngineFamily::MySql, Answer::Database),
    ("schema", SqlEngineFamily::MySql, Answer::Schema),
];

/// Whether `function` is one of the built-ins this module defines, whichever family defines
/// it — which is what admits it through the data plane's own function allow-list
/// ([`super::confine_to_data_plane`]), a call the family does not define being refused by the
/// definition itself rather than by that list.
#[must_use]
pub(super) fn is_engine_builtin(function: &str) -> bool {
    dialect_time::is_time_function(function)
        || function.eq_ignore_ascii_case(VERSION_FUNCTION)
        || function.eq_ignore_ascii_case(AURORA_VERSION_FUNCTION)
        || function.eq_ignore_ascii_case(SETTING_FUNCTION)
        || INFORMATION_FUNCTIONS
            .iter()
            .any(|(name, ..)| name.eq_ignore_ascii_case(function))
        || super::text_builtins::is_text_builtin(function)
        || super::sleep_builtin::is_sleep_builtin(function)
        || ARRAY_FUNCTIONS
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(function))
        || super::instant_fields::is_date_part(function)
}

/// The ARRAY functions PostgreSQL documents for asking how many elements a value of an array
/// type holds, with the number of arguments each takes: `cardinality(anyarray)`, "the total
/// number of elements in the array, or 0 if the array is empty", and `array_length(anyarray,
/// integer)`, "the length of the requested array dimension" ("Array Functions and Operators").
///
/// Only the PostgreSQL family has them; a call of one on a MySQL cluster is refused as that
/// engine refuses a function it does not have, by the definition itself.
const ARRAY_FUNCTIONS: &[(&str, i32)] = &[("cardinality", 1), ("array_length", 2)];

/// The function a client asks the server which ENGINE it is talking to with: `VERSION()` in
/// the MySQL Reference Manual's "Information Functions" ("the version of the MySQL server")
/// and `version()` in the PostgreSQL documentation's "System Information Functions" ("the
/// PostgreSQL server version"). Both families publish it, so it belongs to neither alone.
const VERSION_FUNCTION: &str = "version";

/// And the one it asks which AURORA release that engine is: `AURORA_VERSION()`, which the
/// Amazon Aurora User Guide documents as the function that "returns the Aurora version" of
/// the DB cluster — the release the cluster's own `EngineVersion` names after the community
/// version it is compatible with.
const AURORA_VERSION_FUNCTION: &str = "aurora_version";

/// Define `version()` and `aurora_version()` on `conn` for a cluster that publishes the
/// engine version `version`, as the engine that cluster runs answers them — and
/// `current_setting()`, the function that reads the same version as a configuration
/// parameter.
///
/// A cluster publishing NO version (one no control plane answered about) leaves the functions
/// undefined, because there is nothing for them to report: the statement is then refused as
/// the engine refuses a function it does not have, which is what every other unanswered fact
/// here leads to.
///
/// Called where a database's connection is opened and again when the control plane answers
/// what the cluster publishes ([`super::Database::publishes_engine_version`]).
pub(super) fn register_engine_version(
    conn: &Connection,
    engine: EngineFamily,
    version: &str,
    session: &super::session_settings::SessionSettings,
) -> ::rusqlite::Result<()> {
    if version.is_empty() {
        return Ok(());
    }
    register_setting_function(conn, engine, version, session)?;
    let answer = Value::Text(version_sentence(engine, version));
    conn.create_scalar_function(
        VERSION_FUNCTION,
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        move |_context| Ok(answer.clone()),
    )?;
    let answer = Value::Text(aurora_release(version).to_string());
    conn.create_scalar_function(
        AURORA_VERSION_FUNCTION,
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        move |_context| Ok(answer.clone()),
    )
}

/// What `version()` answers on `engine`, for a cluster publishing the engine version
/// `version`.
///
/// Each family answers what its own server answers, which is not the string the control plane
/// publishes:
///
/// * a MySQL server answers the COMMUNITY version it IS, in that product's three-part form.
///   An Aurora MySQL cluster publishes the community LINE it is compatible with, the marker,
///   and its own Aurora release (`8.0.mysql_aurora.3.10.3`) — so the server is that line, at
///   the patch level the published version names, which for an Aurora release is none; the
///   release itself is what `AURORA_VERSION()` answers instead. A published version naming no
///   Aurora release is a server version already, and is answered as published.
/// * a PostgreSQL server answers a SENTENCE: the banner every PostgreSQL surface of this
///   emulator answers with ([`::service_common::pg_session_parameters::version_banner`]), so
///   the cluster's HTTP door and its engine endpoints name one product, one version and one
///   build.
#[must_use]
pub(super) fn version_sentence(engine: EngineFamily, version: &str) -> String {
    match engine {
        EngineFamily::PostgreSql => {
            ::service_common::pg_session_parameters::version_banner(version)
        }
        EngineFamily::MySql => match version.split_once(AURORA_RELEASE_MARKER) {
            Some((line, _)) => format!("{line}{UNPUBLISHED_PATCH_LEVEL}"),
            None => version.to_string(),
        },
    }
}

/// What a server version carries where the published version names its LINE and no patch
/// level within it: the first release of that line.
const UNPUBLISHED_PATCH_LEVEL: &str = ".0";

/// The AURORA RELEASE a published engine version names.
///
/// An Aurora MySQL cluster publishes the community version it is compatible with, the marker
/// below, and then the Aurora release itself (`8.0.mysql_aurora.3.10.3`), so the release is
/// the part after that marker. A published version that names its release and nothing else
/// (the Aurora PostgreSQL form) IS that release.
#[must_use]
fn aurora_release(version: &str) -> &str {
    version
        .split_once(AURORA_RELEASE_MARKER)
        .map_or(version, |(_, release)| release)
}

/// What a published engine version writes between the community version and the Aurora
/// release in it.
const AURORA_RELEASE_MARKER: &str = ".mysql_aurora.";

/// The function a client reads one of the server's own CONFIGURATION PARAMETERS with:
/// `current_setting(<name>)` in the PostgreSQL documentation's "System Information
/// Functions", "the current value of the setting" — the function a client reads
/// `server_version` and the session's encoding, calendar style and time zone through. The
/// MySQL family has no function of that name.
const SETTING_FUNCTION: &str = "current_setting";

/// How a configuration parameter the server does not have is reported by the function that
/// was asked for it — the sentence every PostgreSQL surface of this emulator refuses one with
/// ([`::service_common::pg_session_parameters::unrecognized_parameter`]) — which is what
/// [`super::condition`] reads the condition off.
pub(super) const UNRECOGNIZED_SETTING_PREFIX: &str =
    ::service_common::pg_session_parameters::UNRECOGNIZED_PARAMETER_PREFIX;

/// The parameter whose value is the engine version the cluster publishes, and the one that
/// carries the same version as the NUMBER a client compares: both named where every
/// PostgreSQL surface of this emulator names them
/// ([`::service_common::pg_session_parameters`]).
const SERVER_VERSION_SETTING: &str =
    ::service_common::pg_session_parameters::SERVER_VERSION_PARAMETER;
const SERVER_VERSION_NUMBER_SETTING: &str =
    ::service_common::pg_session_parameters::SERVER_VERSION_NUMBER_PARAMETER;

/// Define `current_setting()` on `conn` for a cluster publishing the engine version
/// `version`.
///
/// Only the PostgreSQL family has the function, so a MySQL cluster leaves it undefined and
/// refuses a call of it as the engine refuses a function it does not have. What it answers is
/// what the SESSION has in force ([`super::session_settings::SessionSettings::in_force`]: its
/// own `SET`, then the parameters the cluster's DB cluster parameter group sets), the version
/// the CLUSTER publishes, and the parameters every PostgreSQL surface of this emulator holds
/// one value of ([`::service_common::pg_session_parameters`], which the cluster's own engine
/// endpoints answer from too); a parameter the server does not hold is
/// refused as PostgreSQL refuses one, unless the call asked for the missing value to be
/// answered as NULL — "if missing_ok is true … NULL is returned".
fn register_setting_function(
    conn: &Connection,
    engine: EngineFamily,
    version: &str,
    session: &super::session_settings::SessionSettings,
) -> ::rusqlite::Result<()> {
    if engine != EngineFamily::PostgreSql {
        return Ok(());
    }
    let server_version = version.to_string();
    let session = session.clone();
    conn.create_scalar_function(
        SETTING_FUNCTION,
        // The parameter's name, and whether a parameter the server does not hold is answered
        // as NULL rather than refused.
        -1,
        // NOT deterministic: the value of a call is what the SESSION holds for that parameter
        // now, which a `SET` of an earlier statement of the session may have changed.
        FunctionFlags::SQLITE_UTF8,
        move |context| {
            let named = match context.len() {
                1 | 2 => context.get::<String>(0)?,
                _ => {
                    return Err(::rusqlite::Error::UserFunctionError(
                        format!("{UNDEFINED_FUNCTION_PREFIX}{SETTING_FUNCTION}").into(),
                    ))
                }
            };
            let missing_is_null = context.len() == 2 && context.get::<bool>(1).unwrap_or(false);
            // What is IN FORCE for the parameter comes first: a `SET` of one of this session's
            // statements is what the next one reads back, and under it the configuration the
            // CLUSTER runs with — the parameters its DB cluster parameter group sets, which
            // are parameters of the server this door answers for
            // ([`super::session_settings`]).
            if let Some(held) = session.in_force(&named) {
                return Ok(Value::Text(held));
            }
            if named.eq_ignore_ascii_case(SERVER_VERSION_SETTING) {
                return Ok(Value::Text(server_version.clone()));
            }
            if named.eq_ignore_ascii_case(SERVER_VERSION_NUMBER_SETTING) {
                if let Some(number) =
                    ::service_common::pg_session_parameters::version_number(&server_version)
                {
                    return Ok(Value::Text(number.to_string()));
                }
            }
            match ::service_common::pg_session_parameters::session_parameter(&named) {
                Some(held) => Ok(Value::Text(held.to_string())),
                None if missing_is_null => Ok(Value::Null),
                None => Err(::rusqlite::Error::UserFunctionError(
                    ::service_common::pg_session_parameters::unrecognized_parameter(&named)
                        .into(),
                )),
            }
        },
    )
}

/// Define every built-in of the engine `engine` on `conn`, for a connection serving the
/// database `database` (empty for the one a call that names none addresses).
///
/// Called where a database's connection is opened and again when the control plane answers
/// which engine the cluster runs ([`super::Database::runs_engine`]): defining a function again
/// replaces the previous definition, so a connection carries exactly one family's built-ins at
/// a time.
pub(super) fn register_engine_builtins(
    conn: &Connection,
    engine: EngineFamily,
    database: &str,
    deadline: &super::sleep_builtin::StatementDeadline,
    session: &super::session_settings::SessionSettings,
) -> ::rusqlite::Result<()> {
    // The clock readings that are the session's own LOCAL time are read in the zone the
    // SESSION holds, which a `SET TIME ZONE` of one of its statements changes; the ones whose
    // names say they are UTC are not moved by it
    // ([`::service_common::sql_dialect_time::register_time_functions_in_zone`]).
    let zone_of_statement = session.clone();
    dialect_time::register_time_functions_in_zone(
        conn,
        move || Some(engine.dialect()),
        move || zone_of_statement.zone(),
    )?;
    super::text_builtins::register_text_builtins(conn, engine)?;
    super::sleep_builtin::register_sleep_builtin(conn, engine, deadline)?;
    // And the WRITER of an instant a statement writes out as text, which is written in the
    // zone the session holds too ([`super::postgres::zoned_instant_writer`]).
    let zone_of_value = session.clone();
    conn.create_scalar_function(
        super::postgres::zoned_instant_writer(),
        1,
        FunctionFlags::SQLITE_UTF8,
        move |context| Ok(zoned_instant(context.get_raw(0), &zone_of_value.zone())),
    )?;
    // ... and the READER of one a statement WRITES, which names an instant against that same
    // zone where the text it is written in carries none
    // ([`super::postgres::instant_input_reader`]).
    let zone_of_input = session.clone();
    conn.create_scalar_function(
        super::postgres::instant_input_reader(),
        1,
        FunctionFlags::SQLITE_UTF8,
        move |context| Ok(instant_input(context.get_raw(0), &zone_of_input.zone())),
    )?;
    // And the FIELD a statement takes out of a date and time, which is a field of the instant
    // as the SESSION's clock reads it ([`super::instant_fields`]). PostgreSQL's own function;
    // the MySQL family has none of that name, so a call of it there is refused as the engine
    // refuses a function it does not have.
    let zone_of_field = session.clone();
    let dialect = engine.dialect();
    conn.create_scalar_function(
        super::instant_fields::DATE_PART_FUNCTION,
        2,
        FunctionFlags::SQLITE_UTF8,
        move |context| {
            if dialect != SqlEngineFamily::PostgreSql {
                return Err(::rusqlite::Error::UserFunctionError(
                    format!(
                        "{UNDEFINED_FUNCTION_PREFIX}{}",
                        super::instant_fields::DATE_PART_FUNCTION
                    )
                    .into(),
                ));
            }
            let field = context.get::<String>(0).unwrap_or_default();
            let written = match context.get_raw(1) {
                ::rusqlite::types::ValueRef::Null => return Ok(Value::Null),
                ::rusqlite::types::ValueRef::Text(bytes)
                | ::rusqlite::types::ValueRef::Blob(bytes) => {
                    String::from_utf8_lossy(bytes).into_owned()
                }
                ::rusqlite::types::ValueRef::Integer(number) => number.to_string(),
                ::rusqlite::types::ValueRef::Real(number) => number.to_string(),
            };
            match super::instant_fields::field_of(&field, &written, &zone_of_field.zone()) {
                Ok(Some(value)) => Ok(Value::Real(value)),
                Ok(None) => Ok(Value::Null),
                Err(refusal) => Err(::rusqlite::Error::UserFunctionError(refusal.into())),
            }
        },
    )?;
    // And the ARRAY functions of that family ([`ARRAY_FUNCTIONS`]): this data plane holds an
    // array as the JSON document of its elements, so how many elements a value holds is read
    // off that document rather than from anything the statement says.
    for (name, arguments) in ARRAY_FUNCTIONS {
        let name = *name;
        let dialect = engine.dialect();
        conn.create_scalar_function(
            name,
            *arguments,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            move |context| {
                if dialect != SqlEngineFamily::PostgreSql {
                    return Err(::rusqlite::Error::UserFunctionError(
                        format!("{UNDEFINED_FUNCTION_PREFIX}{name}").into(),
                    ));
                }
                let held = elements_of(context.get_raw(0));
                Ok(match context.len() {
                    // `array_length` is asked for ONE dimension: the first is the one a
                    // one-dimensional value has, and every other dimension of it is none —
                    // "returns NULL … if the dimension does not exist".
                    2 => match (held, context.get::<i64>(1).unwrap_or_default()) {
                        (Some(elements), 1) if !elements.is_empty() => {
                            Value::Integer(elements.len() as i64)
                        }
                        _ => Value::Null,
                    },
                    // `cardinality` counts every element the value holds, which for a nested
                    // value is the elements of its own arrays.
                    _ => match held {
                        Some(elements) => Value::Integer(counted(&elements)),
                        None => Value::Null,
                    },
                })
            },
        )?;
    }
    for (name, family, answer) in INFORMATION_FUNCTIONS {        let name = *name;
        let family = *family;
        let answer = *answer;
        // The value is the DATABASE the call addressed, resolved once here: it is a fact of
        // the connection, not of the statement.
        let value = information_value(answer, family, database);
        let dialect = engine.dialect();
        conn.create_scalar_function(
            name,
            0,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            move |_context| {
                if dialect != family {
                    return Err(::rusqlite::Error::UserFunctionError(
                        format!("{UNDEFINED_FUNCTION_PREFIX}{name}").into(),
                    ));
                }
                Ok(value.clone())
            },
        )?;
    }
    Ok(())
}

/// The ELEMENTS a value of an array type holds, read off the JSON document this data plane
/// holds an array as, and `None` for a value that is no array at all — which is what the array
/// functions above answer NULL for, there being no array to measure.
fn elements_of(value: ::rusqlite::types::ValueRef<'_>) -> Option<Vec<::serde_json::Value>> {
    let text = match value {
        ::rusqlite::types::ValueRef::Text(bytes) | ::rusqlite::types::ValueRef::Blob(bytes) => {
            String::from_utf8_lossy(bytes).into_owned()
        }
        _ => return None,
    };
    match ::serde_json::from_str::<::serde_json::Value>(&text) {
        Ok(::serde_json::Value::Array(elements)) => Some(elements),
        _ => None,
    }
}

/// How many elements `elements` holds in all: the elements of a nested value's own arrays,
/// which is what `cardinality` counts.
///
/// Bounded by the parse that produced the document, whose own nesting limit is what bounds
/// this walk — the same bound the array OUTPUT format relies on (`crate::state::array_output`).
fn counted(elements: &[::serde_json::Value]) -> i64 {
    elements
        .iter()
        .map(|element| match element {
            ::serde_json::Value::Array(nested) => counted(nested),
            _ => 1,
        })
        .sum()
}

/// The LOCAL date and time a written value carries and the OFFSET written after it, and `""`
/// for a value that carries none.
///
/// The offset is looked for in the TIME part alone — the part after the separator between the
/// date and the clock — so the `-` of a date is never read as the sign of an offset, and a
/// value that is a date alone carries no offset at all.
/// ISO 8601's `Z` is the offset it names, UTC.
pub(super) fn split_written_offset(written: &str) -> (&str, &str) {    let Some(clock_at) = written
        .char_indices()
        .find(|(_, character)| *character == ' ' || character.eq_ignore_ascii_case(&'T'))
        .map(|(index, character)| index + character.len_utf8())
    else {
        return (written, "");
    };
    let time = &written[clock_at..];
    if let Some(without) = time.strip_suffix(['Z', 'z']) {
        return (&written[..clock_at + without.len()], UTC_DESIGNATOR);
    }
    let (clock, offset) = dialect_time::split_offset(time);
    (&written[..clock_at + clock.len()], offset)
}

/// The offset ISO 8601's `Z` names, as this module's reading of an offset writes one.
const UTC_DESIGNATOR: &str = "+00";

/// The INSTANT the input `value` names, held as the UTC text this data plane keeps instants
/// in.
///
/// A `timestamp with time zone` holds an instant, and input that carries NO zone names one
/// only against the session's own: PostgreSQL reads such a value "in the current time zone"
/// ("Date/Time Types"), so the text `2026-03-04 23:45:00` written in a session five and a half
/// hours ahead of UTC is the instant `2026-03-04 18:15:00+00`. Input that DOES carry a zone
/// names its instant by itself, whatever the session holds, and is held as the same instant.
///
/// Input that is no date and time at all is held as it stands: nothing here decides what such
/// a value means, and the type's own reading of it is not this function's to refuse.
fn instant_input(value: ::rusqlite::types::ValueRef<'_>, zone: &str) -> Value {
    let written = match value {
        ::rusqlite::types::ValueRef::Null => return Value::Null,
        ::rusqlite::types::ValueRef::Text(bytes) | ::rusqlite::types::ValueRef::Blob(bytes) => {
            String::from_utf8_lossy(bytes).into_owned()
        }
        ::rusqlite::types::ValueRef::Integer(number) => return Value::Integer(number),
        ::rusqlite::types::ValueRef::Real(number) => return Value::Real(number),
    };
    let text = written.trim();
    let (local, offset) = split_written_offset(text);
    let Some(seconds) = dialect_time::epoch_seconds_of(local) else {
        return Value::Text(written);
    };
    // The zone the input is read against: the one it carries, and the SESSION's where it
    // carries none.
    let read_in = match offset.is_empty() {
        true => zone,
        false => offset,
    };
    let instant = seconds as f64 - f64::from(dialect_time::zone_offset_seconds(read_in, seconds as f64))
        + fraction_of(local);
    Value::Text(at_its_own_precision(
        &dialect_time::postgres_timestamp_text_in_zone(instant, dialect_time::UTC_ZONE),
        local,
    ))
}

/// The INSTANT `value` names, written out in the time zone `zone`.
///
/// PostgreSQL stores a `timestamp with time zone` as an instant and RENDERS it in the
/// session's own zone — "when a timestamp with time zone value is output, it is always
/// converted from UTC to the current timezone zone" ("Date/Time Types") — so a statement that
/// writes one out as text gets the session's zone and not the zone it was written in. The
/// instant itself is read from the value the database holds ([`dialect_time::split_offset`]
/// and [`dialect_time::epoch_seconds_of`], the one reading of a written date and time this
/// tree has) and re-stated in `zone` by the same module the clock readings go through.
///
/// A value that is no date and time at all is answered as it stands: nothing here decides
/// what such a value means.
fn zoned_instant(value: ::rusqlite::types::ValueRef<'_>, zone: &str) -> Value {
    let held = match value {
        ::rusqlite::types::ValueRef::Null => return Value::Null,
        ::rusqlite::types::ValueRef::Text(bytes) | ::rusqlite::types::ValueRef::Blob(bytes) => {
            String::from_utf8_lossy(bytes).into_owned()
        }
        ::rusqlite::types::ValueRef::Integer(number) => number.to_string(),
        ::rusqlite::types::ValueRef::Real(number) => number.to_string(),
    };
    let written = held.trim();
    let (local, offset) = split_written_offset(written);
    let Some(seconds) = dialect_time::epoch_seconds_of(local) else {
        return Value::Text(held);
    };
    // The value's own offset is where it stands: a value the database holds without one is
    // the UTC the engine behind this data plane keeps instants in.
    let from_utc = dialect_time::zone_offset_seconds(offset, seconds as f64);
    let instant = seconds as f64 - f64::from(from_utc) + fraction_of(local);
    Value::Text(at_its_own_precision(
        &dialect_time::postgres_timestamp_text_in_zone(instant, zone),
        local,
    ))
}

/// The fraction of a second the written date and time `local` carries, and none where it
/// carries no fraction at all.
pub(super) fn fraction_of(local: &str) -> f64 {
    local
        .split_once('.')
        .map(|(_, fraction)| format!("0.{fraction}"))
        .and_then(|fraction| fraction.parse::<f64>().ok())
        .unwrap_or_default()
}

/// `rendered` with the fractional seconds the SOURCE value carried, which is the precision
/// PostgreSQL prints a value at: it writes the digits the value has and no trailing zeros, so
/// a whole second carries no fraction at all.
fn at_its_own_precision(rendered: &str, local: &str) -> String {
    let (time, offset) = split_written_offset(rendered);
    let Some((clock, fraction)) = time.split_once('.') else {
        return rendered.to_string();
    };
    // The digits the source carried bound what is printed: a value the database holds to the
    // second prints none, and one holding a fraction prints it with its trailing zeros
    // dropped, as the server does.
    let carried = local.split_once('.').map_or(0, |(_, digits)| digits.len());
    let kept = fraction
        .get(..carried.min(fraction.len()))
        .unwrap_or_default()
        .trim_end_matches('0');
    match kept.is_empty() {
        true => format!("{clock}{offset}"),
        false => format!("{clock}.{kept}{offset}"),
    }
}

/// The value a system-information function of `family` answers with on a connection serving
/// `database`.///
/// A MySQL session that has selected no database answers NULL for `DATABASE()` — "returns
/// NULL if there is no default database" — which is the position a call that names none is in
/// on that family, and a MySQL SCHEMA *is* a database, so `SCHEMA()` answers the same name.
/// PostgreSQL always has a current database: a call that names none addresses the cluster's
/// own default one, which is the database this front end reports as the catalog a relation
/// belongs to ([`super::postgres::catalog_name`]), so the two answer one name; and its
/// `current_schema()` is the schema every database is created with.
fn information_value(answer: Answer, family: SqlEngineFamily, database: &str) -> Value {
    match (answer, family) {
        (Answer::Schema, SqlEngineFamily::PostgreSql) => {
            Value::Text(super::postgres::PUBLIC_SCHEMA.to_string())
        }
        (_, SqlEngineFamily::PostgreSql) => {
            Value::Text(super::postgres::catalog_name(database).to_string())
        }
        (_, SqlEngineFamily::MySql) => match database.is_empty() {
            true => Value::Null,
            false => Value::Text(database.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the table below: the case, the engine the cluster runs, the database the
    /// call addressed, the call, and what it must answer — `None` for a call that must be
    /// refused.
    type Row = (
        &'static str,
        EngineFamily,
        &'static str,
        &'static str,
        Option<&'static str>,
    );

    /// RULE: a statement may call the built-ins of the engine the cluster RUNS — the clock
    /// functions and the "which database am I in" functions of that family — and a call of the
    /// other family's is refused as the engine refuses a function it does not have.
    ///
    /// The rows span both families and both kinds of built-in, and the database the connection
    /// serves is the value the information functions answer.
    #[test]
    fn a_statement_calls_the_builtins_of_the_engine_the_cluster_runs() {
        let rows: &[Row] = &[
            (
                "PostgreSQL's own name for the current database",
                EngineFamily::PostgreSql,
                "appdb",
                "SELECT current_database()",
                Some("appdb"),
            ),
            (
                "PostgreSQL's current schema",
                EngineFamily::PostgreSql,
                "appdb",
                "SELECT current_schema()",
                Some("public"),
            ),
            (
                "MySQL's own name for the current database",
                EngineFamily::MySql,
                "appdb",
                "SELECT DATABASE()",
                Some("appdb"),
            ),
            (
                "MySQL's synonym for it",
                EngineFamily::MySql,
                "appdb",
                "SELECT SCHEMA()",
                Some("appdb"),
            ),
            (
                "MySQL's information function on a PostgreSQL cluster",
                EngineFamily::PostgreSql,
                "appdb",
                "SELECT DATABASE()",
                None,
            ),
            (
                "PostgreSQL's information function on a MySQL cluster",
                EngineFamily::MySql,
                "appdb",
                "SELECT current_database()",
                None,
            ),
            (
                "the MySQL clock built-in on a MySQL cluster",
                EngineFamily::MySql,
                "appdb",
                "SELECT CAST(length(UTC_TIMESTAMP(6)) AS TEXT)",
                Some("26"),
            ),
            (
                "the MySQL clock built-in on a PostgreSQL cluster",
                EngineFamily::PostgreSql,
                "appdb",
                "SELECT UTC_TIMESTAMP(6)",
                None,
            ),
        ];
        for (case, engine, database, sql, expected) in rows {
            let conn = Connection::open_in_memory().expect("the engine opens");
            register_engine_builtins(&conn, *engine, database, &Default::default(), &Default::default())
                .expect("the built-ins define");
            let answered: ::rusqlite::Result<Option<String>> =
                conn.query_row(sql, [], |row| row.get(0));
            match expected {
                Some(value) => assert_eq!(
                    answered.as_ref().ok().cloned().flatten().as_deref(),
                    Some(*value),
                    "case {case:?}: expected {value:?} from {sql:?}, got {answered:?}"
                ),
                None => {
                    let error = answered
                        .as_ref()
                        .err()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    assert!(
                        error.contains(UNDEFINED_FUNCTION_PREFIX),
                        "case {case:?}: expected the engine's undefined-function sentence from \
                         {sql:?}, got {answered:?}"
                    );
                }
            }
        }

        // A MySQL session that selected no database has none to report, which is the position
        // a call naming no `database` is in; a PostgreSQL one always has a current database —
        // the cluster's own default, which is the catalog this front end reports.
        let conn = Connection::open_in_memory().expect("the engine opens");
        register_engine_builtins(&conn, EngineFamily::MySql, "", &Default::default(), &Default::default())
            .expect("the built-ins define");
        let answered: Option<String> = conn
            .query_row("SELECT DATABASE()", [], |row| row.get(0))
            .expect("the function answers");
        assert_eq!(
            answered, None,
            "case \"a call that named no database\": expected no database, got {answered:?}"
        );
        let conn = Connection::open_in_memory().expect("the engine opens");
        register_engine_builtins(&conn, EngineFamily::PostgreSql, "", &Default::default(), &Default::default())
            .expect("the built-ins define");
        let answered: Option<String> = conn
            .query_row("SELECT current_database()", [], |row| row.get(0))
            .expect("the function answers");
        assert_eq!(
            answered.as_deref(),
            Some(super::super::postgres::catalog_name("")),
            "case \"a PostgreSQL call that named no database\": expected the cluster's own \
             default database, got {answered:?}"
        );
    }

    /// RULE: a statement may ask the server which ENGINE it is talking to, and the answer is
    /// the version the CLUSTER publishes, worded as that engine's own server words it — a
    /// MySQL server the community version it is, in that product's three-part form, and a
    /// PostgreSQL server its banner, naming the product and the version before the platform
    /// it was built for. A cluster that publishes no version has nothing to report, so the
    /// function is not defined at all.
    ///
    /// The rows differ along the family, along the FORM the published version takes (an
    /// Aurora MySQL release train, an Aurora PostgreSQL version, a bare community version)
    /// and along the release within it.
    #[test]
    fn a_statement_asks_the_server_which_engine_it_is_talking_to() {
        // (case, the engine the cluster runs, the version it publishes, what `version()`
        //  answers, what `aurora_version()` answers)
        let rows: &[(&str, EngineFamily, &str, &str, &str)] = &[
            (
                "an Aurora MySQL release train",
                EngineFamily::MySql,
                "8.0.mysql_aurora.3.10.3",
                "8.0.0",
                "3.10.3",
            ),
            (
                "an older Aurora MySQL release train",
                EngineFamily::MySql,
                "5.7.mysql_aurora.2.11.6",
                "5.7.0",
                "2.11.6",
            ),
            (
                "a version that names no Aurora release of its own",
                EngineFamily::MySql,
                "8.0.39",
                "8.0.39",
                "8.0.39",
            ),
            (
                "an Aurora PostgreSQL version",
                EngineFamily::PostgreSql,
                "17.9",
                "PostgreSQL 17.9 on ",
                "17.9",
            ),
            (
                "an earlier Aurora PostgreSQL line",
                EngineFamily::PostgreSql,
                "13.21",
                "PostgreSQL 13.21 on ",
                "13.21",
            ),
        ];
        // ONE connection for every row: defining a function again replaces the previous
        // definition, so the connection carries exactly the row's own built-ins.
        let conn = Connection::open_in_memory().expect("the engine opens");
        for (case, engine, published, reports, release) in rows {
            register_engine_builtins(&conn, *engine, "appdb", &Default::default(), &Default::default())
                .expect("the built-ins define");
            register_engine_version(&conn, *engine, published, &Default::default())
                .expect("the version defines");
            let answered: String = conn
                .query_row("SELECT version()", [], |row| row.get(0))
                .expect("the function answers");
            assert!(
                answered.starts_with(reports),
                "case {case:?}: expected version() to report {reports:?}, got {answered:?}"
            );
            let answered: String = conn
                .query_row("SELECT aurora_version()", [], |row| row.get(0))
                .expect("the function answers");
            assert_eq!(
                answered, *release,
                "case {case:?}: expected aurora_version() to report the Aurora release \
                 {release:?}, got {answered:?}"
            );
        }

        // A cluster no control plane answered about publishes no version, so there is
        // nothing for either function to report and neither is defined.
        let conn = Connection::open_in_memory().expect("the engine opens");
        register_engine_builtins(&conn, EngineFamily::PostgreSql, "appdb", &Default::default(), &Default::default())
            .expect("the built-ins define");
        register_engine_version(&conn, EngineFamily::PostgreSql, "", &Default::default())
            .expect("nothing is defined");
        for sql in ["SELECT version()", "SELECT aurora_version()"] {
            let answered: ::rusqlite::Result<String> = conn.query_row(sql, [], |row| row.get(0));
            assert!(
                answered.is_err(),
                "case \"a cluster that publishes no version\": expected {sql:?} to be refused, \
                 got {answered:?}"
            );
        }
    }

    /// RULE: a PostgreSQL server also reports its version as a CONFIGURATION PARAMETER — the
    /// text of it under `server_version` and the integer a client compares under
    /// `server_version_num` — beside the parameters every session of it holds; a parameter
    /// the server does not hold is refused, unless the call asked for a missing one to be
    /// answered as NULL. The MySQL family has no such function.
    ///
    /// The rows differ along the parameter asked for, along whether the server holds it, and
    /// along the family that defines the function at all.
    #[test]
    fn a_statement_reads_the_servers_own_configuration_parameters() {
        let conn = Connection::open_in_memory().expect("the engine opens");
        let session = super::super::session_settings::SessionSettings::default();
        register_engine_builtins(&conn, EngineFamily::PostgreSql, "appdb", &Default::default(), &session)
            .expect("the built-ins define");
        register_engine_version(&conn, EngineFamily::PostgreSql, "17.9", &session)
            .expect("the version defines");

        // (case, the parameter, the value the server holds for it)
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("the version itself", "server_version", Some("17.9")),
            (
                "the same version as the number a client compares",
                "server_version_num",
                Some("170009"),
            ),
            ("the encoding the server serves", "server_encoding", Some("UTF8")),
            ("the calendar style of its dates", "DateStyle", Some("ISO, MDY")),
            ("the zone its clock reads in", "TimeZone", Some("UTC")),
            (
                "a parameter named in another case, which a parameter's name is read in",
                "TIMEZONE",
                Some("UTC"),
            ),
            ("a parameter the server does not hold", "nothing_like_this", None),
        ];
        for (case, named, held) in rows {
            let answered: ::rusqlite::Result<String> =
                conn.query_row("SELECT current_setting(?1)", [named], |row| row.get(0));
            match held {
                Some(value) => assert_eq!(
                    answered.as_deref().ok(),
                    Some(*value),
                    "case {case:?}: expected current_setting({named:?}) to answer {value:?}, \
                     got {answered:?}"
                ),
                None => {
                    let error = answered
                        .as_ref()
                        .err()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    assert!(
                        error.contains(UNRECOGNIZED_SETTING_PREFIX),
                        "case {case:?}: expected the server's own refusal of a parameter it \
                         does not hold, got {answered:?}"
                    );
                    // ... and the form that asks for a missing parameter to be answered as
                    // NULL is answered with one.
                    let answered: Option<String> = conn
                        .query_row("SELECT current_setting(?1, TRUE)", [named], |row| row.get(0))
                        .expect("the function answers");
                    assert_eq!(
                        answered, None,
                        "case {case:?}: expected a missing parameter to be answered as NULL, \
                         got {answered:?}"
                    );
                }
            }
        }

        // Only PostgreSQL has the function: a MySQL cluster's connection does not define it
        // at all, so a statement calling it is refused as the engine refuses a function it
        // does not have.
        let conn = Connection::open_in_memory().expect("the engine opens");
        register_engine_builtins(&conn, EngineFamily::MySql, "appdb", &Default::default(), &Default::default())
            .expect("the built-ins define");
        register_engine_version(&conn, EngineFamily::MySql, "8.0.mysql_aurora.3.10.3", &Default::default())
            .expect("the version defines");
        let answered: ::rusqlite::Result<String> =
            conn.query_row("SELECT current_setting('server_version')", [], |row| {
                row.get(0)
            });
        assert!(
            answered.is_err(),
            "case \"the PostgreSQL setting function on a MySQL cluster\": expected it to be \
             refused, got {answered:?}"
        );
    }
}
