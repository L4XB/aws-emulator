// SPDX-License-Identifier: CC0-1.0

//! What a submit operation ANSWERS WITH, driven over the wire through the shared
//! harness in [`super::emulator`]: every call below is a real `POST /` with
//! `X-Amz-Target: RedshiftData.<Operation>`, so what is asserted is the
//! emulator's HTTP behaviour and not a handler's return value.
//!
//! The rule under test: the state a submission has reached is what a caller's
//! `WaitTimeSeconds` observes ("the number of seconds to wait for the SQL
//! statement to complete execution before returning the response. If the SQL
//! statement does not complete within the specified time, the response returns
//! the current status"), so the optional `Status` and `HasResultSet` members of
//! a submit's answer are reported only to a submit that NAMED a wait. A submit
//! that names none waited for no execution: it is answered with the submission's
//! identity and the connection it was accepted on — `Id`, `CreatedAt`, the
//! target, the user, the database, the backend process id — with neither member
//! present at all, and the caller learns the state from `DescribeStatement`. The
//! answer to a submission therefore never depends on how far the execution the
//! service hands over has got while the response is being written, and the
//! execution still runs to a terminal status of its own.
//!
//! It is asserted over a TABLE rather than one case: the rows differ along the
//! operation that submits (one statement, a batch), how many statements the
//! submission carries, what those statements do (work the engine finishes at
//! once, work that takes real time, work the engine refuses) and whether the
//! submit also opens a session. Each row is submitted repeatedly, so a row whose
//! answer depended on the execution would have to win the same race every time,
//! and the waited half is asked for along every wait the model admits (its
//! shortest, its longest) so what decides the two members' presence is that a
//! wait was named and never which one.

use serde_json::{json, Value};

use super::emulator::{
    id_of, wait_for_terminal, Emulator, LONGEST_MODELLED_WAIT_SECONDS, MODELLED_STATUSES,
    QUICK_SQL, SHORTEST_MODELLED_WAIT_SECONDS, SLOW_SQL, TERMINAL_STATUSES, WAIT_SECONDS,
};

/// How many times each row below is submitted. A handful: enough that an answer
/// read from an independently scheduled execution would show up, bounded so the
/// submissions of all the rows together stay inside the service's in-flight
/// bound.
const SUBMISSIONS_PER_ROW: usize = 4;

/// The members a submit reports only to a caller that asked to WAIT for the
/// execution: the state the submission has reached, and whether what it reached
/// has a result set.
const WAITED_MEMBERS: [&str; 2] = ["Status", "HasResultSet"];

/// One row: what is submitted, and how.
struct SubmitRow {
    label: &'static str,
    /// The statements submitted, in submission order.
    sqls: &'static [&'static str],
    /// Whether they are submitted as a BATCH (`BatchExecuteStatement`) rather
    /// than as one statement (`ExecuteStatement`, which carries exactly one).
    batch: bool,
    /// Whether the submit also asks to keep a session alive.
    session: bool,
}

impl SubmitRow {
    /// The operation that submits this row's statements.
    fn operation(&self) -> &'static str {
        if self.batch {
            "BatchExecuteStatement"
        } else {
            "ExecuteStatement"
        }
    }

    /// The request body, against `database`.
    fn request(&self, database: &str) -> Value {
        let mut request = json!({
            "ClusterIdentifier": "my-cluster",
            "Database": database,
            "DbUser": "awsuser",
        });
        if self.batch {
            request["Sqls"] = json!(self.sqls);
        } else {
            assert_eq!(
                self.sqls.len(),
                1,
                "case {}: ExecuteStatement carries exactly one statement, got {:?}",
                self.label,
                self.sqls
            );
            request["Sql"] = json!(self.sqls[0]);
        }
        if self.session {
            request["SessionKeepAliveSeconds"] = json!(300);
        }
        request
    }
}

/// A statement the engine refuses, so its submission reaches a terminal status
/// as fast as a submission can: the answer to the submit still reports no state
/// at all.
const REFUSED_SQL: &str = "SELECT * FROM a_table_that_was_never_created";

/// Statements of a batch. Each one is a read, so the row can be submitted
/// repeatedly against one database and the batch's verdict stays the engine's
/// own rather than depending on what an earlier submission of the same row
/// left behind.
const BATCH_SQLS: &[&str] = &["SELECT 1", "SELECT 2", "SELECT 3"];

/// The table every case below is drawn from.
fn rows() -> Vec<SubmitRow> {
    vec![
        SubmitRow {
            label: "one statement the engine finishes at once",
            sqls: &[QUICK_SQL],
            batch: false,
            session: false,
        },
        SubmitRow {
            label: "one statement that takes real time",
            sqls: &[SLOW_SQL],
            batch: false,
            session: false,
        },
        SubmitRow {
            label: "one statement the engine refuses",
            sqls: &[REFUSED_SQL],
            batch: false,
            session: false,
        },
        SubmitRow {
            label: "one statement, submitted with a session of its own",
            sqls: &[QUICK_SQL],
            batch: false,
            session: true,
        },
        SubmitRow {
            label: "a batch of one statement",
            sqls: &[QUICK_SQL],
            batch: true,
            session: false,
        },
        SubmitRow {
            label: "a batch of three statements",
            sqls: BATCH_SQLS,
            batch: true,
            session: false,
        },
    ]
}

/// A submit that asks for no wait reports NO state: no `Status` and no
/// `HasResultSet` member at all, whatever the statements it carries do and
/// whichever operation submitted them — while it still answers with the
/// submission's own identity, and the execution it handed over still reaches a
/// terminal status of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_submit_that_asks_for_no_wait_reports_no_state() {
    let emulator = Emulator::new();
    let mut submitted: Vec<(&'static str, String)> = Vec::new();

    for (index, row) in rows().iter().enumerate() {
        // Each row runs on a database of its own, so the rows' executions do not
        // queue behind each other.
        let request = row.request(&format!("dev{index}"));
        for attempt in 0..SUBMISSIONS_PER_ROW {
            let response = emulator.ok(row.operation(), &request).await;
            for member in WAITED_MEMBERS {
                assert!(
                    response[member].is_null(),
                    "case {} ({}, submission {attempt}): a submit that asks for no wait must \
                     report no {member}, got {response}",
                    row.label,
                    row.operation()
                );
            }
            // What it IS answered with: the submission as this request accepted
            // it, read back member by member.
            assert!(
                response["Id"].is_string(),
                "case {} (submission {attempt}): an accepted submission is answered with its Id, \
                 got {response}",
                row.label
            );
            assert!(
                response["CreatedAt"].is_number(),
                "case {} (submission {attempt}): an accepted submission reports when it was \
                 created, got {response}",
                row.label
            );
            assert_eq!(
                response["ClusterIdentifier"],
                json!("my-cluster"),
                "case {} (submission {attempt}): an accepted submission reports the target it \
                 runs on, got {response}",
                row.label
            );
            assert_eq!(
                response["Database"],
                json!(format!("dev{index}")),
                "case {} (submission {attempt}): an accepted submission reports its database, \
                 got {response}",
                row.label
            );
            assert_eq!(
                response["DbUser"],
                json!("awsuser"),
                "case {} (submission {attempt}): an accepted submission reports its database \
                 user, got {response}",
                row.label
            );
            assert!(
                response["RedshiftPid"].is_number(),
                "case {} (submission {attempt}): an accepted submission reports the backend \
                 process it was accepted on, got {response}",
                row.label
            );
            assert_eq!(
                response["SessionId"].is_string(),
                row.session,
                "case {} (submission {attempt}): a submission reports a SessionId exactly when it \
                 asked for a session, got {response}",
                row.label
            );
            submitted.push((row.label, id_of(&response)));
        }
    }

    // The execution each of those submissions handed over is the SUBMISSION's,
    // so every one of them reaches a terminal status on its own — which is what
    // the answer above deliberately does not report.
    for (label, id) in &submitted {
        let described = wait_for_terminal(&emulator, label, id).await;
        let status = described["Status"].as_str().unwrap_or_default();
        assert!(
            TERMINAL_STATUSES.contains(&status),
            "case {label}: a submission nobody waited for must still reach a terminal status, \
             got {described}"
        );
        assert!(
            described["Duration"].as_i64().unwrap_or_default() > 0,
            "case {label}: a submission that reached {status} reports how long its execution \
             took, got {described}"
        );
    }
}

/// And the other half of the rule: a submit that NAMES a wait is answered with
/// the state the submission has reached — whichever wait the model admits it
/// asks for, and for the same rows.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_submit_that_names_a_wait_is_answered_with_the_state_it_reached() {
    let emulator = Emulator::new();

    // Every wait the model admits (`WaitTimeSeconds`, range 1..30): the shortest
    // one, which a slow statement outlasts, and the longest one, which covers
    // the service's own execution bound. What decides whether the two members
    // are reported is that a wait was named, so both ends must report them.
    let waits = [SHORTEST_MODELLED_WAIT_SECONDS, LONGEST_MODELLED_WAIT_SECONDS];
    let mut database = 0;

    for wait in waits {
        for row in rows().iter() {
            // A database per (row, wait), so neither queues behind the other.
            database += 1;
            let mut request = row.request(&format!("waited{database}"));
            request["WaitTimeSeconds"] = json!(wait);
            let response = emulator.ok(row.operation(), &request).await;
            let answered = response["Status"].as_str().unwrap_or_default().to_string();
            assert!(
                MODELLED_STATUSES.contains(&answered.as_str()),
                "case {} ({}, wait {wait}s): a submit that named a wait must be answered with one \
                 of the modelled statuses {MODELLED_STATUSES:?}, got {response}",
                row.label,
                row.operation()
            );
            // Whether the submission has a result set is known once it has
            // stopped, so it is reported to this caller exactly then.
            assert_eq!(
                response["HasResultSet"].is_boolean(),
                TERMINAL_STATUSES.contains(&answered.as_str()),
                "case {} (wait {wait}s): a waited submit reports HasResultSet exactly once the \
                 submission has stopped, got {response}",
                row.label
            );
            // The same record, read back: the submit's answer is the statement's
            // state and not a status assembled for that one response.
            let described = emulator
                .ok("DescribeStatement", &json!({"Id": id_of(&response)}))
                .await;
            assert!(
                MODELLED_STATUSES.contains(&described["Status"].as_str().unwrap_or_default()),
                "case {}: the record must report a modelled status, got {described}",
                row.label
            );
        }
    }
}

/// A wait that covers the service's own execution bound is answered with the
/// verdict itself, for every row of the table.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_submit_whose_wait_covers_the_execution_is_answered_with_its_verdict() {
    let emulator = Emulator::new();

    for (index, row) in rows().iter().enumerate() {
        let mut request = row.request(&format!("covered{index}"));
        request["WaitTimeSeconds"] = json!(WAIT_SECONDS);
        let response = emulator.ok(row.operation(), &request).await;
        let answered = response["Status"].as_str().unwrap_or_default();
        assert!(
            TERMINAL_STATUSES.contains(&answered),
            "case {} ({}): a submit whose wait covers the execution must be answered with the \
             status it reached, got {response}",
            row.label,
            row.operation()
        );
        let described = emulator
            .ok("DescribeStatement", &json!({"Id": id_of(&response)}))
            .await;
        assert_eq!(
            described["Status"], response["Status"],
            "case {}: the status the submit answered with must be the one the record reports, \
             got {described} after {response}",
            row.label
        );
    }
}

/// The rule holds for an IDEMPOTENT replay too: the answer a `ClientToken`
/// replay is given reports the state only when THAT request named a wait, so a
/// client cannot learn a statement's state from a submit it did not wait on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_idempotent_replay_reports_state_only_when_it_names_a_wait() {
    let emulator = Emulator::new();

    for (index, row) in rows().iter().enumerate() {
        let token = format!("replayed-token-{index}");
        let mut request = row.request(&format!("replay{index}"));
        request["ClientToken"] = json!(token);

        // The first submit, with no wait: no state reported.
        let first = emulator.ok(row.operation(), &request).await;
        for member in WAITED_MEMBERS {
            assert!(
                first[member].is_null(),
                "case {} ({}): the first submit asked for no wait, so it must report no {member}, \
                 got {first}",
                row.label,
                row.operation()
            );
        }
        let id = id_of(&first);

        // Replayed with no wait: the same submission, still with no state.
        let replayed = emulator.ok(row.operation(), &request).await;
        assert_eq!(
            id_of(&replayed),
            id,
            "case {}: a replayed token must answer with the submission the first call made, got \
             {replayed}",
            row.label
        );
        for member in WAITED_MEMBERS {
            assert!(
                replayed[member].is_null(),
                "case {} ({}): a replay that asks for no wait must report no {member}, got \
                 {replayed}",
                row.label,
                row.operation()
            );
        }

        // Replayed WITH a wait: the same submission, now reporting the state it
        // has reached.
        request["WaitTimeSeconds"] = json!(WAIT_SECONDS);
        let waited = emulator.ok(row.operation(), &request).await;
        assert_eq!(
            id_of(&waited),
            id,
            "case {}: a replayed token must answer with the submission the first call made, got \
             {waited}",
            row.label
        );
        assert!(
            MODELLED_STATUSES.contains(&waited["Status"].as_str().unwrap_or_default()),
            "case {}: a replay that names a wait must report the state the submission reached, \
             got {waited}",
            row.label
        );
    }
}
