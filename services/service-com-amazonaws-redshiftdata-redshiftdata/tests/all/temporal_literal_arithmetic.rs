// SPDX-License-Identifier: CC0-1.0

//! The TYPED DATE AND TIME LITERALS of this warehouse's dialect, and the
//! INTERVAL arithmetic written over them.
//!
//! The rule under test: a typed literal of a date or time type
//! (`TIMESTAMP '…'`, `DATE '…'`, `TIME '…'`) is the value its text spells, and
//! an `INTERVAL` literal is a span that may be scaled by a number, added to
//! another span, and added to or subtracted from an instant — which answers the
//! instant that many units away, on the calendar for the months the span carries
//! and as a fixed duration for its microseconds.
//!
//! Each rule is asserted over a TABLE of inputs: the rows differ in the unit the
//! span is written in, in how many of it, in its sign, in whether the span is
//! scaled by a literal, by an expression or not at all, in which side of the
//! operator each operand is on, and in whether the instant is a literal of the
//! statement or a value the table holds. One suite drives the BOUNDS instead: an
//! operand chain and a chain of joined queries longer than the reading descends,
//! which must be answered rather than cost the service its process.
//!
//! The harness is the one `warehouse_data_plane` owns, so these suites drive the
//! same emulator every other suite of this pair does.

use crate::warehouse_data_plane::Harness;

/// One case: the statement, and the single value it must answer.
struct Row {
    case: &'static str,
    sql: &'static str,
    expected: &'static str,
}

/// A typed literal of a date or time type is the value its text spells, and a
/// span added to one moves it.
#[tokio::test]
async fn a_typed_temporal_literal_is_the_value_its_text_spells() {
    let harness = Harness::new();
    let cluster = "temporal-literals";
    harness.create_cluster(cluster).await;

    let rows = [
        Row {
            case: "a timestamp literal written with its time of day",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00'",
            expected: "2026-01-01 00:00:00",
        },
        Row {
            case: "a timestamp literal written as a day is midnight of it",
            sql: "SELECT TIMESTAMP '2026-01-01'",
            expected: "2026-01-01 00:00:00",
        },
        Row {
            case: "a timestamp literal keeps the fraction of a second it carries",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00.000500'",
            expected: "2026-01-01 00:00:00.000500",
        },
        Row {
            case: "a date literal is the day, with no time of day",
            sql: "SELECT DATE '2026-03-05'",
            expected: "2026-03-05",
        },
        Row {
            case: "a time literal is the time of day",
            sql: "SELECT TIME '10:20:30'",
            expected: "10:20:30",
        },
        Row {
            case: "a timestamp literal compares as the instant it is",
            sql: "SELECT datediff(day, TIMESTAMP '2026-01-01 00:00:00', \
                  TIMESTAMP '2026-01-08 00:00:00')",
            expected: "7",
        },
    ];

    for row in &rows {
        let answered = harness.one_value(row.case, cluster, row.sql).await;
        assert_eq!(
            answered, row.expected,
            "case {:?}: {} must answer {}, got {answered:?}",
            row.case, row.sql, row.expected
        );
    }
}

/// An interval added to or subtracted from an instant moves it by the span the
/// interval denotes.
///
/// The rows span the units an interval is written in, both signs, both operand
/// orders, a span scaled by a number and a span added to another span.
#[tokio::test]
async fn an_interval_moves_an_instant_by_the_span_it_denotes() {
    let harness = Harness::new();
    let cluster = "interval-spans";
    harness.create_cluster(cluster).await;

    let rows = [
        Row {
            case: "one second added",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '1 second'",
            expected: "2026-01-01 00:00:01",
        },
        Row {
            case: "a count of seconds, the span scaled by a number",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + (3 * INTERVAL '1 second')",
            expected: "2026-01-01 00:00:03",
        },
        Row {
            case: "the same scaling written the other way round",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + (INTERVAL '1 second' * 90)",
            expected: "2026-01-01 00:01:30",
        },
        Row {
            case: "the interval on the left of the instant",
            sql: "SELECT INTERVAL '1 hour' + TIMESTAMP '2026-01-01 00:00:00'",
            expected: "2026-01-01 01:00:00",
        },
        Row {
            case: "a span taken off an instant",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' - INTERVAL '1 day'",
            expected: "2025-12-31 00:00:00",
        },
        Row {
            case: "a negative quantity moves the instant back",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '-30 minutes'",
            expected: "2025-12-31 23:30:00",
        },
        Row {
            case: "weeks, which are seven days each",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '2 weeks'",
            expected: "2026-01-15 00:00:00",
        },
        Row {
            case: "microseconds, the finest unit a timestamp carries",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '1500 microseconds'",
            expected: "2026-01-01 00:00:00.001500",
        },
        Row {
            case: "milliseconds",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '250 milliseconds'",
            expected: "2026-01-01 00:00:00.250000",
        },
        Row {
            case: "a month is a calendar step, clamped to the end of a shorter month",
            sql: "SELECT TIMESTAMP '2024-01-31 00:00:00' + INTERVAL '1 month'",
            expected: "2024-02-29 00:00:00",
        },
        Row {
            case: "a literal carrying two units, one of each field of a span",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '1 year 2 months'",
            expected: "2027-03-01 00:00:00",
        },
        Row {
            case: "a literal carrying three units of duration",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '1 day 2 hours 3 minutes'",
            expected: "2026-01-02 02:03:00",
        },
        Row {
            case: "the unit named after the quantity instead of inside it",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '2' DAY",
            expected: "2026-01-03 00:00:00",
        },
        Row {
            case: "two spans added, then added to the instant",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + (INTERVAL '1 hour' + \
                  INTERVAL '30 minutes')",
            expected: "2026-01-01 01:30:00",
        },
        Row {
            case: "a span taken off a span",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + (INTERVAL '1 hour' - \
                  INTERVAL '30 minutes')",
            expected: "2026-01-01 00:30:00",
        },
        Row {
            case: "a fractional quantity of a fixed unit is as much of it as it names",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '0.5 hours'",
            expected: "2026-01-01 00:30:00",
        },
        Row {
            case: "a day added to a date, which is an instant of that day",
            sql: "SELECT DATE '2026-01-01' + INTERVAL '1 day'",
            expected: "2026-01-02 00:00:00",
        },
        Row {
            case: "a span of nothing leaves the instant where it is",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '0 seconds'",
            expected: "2026-01-01 00:00:00",
        },
        Row {
            case: "a span of several units in both fields, scaled by a number",
            sql: "SELECT TIMESTAMP '2026-01-01 00:00:00' + (2 * INTERVAL '1 month 12 hours')",
            expected: "2026-03-02 00:00:00",
        },
    ];

    for row in &rows {
        let answered = harness.one_value(row.case, cluster, row.sql).await;
        assert_eq!(
            answered, row.expected,
            "case {:?}: {} must answer {}, got {answered:?}",
            row.case, row.sql, row.expected
        );
    }
}

/// The reading is BOUNDED, and both sides of that bound are answered: a
/// statement whose subqueries each chain fewer JOINED QUERIES than the engine
/// admits in one chain is read and answered, and one chaining more than that in
/// a single chain — the chain the expression guard cannot see, because the
/// separators inside one of those queries end nothing of it — still reaches a
/// terminal status, after which the emulator goes on serving.
///
/// What this pins is the bound, not a limit AWS publishes: whatever a submission
/// carries, one statement cannot cost the service its process, and the statement
/// after it is served as if nothing had happened. (The companion bound, on the
/// operand chain a span is scaled by, is pinned where the reading makes that
/// decision: the suite in `state::redshift_sql::interval_spans`.)
#[tokio::test]
async fn an_oversized_chain_of_joined_queries_is_answered_and_the_service_goes_on_serving() {
    let harness = Harness::new();
    let cluster = "interval-bounds-queries";
    harness.create_cluster(cluster).await;

    // First the other side of that bound: a statement whose SUBQUERIES each
    // chain a few dozen queries — more than one of them in total than the
    // engine admits in ONE chain — is an ordinary statement, read and answered.
    let chained = |terms: usize| {
        std::iter::repeat_n("SELECT 1 AS n", terms)
            .collect::<Vec<&str>>()
            .join(" UNION ALL ")
    };
    let spread = format!(
        "SELECT count(*) FROM (SELECT n FROM ({0}) AS a UNION ALL SELECT n FROM ({0}) AS b \
         UNION ALL SELECT n FROM ({0}) AS c) AS spread",
        chained(21)
    );
    let counted = harness
        .one_value(
            "three subqueries, each chaining a few dozen queries",
            cluster,
            &spread,
        )
        .await;
    assert_eq!(
        counted, "63",
        "a statement whose subqueries each chain fewer queries than the engine admits must be \
         answered, got {counted:?}"
    );

    let joined = std::iter::repeat_n("SELECT 1", 400)
        .collect::<Vec<&str>>()
        .join(" UNION ALL ");
    let described = harness.run(cluster, &joined).await;
    let status = described["Status"].as_str().unwrap_or_default();
    assert!(
        ["FINISHED", "FAILED", "ABORTED"].contains(&status),
        "a long chain of joined queries must reach a terminal status, got {described}"
    );

    let answered = harness
        .one_value(
            "a statement submitted after the oversized one",
            cluster,
            "SELECT TIMESTAMP '2026-01-01 00:00:00' + INTERVAL '1 second'",
        )
        .await;
    assert_eq!(
        answered, "2026-01-01 00:00:01",
        "the statement after an oversized one must be answered as usual, got {answered:?}"
    );
}

/// One unit of a span, and how many of it a case moves an instant by: the span
/// a statement writes is the span the date functions then count between the two
/// instants, whichever unit and however many.
struct Shift {
    unit: &'static str,
    count: i64,
}

/// The INVARIANT the arithmetic has to hold: the span between an instant and
/// that instant shifted by `n` of a unit is `n` of that unit, as `DATEDIFF`
/// counts it — in every unit an interval is written in, forwards and backwards.
#[tokio::test]
async fn a_shift_by_a_span_is_the_span_the_date_functions_count() {
    let harness = Harness::new();
    let cluster = "interval-invariant";
    harness.create_cluster(cluster).await;

    // The units an interval literal is written in, from the calendar units down
    // to the finest a timestamp carries: the published date parts
    // (`smithy_query` models no SQL surface; source is the Amazon Redshift
    // "Date parts for date or timestamp functions" table).
    let shifts = [
        Shift {
            unit: "year",
            count: 3,
        },
        Shift {
            unit: "month",
            count: 14,
        },
        Shift {
            unit: "week",
            count: -2,
        },
        Shift {
            unit: "day",
            count: 45,
        },
        Shift {
            unit: "hour",
            count: -7,
        },
        Shift {
            unit: "minute",
            count: 1_000,
        },
        Shift {
            unit: "second",
            count: -86_401,
        },
        Shift {
            unit: "millisecond",
            count: 1_234,
        },
        Shift {
            unit: "microsecond",
            count: 999_999,
        },
    ];

    let base = "TIMESTAMP '2026-01-01 00:00:00'";
    for shift in &shifts {
        let Shift { unit, count } = *shift;
        let sql = format!(
            "SELECT datediff({unit}, {base}, {base} + ({count} * INTERVAL '1 {unit}'))"
        );
        let answered = harness
            .one_value("a span counted back in its own unit", cluster, &sql)
            .await;
        assert_eq!(
            answered,
            count.to_string(),
            "case {unit:?}: {sql} must count {count} of its own unit, got {answered:?}"
        );
    }
}

/// The recorded shape: an `INSERT … SELECT` whose projection shifts one instant
/// by a span computed PER ROW, which the engine evaluates row by row.
#[tokio::test]
async fn a_span_scaled_per_row_is_computed_for_each_row() {
    let harness = Harness::new();
    let cluster = "interval-per-row";
    harness.create_cluster(cluster).await;

    harness
        .run_ok(
            "the source table the counts are read from",
            cluster,
            "CREATE TABLE ticks (n INT)",
        )
        .await;
    harness
        .run_ok(
            "the counts, including one that crosses a minute",
            cluster,
            "INSERT INTO ticks (n) VALUES (0), (1), (2), (60)",
        )
        .await;
    harness
        .run_ok(
            "the table the shifted instants are written to",
            cluster,
            "CREATE TABLE stamped (n INT, at TIMESTAMP)",
        )
        .await;
    harness
        .run_ok(
            "one instant shifted by a span the row itself scales",
            cluster,
            "INSERT INTO stamped (n, at) SELECT n, TIMESTAMP '2026-01-01 00:00:00' + \
             (n * INTERVAL '1 second') FROM ticks",
        )
        .await;

    let rows = harness
        .query_rows(
            "the rows the load wrote, in count order",
            cluster,
            "SELECT n, at FROM stamped ORDER BY n",
        )
        .await;
    let answered: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(crate::warehouse_data_plane::field_text)
                .collect()
        })
        .collect();
    let expected = vec![
        vec!["0".to_string(), "2026-01-01 00:00:00".to_string()],
        vec!["1".to_string(), "2026-01-01 00:00:01".to_string()],
        vec!["2".to_string(), "2026-01-01 00:00:02".to_string()],
        vec!["60".to_string(), "2026-01-01 00:01:00".to_string()],
    ];
    assert_eq!(
        answered, expected,
        "case {:?}: each row must carry its own shifted instant, got {answered:?}",
        "a span scaled per row"
    );

    // And the stored instants are instants, not text the engine cannot count
    // spans between: the span from the first to the last is the count the
    // statement scaled by.
    let span = harness
        .one_value(
            "the span between the first and the last stored instant",
            cluster,
            "SELECT datediff(second, min(at), max(at)) FROM stamped",
        )
        .await;
    assert_eq!(
        span, "60",
        "the stored instants must span the 60 seconds the rows scaled by, got {span:?}"
    );
}
