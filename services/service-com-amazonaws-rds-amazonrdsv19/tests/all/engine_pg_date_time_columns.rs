// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PostgreSQL DATE AND TIME TYPES a published engine endpoint serves,
//! over the two doors a value of one of them goes through: a CAST, and a COLUMN declared with
//! the type.
//!
//! The rules under test:
//!
//! * a value of `timestamp with time zone` is the INSTANT its text denotes — read against the
//!   offset the text carries, or against the session's own zone where it states none — so the
//!   same instant written at any offset is one stored value, which every read of it renders in
//!   the zone the READING session reads the clock in, and which an ordering over the column
//!   orders by;
//! * a value of one of the zone-less types carries the fields its own type names out of the text
//!   it was given: a `date` the day, a `time` the time of day, a `timestamp` both and no zone;
//! * and a column of one of the types is DESCRIBED under that type, which is what a driver picks
//!   its decoder by, while a value the type cannot read is refused rather than stored as text.
//!
//! Each table spans what its rule generalises over — the offset the text carries, the zone the
//! session reads in, the door the value goes through and which type it is — rather than one
//! recorded statement.

use crate::db_instance_engine_endpoint::{
    available_instance, postgres_login, PostgresSession, Rows, Transport,
};
use crate::db_instances::emulator;

/// The master user every instance here is created with, and its test password — the suite's
/// own, as every engine-endpoint suite has.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";
/// The `DBName` every instance here is created with.
const DATABASE: &str = "appdb";

/// The `pg_type` OIDs the row description carries for the columns asserted below.
const TIMESTAMPTZ_OID: i32 = 1184;
const TIMESTAMP_OID: i32 = 1114;
const DATE_OID: i32 = 1082;
const TIME_OID: i32 = 1083;

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// A PostgreSQL instance with a session open on its published endpoint.
async fn postgres_session(
    identifier: &str,
) -> (smithy_server_runtime::MultiServiceRouter, PostgresSession) {
    let router = emulator();
    let (address, port) = available_instance(
        &router,
        identifier,
        "postgres",
        &params!["EngineVersion" => "16.4"],
    )
    .await;
    let session = postgres_login(
        &address,
        port,
        Transport::Tls,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .expect("the master user must be admitted");
    (router, session)
}

/// The rows a statement answered with, which it has to answer at all.
async fn rows(session: &mut PostgresSession, sql: &str) -> Rows {
    session
        .query(sql)
        .await
        .unwrap_or_else(|refusal| panic!("{sql:?} must run, got {refusal:?}"))
}

/// The one value a statement answered, and the type its column was described under.
async fn read(session: &mut PostgresSession, sql: &str) -> (Option<String>, Option<i32>) {
    let answer = rows(session, sql).await;
    (
        answer.only().map(str::to_string),
        answer.type_oids.first().copied(),
    )
}

#[tokio::test]
async fn a_timestamptz_column_holds_the_instant_its_text_denotes() {
    let (_router, mut session) = postgres_session("emu-pg-tstz-column").await;
    rows(&mut session, "CREATE TABLE moments (id int, at timestamptz)").await;
    // (case, the text the row is written with, the value the column reports in a UTC session)
    //
    // Every row of this table is written through the column and read back WITHOUT a cast: what
    // the column holds is the instant, so the offset the client wrote it at is not what comes
    // back.
    let written: &[(&str, &str, &str)] = &[
        (
            "an instant written at another offset",
            "2024-06-01 12:00:00-07",
            "2024-06-01 19:00:00+00",
        ),
        (
            "the same instant written at UTC",
            "2024-06-01 19:00:00+00",
            "2024-06-01 19:00:00+00",
        ),
        (
            "the same instant written with the Z designator",
            "2024-06-01T19:00:00Z",
            "2024-06-01 19:00:00+00",
        ),
        (
            "the same instant written at a half-hour offset",
            "2024-06-02 00:30:00+05:30",
            "2024-06-01 19:00:00+00",
        ),
        (
            // Text that states no offset is a local time of the writing session's own zone.
            "text with no offset at all",
            "2024-06-01 19:00:00",
            "2024-06-01 19:00:00+00",
        ),
        (
            "a fraction of a second, which the value keeps",
            "2024-06-01 19:00:00.25-00",
            "2024-06-01 19:00:00.25+00",
        ),
        (
            "a date alone, which is that day's midnight",
            "2024-06-01",
            "2024-06-01 00:00:00+00",
        ),
    ];
    for (index, (case, text, expected)) in written.iter().enumerate() {
        let id = index + 1;
        rows(
            &mut session,
            &format!("INSERT INTO moments (id, at) VALUES ({id}, '{text}')"),
        )
        .await;
        let (value, oid) = read(
            &mut session,
            &format!("SELECT at FROM moments WHERE id = {id}"),
        )
        .await;
        assert_eq!(
            value.as_deref(),
            Some(*expected),
            "case {case:?}: expected {expected:?}, got {value:?}"
        );
        assert_eq!(
            oid,
            Some(TIMESTAMPTZ_OID),
            "case {case:?}: expected the column to be described under the timestamptz type, \
             got {oid:?}"
        );
    }

    // ... and a value a DRIVER bound as a parameter, which is the other way a row is written.
    session
        .query_with_params(
            "INSERT INTO moments (id, at) VALUES (100, $1)",
            &["2024-06-01 12:00:00-07"],
        )
        .await
        .expect("the bound row must be written");
    let (value, _) = read(&mut session, "SELECT at FROM moments WHERE id = 100").await;
    assert_eq!(
        value.as_deref(),
        Some("2024-06-01 19:00:00+00"),
        "a bound value must be held as the instant it denotes, got {value:?}"
    );

    // The ORDERING over the column is the ordering of the instants, and not of the texts the
    // rows were written with: read at their own offsets these three are in one order, and as
    // instants in another.
    rows(&mut session, "DELETE FROM moments").await;
    for (id, text) in [
        (1, "2024-06-01 12:00:00-07"),
        (2, "2024-06-01 15:00:00+00"),
        (3, "2024-06-01 23:00:00+05:30"),
    ] {
        rows(
            &mut session,
            &format!("INSERT INTO moments (id, at) VALUES ({id}, '{text}')"),
        )
        .await;
    }
    let ordered = rows(&mut session, "SELECT id FROM moments ORDER BY at").await;
    let ordered: Vec<Option<String>> = ordered
        .rows
        .iter()
        .map(|row| row.first().cloned().flatten())
        .collect();
    assert_eq!(
        ordered,
        vec![
            Some("2".to_string()),
            Some("3".to_string()),
            Some("1".to_string()),
        ],
        "an ordering over the column must order the rows by the instant each holds, got \
         {ordered:?}"
    );

    // And the ZONE is the READING session's: the stored rows are untouched, and a session that
    // reads the clock in another zone reads the same instants at that zone's own offsets.
    rows(&mut session, "SET TIME ZONE 'America/Los_Angeles'").await;
    for (case, id, expected) in [
        ("an instant under daylight saving", 1, "2024-06-01 12:00:00-07"),
        ("another instant of the same day", 2, "2024-06-01 08:00:00-07"),
    ] {
        let (value, oid) = read(
            &mut session,
            &format!("SELECT at FROM moments WHERE id = {id}"),
        )
        .await;
        assert_eq!(
            value.as_deref(),
            Some(expected),
            "case {case:?}: expected {expected:?}, got {value:?}"
        );
        assert_eq!(
            oid,
            Some(TIMESTAMPTZ_OID),
            "case {case:?}: the column keeps its own type, got {oid:?}"
        );
    }
    // ... which is the same instant it was: a session back on UTC reads what it read before.
    rows(&mut session, "SET TIME ZONE 'UTC'").await;
    let (value, _) = read(&mut session, "SELECT at FROM moments WHERE id = 1").await;
    assert_eq!(
        value.as_deref(),
        Some("2024-06-01 19:00:00+00"),
        "the stored instant must be unchanged by a reading session's zone, got {value:?}"
    );
}

#[tokio::test]
async fn a_column_of_a_zone_less_type_holds_the_fields_that_type_names() {
    let (_router, mut session) = postgres_session("emu-pg-zoneless-columns").await;
    rows(
        &mut session,
        "CREATE TABLE marks (id int, day date, clock time, both timestamp)",
    )
    .await;
    // (case, the column, its type's OID, the text written, the value the column reports)
    let cases: &[(&str, &str, i32, &str, &str)] = &[
        (
            "a date written as a date",
            "day",
            DATE_OID,
            "2024-06-01",
            "2024-06-01",
        ),
        (
            "a date written with a time of day it does not hold",
            "day",
            DATE_OID,
            "2024-06-01 23:30:00",
            "2024-06-01",
        ),
        (
            "a date written with an offset it does not hold either",
            "day",
            DATE_OID,
            "2024-06-01 23:30:00-07",
            "2024-06-01",
        ),
        (
            "a time of day written on its own",
            "clock",
            TIME_OID,
            "12:30:45",
            "12:30:45",
        ),
        (
            "a time of day written with a date it does not hold",
            "clock",
            TIME_OID,
            "2024-06-01 12:30:45",
            "12:30:45",
        ),
        (
            "a time of day with a fraction, which it keeps",
            "clock",
            TIME_OID,
            "12:30:45.5",
            "12:30:45.5",
        ),
        (
            "a timestamp with no zone",
            "both",
            TIMESTAMP_OID,
            "2024-06-01 12:30:45",
            "2024-06-01 12:30:45",
        ),
        (
            "one written with an offset, which that type does not hold",
            "both",
            TIMESTAMP_OID,
            "2024-06-01 12:30:45-07",
            "2024-06-01 12:30:45",
        ),
        (
            "one written in the ISO form a driver sends",
            "both",
            TIMESTAMP_OID,
            "2024-06-01T12:30:45",
            "2024-06-01 12:30:45",
        ),
    ];
    for (index, (case, column, oid, text, expected)) in cases.iter().enumerate() {
        let id = index + 1;
        rows(
            &mut session,
            &format!("INSERT INTO marks (id, {column}) VALUES ({id}, '{text}')"),
        )
        .await;
        let (value, reported) = read(
            &mut session,
            &format!("SELECT {column} FROM marks WHERE id = {id}"),
        )
        .await;
        assert_eq!(
            value.as_deref(),
            Some(*expected),
            "case {case:?}: expected {expected:?}, got {value:?}"
        );
        assert_eq!(
            reported,
            Some(*oid),
            "case {case:?}: expected the column to be described under its own type ({oid}), got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_cast_to_a_date_or_time_type_is_the_value_of_that_type() {
    let (_router, mut session) = postgres_session("emu-pg-datetime-casts").await;
    rows(&mut session, "CREATE TABLE moments (id int, at timestamptz)").await;
    rows(
        &mut session,
        "INSERT INTO moments (id, at) VALUES (1, '2024-06-01 12:00:00-07')",
    )
    .await;
    // (case, the statement, the value PostgreSQL answers, the type the column is described
    // under)
    let cases: &[(&str, &str, &str, i32)] = &[
        (
            "a cast to the zone-carrying type",
            "SELECT '2024-06-01 12:00:00-07'::timestamptz",
            "2024-06-01 19:00:00+00",
            TIMESTAMPTZ_OID,
        ),
        (
            "the same cast written as the standard spells it",
            "SELECT CAST('2024-06-01 12:00:00-07' AS timestamp with time zone)",
            "2024-06-01 19:00:00+00",
            TIMESTAMPTZ_OID,
        ),
        (
            "a cast of the instant a column holds",
            "SELECT at::timestamptz FROM moments WHERE id = 1",
            "2024-06-01 19:00:00+00",
            TIMESTAMPTZ_OID,
        ),
        (
            "a cast to a timestamp with no zone",
            "SELECT '2024-06-01 12:00:00'::timestamp",
            "2024-06-01 12:00:00",
            TIMESTAMP_OID,
        ),
        (
            "a cast to a date",
            "SELECT '2024-06-01 12:00:00'::date",
            "2024-06-01",
            DATE_OID,
        ),
        (
            "a cast to a date of a date written on its own",
            "SELECT '2024-06-01'::date",
            "2024-06-01",
            DATE_OID,
        ),
        (
            "a cast to a time",
            "SELECT '2024-06-01 12:00:00'::time",
            "12:00:00",
            TIME_OID,
        ),
        (
            "a cast to a time of a time written on its own",
            "SELECT '12:00:00.5'::time",
            "12:00:00.5",
            TIME_OID,
        ),
    ];
    for (case, sql, expected, oid) in cases {
        let (value, reported) = read(&mut session, sql).await;
        assert_eq!(
            value.as_deref(),
            Some(*expected),
            "case {case:?}: expected {expected:?}, got {value:?}"
        );
        assert_eq!(
            reported,
            Some(*oid),
            "case {case:?}: expected the column to be described under the type the cast named \
             ({oid}), got {reported:?}"
        );
    }

    // A value the type cannot read is no value of it at all, which the server says rather than
    // storing the text: the sentence names the type and the text it was given.
    for (case, sql) in [
        (
            "a cast of text that is no timestamp",
            "SELECT 'not a timestamp'::timestamptz",
        ),
        (
            "a row written for a column of the type",
            "INSERT INTO moments (id, at) VALUES (2, 'not a timestamp')",
        ),
    ] {
        let refusal = match session.query(sql).await {
            Err(refusal) => refusal,
            Ok(answered) => panic!(
                "case {case:?}: a value the type cannot read must be refused, got {answered:?}"
            ),
        };
        assert!(
            refusal
                .message
                .contains("invalid input syntax for type timestamp with time zone")
                && refusal.message.contains("not a timestamp"),
            "case {case:?}: expected the server to name the type and the text it was given, got \
             {refusal:?}"
        );
    }
}
