// SPDX-License-Identifier: CC0-1.0

//! WHICH terminal state a published status change reports.
//!
//! The RULE asserted here: the `state` of the status change a submission that asked
//! for an event publishes is the terminal status its submission stopped at —
//! `FINISHED` for one that ran, `FAILED` for one the engine refused, `ABORTED` for a
//! single statement the caller stopped ("the query run was stopped by the user",
//! `smithy_query(query="doc",shape="StatusString")`) — except for a BATCH the caller
//! stopped while its run was under way, which reports `FAILED`.
//!
//! A batch is a transaction of several statements and reports what those statements
//! did rather than an outcome of its own: it failed if any of them failed. A
//! cancellation that reaches a batch whose run has begun kills the query the
//! warehouse was running for it, and a killed query is one that failed — so such a
//! batch has a failed statement and reports `FAILED`, while a batch stopped before
//! its run began has no statement that ran at all and reports `ABORTED`. So a
//! consumer can tell a cancellation that interrupted a batch's work from one that
//! abandoned a batch still waiting for its turn.
//!
//! The Data API's own report of such a submission is unaffected and asserted beside
//! it: `Status` is `ABORTED` for every submission a caller stopped, whichever state
//! its event carries.
//!
//! The rows span what the rule generalises over: HOW the submission stopped (it ran,
//! the engine refused it, the caller stopped it while it ran, the caller stopped it
//! before it started), WHICH submit operation made it (one statement, a batch) — the
//! two halves whose combination the rule turns on — and how many statements a batch
//! submitted, because what a batch announces is its statements' outcome and not a
//! count of them.
//!
//! The window in which a submission can be stopped is never a race against the host:
//! a row that stops a RUNNING submission polls until the Data API reports the engine
//! running it, and a row that stops one before it starts HOLDS the turn on its
//! database, so the submission cannot leave `SUBMITTED` until this suite drops the
//! guard.

use std::time::Instant;

use serde_json::{json, Value};

use crate::emulator::{Warehouses, ADMIN_USER, QUICK_SQL, RUNNING_STATUSES, UNBOUNDED_SQL};
use crate::statement_status_change_events::{
    collect, envelope_for, given_queue, given_rule, statement_event_pattern, wait_for_terminal,
    POLL_BUDGET, POLL_INTERVAL,
};

/// The warehouse every row runs on, and the database it is created with.
const CLUSTER: &str = "terminal-state-cluster";
const DATABASE: &str = "devdb";

/// A statement the engine refuses outright.
const FAILING_SQL: &str = "SELECT * FROM a_table_no_statement_ever_created";

/// Statements that CHANGE their database, which is what a submission has to take
/// its turn on that database to run: a submission whose statements only read is
/// served from the committed copy of the database instead, so holding the turn
/// would not keep one waiting.
const WRITING_SQL: &str = "CREATE TABLE stopped_before_its_turn (x int)";
const WRITING_BATCH_SQL: &str = "INSERT INTO stopped_before_its_turn VALUES (1)";

/// What stops a row's statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// Nothing: the engine decides the outcome.
    Engine,
    /// A `CancelStatement` that reaches the statement while the engine is
    /// running it.
    WhileRunning,
    /// A `CancelStatement` that reaches the statement while it is still waiting
    /// for its turn on its database, so its run never started.
    BeforeStart,
}

/// One row: the submission made, how it stops, and what each of the two readers
/// must report for it.
struct Row {
    case: &'static str,
    /// The submit operation: `ExecuteStatement` or `BatchExecuteStatement`.
    operation: &'static str,
    /// The statements submitted: exactly one for `ExecuteStatement`.
    sqls: &'static [&'static str],
    stop: Stop,
    /// The `state` the published status change must carry.
    state: &'static str,
    /// The `Status` `DescribeStatement` must report for the same statement.
    status: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a statement that ran",
        operation: "ExecuteStatement",
        sqls: &[QUICK_SQL],
        stop: Stop::Engine,
        state: "FINISHED",
        status: "FINISHED",
    },
    Row {
        case: "a statement the engine refused",
        operation: "ExecuteStatement",
        sqls: &[FAILING_SQL],
        stop: Stop::Engine,
        state: "FAILED",
        status: "FAILED",
    },
    Row {
        case: "a batch that ran",
        operation: "BatchExecuteStatement",
        sqls: &[QUICK_SQL, "SELECT 2"],
        stop: Stop::Engine,
        state: "FINISHED",
        status: "FINISHED",
    },
    Row {
        case: "a batch whose statement the engine refused",
        operation: "BatchExecuteStatement",
        sqls: &[QUICK_SQL, FAILING_SQL],
        stop: Stop::Engine,
        state: "FAILED",
        status: "FAILED",
    },
    Row {
        case: "a statement stopped while it ran",
        operation: "ExecuteStatement",
        sqls: &[UNBOUNDED_SQL],
        stop: Stop::WhileRunning,
        state: "ABORTED",
        status: "ABORTED",
    },
    Row {
        case: "a batch stopped while it ran",
        operation: "BatchExecuteStatement",
        sqls: &[QUICK_SQL, UNBOUNDED_SQL],
        stop: Stop::WhileRunning,
        state: "FAILED",
        status: "ABORTED",
    },
    Row {
        case: "a batch of one statement stopped while it ran",
        operation: "BatchExecuteStatement",
        sqls: &[UNBOUNDED_SQL],
        stop: Stop::WhileRunning,
        state: "FAILED",
        status: "ABORTED",
    },
    Row {
        case: "a statement stopped before it started",
        operation: "ExecuteStatement",
        sqls: &[WRITING_SQL],
        stop: Stop::BeforeStart,
        state: "ABORTED",
        status: "ABORTED",
    },
    Row {
        case: "a batch stopped before it started",
        operation: "BatchExecuteStatement",
        sqls: &[WRITING_SQL, WRITING_BATCH_SQL],
        stop: Stop::BeforeStart,
        state: "ABORTED",
        status: "ABORTED",
    },
];

/// The submit request one row makes.
fn submit_request(row: &Row) -> Value {
    let mut request = json!({
        "ClusterIdentifier": CLUSTER,
        "Database": DATABASE,
        "DbUser": ADMIN_USER,
        "WithEvent": true,
        "StatementName": row.case.replace(' ', "-"),
    });
    if row.operation == "BatchExecuteStatement" {
        request["Sqls"] = json!(row.sqls);
    } else {
        request["Sql"] = json!(row.sqls[0]);
    }
    request
}

/// Poll `id` until the Data API reports the engine is RUNNING it, and answer the
/// record that reported it.
///
/// A submission reaches `STARTED` only once its execution has taken its turn on
/// its database and entered the engine, so the state is polled for rather than
/// read once: what the row needs is a cancellation that reaches a statement whose
/// run has begun, not a guess at how quickly the runtime got there.
async fn wait_until_started(emulator: &Warehouses, case: &str, id: &str) -> Value {
    let started = Instant::now();
    let mut seen: Vec<String> = Vec::new();
    loop {
        let described = emulator
            .data_ok("DescribeStatement", &json!({"Id": id}))
            .await;
        let status = described["Status"].as_str().unwrap_or_default().to_string();
        if status == "STARTED" {
            return described;
        }
        if seen.last() != Some(&status) {
            seen.push(status.clone());
        }
        assert!(
            RUNNING_STATUSES.contains(&status.as_str()),
            "case {case:?}: a statement that runs until a bound stops it must be observable as \
             STARTED before it stops, saw {seen:?}: {described}"
        );
        assert!(
            started.elapsed() < POLL_BUDGET,
            "case {case:?}: {id} never reported STARTED, saw {seen:?}: {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Stop `id`, which must not have stopped already.
async fn cancel(emulator: &Warehouses, case: &str, id: &str) {
    let cancelled = emulator
        .data_ok("CancelStatement", &json!({"Id": id}))
        .await;
    assert_eq!(
        cancelled["Status"],
        json!(true),
        "case {case:?}: stopping a statement that has not stopped answers that it was stopped, \
         got {cancelled}"
    );
}

/// RULE: the announced state is the terminal status the submission stopped at,
/// and a BATCH stopped while its run was under way is announced FAILED while
/// every other submission a caller stopped is announced ABORTED — all of them
/// reported ABORTED by the Data API.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_announced_state_tracks_how_the_submission_stopped() {
    let emulator = Warehouses::new();
    emulator
        .create_cluster_with_database(CLUSTER, Some(DATABASE))
        .await;

    let (url, queue_arn) = given_queue(&emulator, "terminal-state-events").await;
    given_rule(
        &emulator,
        "statement-status-changes",
        &statement_event_pattern(),
        &[queue_arn.as_str()],
    )
    .await;

    for row in ROWS {
        let case = row.case;
        // A row that stops its statement before the run starts takes the turn on
        // the database first, so nothing it submits can be picked up while the
        // guard lives — which is why those rows submit statements that CHANGE the
        // database and so need that turn.
        let held = (row.stop == Stop::BeforeStart).then(|| emulator.hold_turn(CLUSTER, DATABASE));

        let answered = emulator.data_ok(row.operation, &submit_request(row)).await;
        let id = answered["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no Id in {answered}"))
            .to_string();

        match row.stop {
            Stop::Engine => {}
            Stop::WhileRunning => {
                wait_until_started(&emulator, case, &id).await;
                cancel(&emulator, case, &id).await;
            }
            Stop::BeforeStart => {
                let described = emulator
                    .data_ok("DescribeStatement", &json!({"Id": &id}))
                    .await;
                assert_eq!(
                    described["Status"],
                    json!("SUBMITTED"),
                    "case {case:?}: a submission waiting for its turn is SUBMITTED: {described}"
                );
                cancel(&emulator, case, &id).await;
            }
        }
        drop(held);

        let record = wait_for_terminal(&emulator, case, &id).await;
        assert_eq!(
            record["Status"],
            json!(row.status),
            "case {case:?}: expected the Data API to report {}, got {record}",
            row.status
        );

        let delivered = collect(&emulator, &url, 1).await;
        let envelope = envelope_for(case, &delivered, &id);
        let announced = envelope
            .pointer("/detail/state")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            announced,
            json!(row.state),
            "case {case:?}: expected the announced state {}, got {announced} in {envelope}",
            row.state
        );
    }
}
