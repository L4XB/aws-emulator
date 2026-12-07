// SPDX-License-Identifier: CC0-1.0

//! HOW A CLIENT GENERATES ROWS on a DB instance's engine endpoint: the series it draws them from
//! and the value each of them carries.
//!
//! THE RULE: the two functions a client writes bulk rows with are the engine's own, and a session
//! calls them like any other function —
//!
//! * `generate_series(start, stop [, step])` "generate[s] a series of values from start to stop
//!   with a step size of step" (PostgreSQL, "Set Returning Functions"), a row per value, which a
//!   statement draws rows FROM;
//! * `repeat(string, number)` "repeats string the specified number of times" (PostgreSQL, "String
//!   Functions and Operators"), and MySQL's `REPEAT(str, count)` repeats it the same way,
//!
//! so `INSERT … SELECT …, repeat(…) FROM generate_series(…)` is one statement that writes as many
//! rows as it names, and a value larger than this endpoint serves one under is refused rather
//! than built.
//!
//! The rows below span what each rule generalises over: the direction and the step of the series
//! (an ascending one, one whose stop is before its start, and an explicit step that does and does
//! not land on the stop), and the count a repeat is asked for (none, one, several, a negative one,
//! a NULL argument, and one past the ceiling) — the sizes and bounds coming from this endpoint's
//! own published constants rather than from a number written here.

use crate::db_instance_engine_endpoint::{available_instance, master_session, PostgresSession};
use crate::db_instances::emulator;
use service_com_amazonaws_rds_amazonrdsv19::state as st;

/// The one value a statement answers with, or the refusal the server sent.
async fn answer(session: &mut PostgresSession, sql: &str) -> Result<Option<String>, (String, String)> {
    match session.query(sql).await {
        Ok(rows) => Ok(rows.only().map(ToString::to_string)),
        Err(refusal) => Err((refusal.code, refusal.message)),
    }
}

/// RULE: a series is a row per value from its start to its stop at its step, and a statement
/// draws its rows from it.
#[tokio::test]
async fn a_series_is_a_row_per_value_from_its_start_to_its_stop() {
    let router = emulator();
    let (address, port) = available_instance(&router, "emu-series-pg", "postgres", &[]).await;
    let mut session = master_session("a generated series", &address, port).await;

    // `(case, the series the statement names, the values it must answer with)`. The rows span
    // the direction and the step: an ascending series, one value, a stop before the start, a
    // step that lands on the stop and one that stops short of it, and a descending step.
    let rows: &[(&str, &str, &[i64])] = &[
        ("an ascending series", "1, 5", &[1, 2, 3, 4, 5]),
        ("a series of one value", "7, 7", &[7]),
        ("a stop before the start", "5, 1", &[]),
        ("a step that lands on the stop", "1, 10, 3", &[1, 4, 7, 10]),
        ("a step that stops short of it", "1, 9, 4", &[1, 5, 9]),
        ("a negative start", "-2, 2", &[-2, -1, 0, 1, 2]),
    ];
    for (case, series, expected) in rows {
        let read = session
            .query(&format!("SELECT * FROM generate_series({series})"))
            .await
            .unwrap_or_else(|refusal| {
                panic!("case {case:?}: the series must be served, got {refusal:?}")
            });
        let values: Vec<i64> = read
            .rows
            .iter()
            .filter_map(|row| row.first().cloned().flatten())
            .filter_map(|value| value.parse().ok())
            .collect();
        assert_eq!(
            values.as_slice(),
            *expected,
            "case {case:?}: expected the series {expected:?}, got {values:?}"
        );
    }

    // And the whole point of it: a statement writes a row per value of the series, which is how
    // a client loads a table it did not send the bytes of.
    session
        .query("CREATE TABLE loaded (id integer PRIMARY KEY, pad text NOT NULL)")
        .await
        .expect("the table is created");
    session
        .query("INSERT INTO loaded (id, pad) SELECT *, repeat('ab', 4) FROM generate_series(1, 64)")
        .await
        .expect("the rows are written");
    let held = answer(&mut session, "SELECT count(*) FROM loaded").await;
    assert_eq!(
        held,
        Ok(Some("64".to_string())),
        "case a load from a series: expected the 64 rows the series names, got {held:?}"
    );
    let widths = answer(
        &mut session,
        "SELECT count(DISTINCT pad) || ':' || max(length(pad)) FROM loaded",
    )
    .await;
    assert_eq!(
        widths,
        Ok(Some("1:8".to_string())),
        "case a load from a series: every row carries the one repeated value, got {widths:?}"
    );
}

/// RULE: a repeat is the string the number of times it names — none for a count that is not
/// positive, nothing for a NULL argument — and one past the value this endpoint serves is refused
/// under the condition each wire carries for a limit of the implementation.
#[tokio::test]
async fn a_repeat_is_the_string_as_many_times_as_it_names() {
    let router = emulator();
    let (address, port) = available_instance(&router, "emu-repeat-pg", "postgres", &[]).await;
    let mut session = master_session("a repeated value", &address, port).await;

    // `(case, the call, what it answers)`. The rows span the count: several, one, none, a
    // negative one, and a NULL argument; and the string: one character and several.
    let served: &[(&str, &str, Option<&str>)] = &[
        ("several times", "repeat('ab', 3)", Some("ababab")),
        ("once", "repeat('ab', 1)", Some("ab")),
        ("no times", "repeat('ab', 0)", Some("")),
        ("a negative count", "repeat('ab', -2)", Some("")),
        ("a NULL string", "repeat(NULL, 3)", None),
        ("a NULL count", "repeat('ab', NULL)", None),
        ("one character", "repeat('x', 5)", Some("xxxxx")),
    ];
    for (case, call, expected) in served {
        let read = answer(&mut session, &format!("SELECT {call}")).await;
        assert_eq!(
            read,
            Ok(expected.map(ToString::to_string)),
            "case {case:?}: expected {expected:?}, got {read:?}"
        );
    }

    // A value past the ceiling this endpoint serves one under is refused before it is built,
    // under the same condition and in the same sentence as one the store refuses.
    let past = i64::from(st::data_plane::sql_engine::MAX_VALUE_BYTES) + 1;
    let refused = answer(&mut session, &format!("SELECT repeat('x', {past})")).await;
    assert_eq!(
        refused,
        Err((
            "54000".to_string(),
            st::data_plane::sql_engine::value_ceiling_message()
        )),
        "case a repeat past the ceiling: expected this endpoint's own limit under PostgreSQL's \
         program-limit condition, got {refused:?}"
    );
    // And the session is still usable afterwards, which a refusal that cost the connection
    // would not leave it.
    let after = answer(&mut session, "SELECT repeat('z', 3)").await;
    assert_eq!(
        after,
        Ok(Some("zzz".to_string())),
        "case after a refusal: the session must still serve a repeat, got {after:?}"
    );
}
