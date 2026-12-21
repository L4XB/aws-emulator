// SPDX-License-Identifier: CC0-1.0

//! The INTEGER `FOR` loop a PostgreSQL client runs inside an anonymous code block, and the
//! server messages its body produces — read back through the log the engine writes them to.
//!
//! The rules under test:
//!
//! 1. `DO $$ BEGIN FOR <var> IN [REVERSE] <lo>..<hi> [BY <step>] LOOP <body> END LOOP; END $$`
//!    RUNS: the body is executed once per value of the range, with the loop variable bound to
//!    that value, so a `RAISE` inside it produces one message per iteration and a SQL statement
//!    inside it takes effect per iteration. The bounds and the step are expressions the ENGINE
//!    evaluates once, on entering the loop.
//! 2. A loop whose range is empty runs its body not at all, and a `BY` that cannot advance the
//!    loop is refused in PostgreSQL's own words — as is a `FOR` over a query, which this
//!    endpoint's engine does not run.
//! 3. The messages the loop raises are the server's own: they reach the engine's log, which
//!    `DescribeDBLogFiles` lists and `DownloadDBLogFilePortion` serves — and a read of the
//!    newest `NumberOfLines` lines, with no `Marker`, answers the last lines of the file in
//!    WRITE order.
//!
//! The tables span what the rules generalise over: the direction of the range, the step, the
//! shape of the bounds (literal and engine-evaluated), the body (one statement, several, a
//! nested loop), and the ranges either side of empty.

use service_com_amazonaws_rds_amazonrdsv19::state::data_plane::pg_code_block::
    MAX_STATEMENTS_PER_REQUEST;

use crate::db_instance_engine_endpoint::{
    available_instance, postgres_login, PostgresSession, Transport, DATABASE, MASTER_PASSWORD,
    MASTER_USER,
};
use crate::db_instances::{call, emulator, expect_ok, text, texts};

/// How many iterations the seeding loop of the log-tail leg writes: comfortably more than the
/// tail it then reads, and comfortably inside what one client statement may spend
/// ([`MAX_STATEMENTS_PER_REQUEST`], charged once per iteration and once per statement in it).
const SEEDED_ITERATIONS: usize = 40;

/// How many of the newest lines the tail read asks for.
const TAIL_LINES: usize = 5;

/// One loop a session runs, and what the server must answer.
struct Case {
    case: &'static str,
    statement: &'static str,
    /// The messages the loop must have raised, in order, or the refusal it must have been
    /// answered with.
    said: Result<&'static [&'static str], (&'static str, &'static str)>,
}

/// The loops this suite runs: the forms the integer loop takes, and the forms this endpoint
/// does not serve.
const CASES: &[Case] = &[
    Case {
        case: "a loop counting up, raising once per value",
        statement: "DO $$ BEGIN FOR i IN 1..3 LOOP RAISE WARNING 'step-%', i; END LOOP; END $$",
        said: Ok(&["step-1", "step-2", "step-3"]),
    },
    Case {
        case: "a loop counting down",
        statement: "DO $$ BEGIN FOR i IN REVERSE 3..1 LOOP RAISE WARNING 'down-%', i; \
                    END LOOP; END $$",
        said: Ok(&["down-3", "down-2", "down-1"]),
    },
    Case {
        case: "a loop stepping by more than one",
        statement: "DO $$ BEGIN FOR i IN 1..6 BY 2 LOOP RAISE WARNING 'by-%', i; \
                    END LOOP; END $$",
        said: Ok(&["by-1", "by-3", "by-5"]),
    },
    Case {
        case: "bounds the engine evaluates",
        statement: "DO $$ BEGIN FOR i IN length('a')..length('abc') LOOP \
                    RAISE WARNING 'bound-%', i; END LOOP; END $$",
        said: Ok(&["bound-1", "bound-2", "bound-3"]),
    },
    Case {
        case: "a body of two statements, both run per iteration",
        statement: "DO $$ BEGIN FOR i IN 1..2 LOOP RAISE WARNING 'first-%', i; \
                    RAISE WARNING 'second-%', i; END LOOP; END $$",
        said: Ok(&["first-1", "second-1", "first-2", "second-2"]),
    },
    Case {
        case: "a nested loop, whose own END LOOP does not close the outer one",
        statement: "DO $$ BEGIN FOR i IN 1..2 LOOP FOR j IN 1..2 LOOP \
                    RAISE WARNING 'pair-%', i * 10 + j; END LOOP; END LOOP; END $$",
        said: Ok(&["pair-11", "pair-12", "pair-21", "pair-22"]),
    },
    Case {
        case: "a loop whose variable is filled through an expression of it",
        statement: "DO $$ BEGIN FOR i IN 1..2 LOOP \
                    RAISE WARNING 'pad-%', lpad(i::text, 3, '0'); END LOOP; END $$",
        said: Ok(&["pad-001", "pad-002"]),
    },
    Case {
        case: "a loop whose range is empty, which runs its body not at all",
        statement: "DO $$ BEGIN FOR i IN 2..1 LOOP RAISE WARNING 'never-%', i; \
                    END LOOP; END $$",
        said: Ok(&[]),
    },
    Case {
        case: "a loop over exactly one value, the range either side of empty",
        statement: "DO $$ BEGIN FOR i IN 1..1 LOOP RAISE WARNING 'once-%', i; \
                    END LOOP; END $$",
        said: Ok(&["once-1"]),
    },
    Case {
        case: "a step that cannot advance the loop",
        statement: "DO $$ BEGIN FOR i IN 1..3 BY 0 LOOP RAISE WARNING 'x'; END LOOP; END $$",
        said: Err(("22000", "BY value of FOR loop must be greater than zero")),
    },
    Case {
        case: "a FOR over a query, which this endpoint's engine does not run",
        statement: "DO $$ BEGIN FOR row IN SELECT 1 LOOP RAISE WARNING 'x'; END LOOP; END $$",
        said: Err((
            "0A000",
            "this endpoint runs a FOR loop over a range of integers; a FOR loop over a query, \
             an array or a cursor is not served",
        )),
    },
];

/// The messages a session's answer carries, in the order the server said them.
fn said(answer: &crate::db_instance_engine_endpoint::Rows) -> Vec<String> {
    answer
        .notices
        .iter()
        .map(|notice| notice.message.clone())
        .collect()
}

/// RULES 1 and 2: every form of the integer loop runs its body per value, and the forms this
/// endpoint does not serve are refused in their own words.
#[tokio::test]
async fn an_integer_for_loop_runs_its_body_once_per_value() {
    let router = emulator();
    let (address, port) = available_instance(&router, "emu-pg-for-loop", "postgres", &[]).await;
    let mut session = postgres_login(
        &address,
        port,
        Transport::Tls,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .expect("the master user must be admitted");

    for row in CASES {
        let answer = session.query(row.statement).await;
        match (row.said, &answer) {
            (Ok(expected), Ok(answered)) => {
                let messages = said(answered);
                assert_eq!(
                    messages,
                    expected.iter().map(|m| (*m).to_string()).collect::<Vec<_>>(),
                    "case {:?}: expected the loop to say {expected:?}, got {messages:?}",
                    row.case
                );
            }
            (Err((code, message)), Err(refusal)) => {
                assert_eq!(
                    (refusal.code.as_str(), refusal.message.as_str()),
                    (code, message),
                    "case {:?}: expected the refusal ({code}, {message:?}), got {refusal:?}",
                    row.case
                );
            }
            (Ok(_), Err(refusal)) => panic!(
                "case {:?}: expected the loop to run, got the refusal {refusal:?}",
                row.case
            ),
            (Err(_), Ok(answered)) => panic!(
                "case {:?}: expected a refusal, got {:?}",
                row.case,
                said(answered)
            ),
        }
    }

    // The loop's SQL takes effect per iteration too, which is read back from the engine rather
    // than from what the loop said: three inserts, one per value.
    session
        .query("CREATE TABLE loop_rows (value integer)")
        .await
        .expect("the table is created");
    session
        .query(
            "DO $$ BEGIN FOR i IN 1..3 LOOP INSERT INTO loop_rows VALUES (i); \
             END LOOP; END $$",
        )
        .await
        .expect("a loop whose body is SQL runs");
    let rows = session
        .query("SELECT value FROM loop_rows ORDER BY value")
        .await
        .expect("the rows the loop wrote are read back");
    let written: Vec<Option<String>> = rows.rows.iter().map(|row| row[0].clone()).collect();
    assert_eq!(
        written,
        vec![
            Some("1".to_string()),
            Some("2".to_string()),
            Some("3".to_string())
        ],
        "the loop's INSERT took effect once per value, got {written:?}"
    );
}

/// RULE 3: the warnings a loop raises reach the engine's log, and a read of the newest
/// `NumberOfLines` lines with no `Marker` answers the last lines of that file in write order.
#[tokio::test]
async fn the_lines_a_loop_logs_are_read_back_newest_last_in_write_order() {
    let router = emulator();
    let identifier = "emu-pg-for-loop-log";
    let (address, port) = available_instance(&router, identifier, "postgres", &[]).await;
    let mut session = postgres_login(
        &address,
        port,
        Transport::Tls,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .expect("the master user must be admitted");

    // One loop writing a numbered warning per iteration: the lines are distinguishable and
    // their ORDER is the order the loop wrote them in.
    seed_log(&mut session, "fill").await;

    let listed = expect_ok(
        "the instance's log files",
        call(
            &router,
            "DescribeDBLogFiles",
            &[("DBInstanceIdentifier", identifier.to_string())],
        )
        .await,
    );
    let log_file = texts(&listed, "LogFileName")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("the instance must list a log file, got {listed}"));

    let tail = expect_ok(
        "the newest lines of the log",
        call(
            &router,
            "DownloadDBLogFilePortion",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("LogFileName", log_file.clone()),
                ("NumberOfLines", TAIL_LINES.to_string()),
            ],
        )
        .await,
    );
    let data = text(&tail, "LogFileData");
    let lines: Vec<&str> = data.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(
        lines.len(),
        TAIL_LINES,
        "the read answers the {TAIL_LINES} newest lines, got {lines:?}"
    );
    // The NEWEST lines, in WRITE order: the last `TAIL_LINES` the loop wrote, last written
    // last.
    let expected: Vec<String> = (SEEDED_ITERATIONS - TAIL_LINES + 1..=SEEDED_ITERATIONS)
        .map(|index| format!("fill-{index:03}"))
        .collect();
    for (line, wanted) in lines.iter().zip(expected.iter()) {
        assert!(
            line.contains(wanted.as_str()),
            "expected the newest lines in write order {expected:?}, got {lines:?}"
        );
    }

    // And a SECOND loop's lines are appended after them, so the tail follows the file.
    seed_log(&mut session, "more").await;
    let after = expect_ok(
        "the newest lines after a second loop",
        call(
            &router,
            "DownloadDBLogFilePortion",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("LogFileName", log_file),
                ("NumberOfLines", TAIL_LINES.to_string()),
            ],
        )
        .await,
    );
    let data = text(&after, "LogFileData");
    assert!(
        data.contains(&format!("more-{SEEDED_ITERATIONS:03}")),
        "the tail follows the file as it grows, got {data:?}"
    );
    assert!(
        !data.contains("fill-"),
        "the newest lines are the second loop's, got {data:?}"
    );
}

/// Run one loop that raises [`SEEDED_ITERATIONS`] numbered warnings under `tag`.
async fn seed_log(session: &mut PostgresSession, tag: &str) {
    let statement = format!(
        "DO $$ BEGIN FOR i IN 1..{SEEDED_ITERATIONS} LOOP \
         RAISE WARNING '{tag}-%', lpad(i::text, 3, '0'); END LOOP; END $$"
    );
    assert!(
        SEEDED_ITERATIONS * 2 < MAX_STATEMENTS_PER_REQUEST as usize,
        "the seeding loop must fit inside what one client statement may spend"
    );
    session
        .query(&statement)
        .await
        .unwrap_or_else(|refusal| panic!("the seeding loop must run: {refusal:?}"));
}
