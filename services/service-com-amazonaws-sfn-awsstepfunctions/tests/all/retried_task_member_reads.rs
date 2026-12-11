// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a `Task` state on an ACTIVITY whose own MEMBER could not be read,
//! driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule, asserted over tables: **a member of a `Task` state is read while the state
//! EXECUTES, so a member it could not read is that ATTEMPT's failure: the first retrier of
//! the state's `Retry` that names the error has the NEXT attempt read the members again
//! after the interval it declares — and that attempt schedules the state's activity task
//! as any first attempt does, so a worker is handed its token — while the state's `Catch`
//! answers for the failure only once the retriers that name it are spent.**
//!
//! The budget a `Retry` gives is the STATE's, so the attempts a read spent stay spent: a
//! failure a WORKER later reports for the task that attempt scheduled is weighed against
//! what is LEFT of that retrier rather than against a budget that restarted.
//!
//! The rows differ along what the rule generalises over: WHICH member could not be read
//! (`Arguments`, the document the worker is handed, and `TimeoutSeconds`, the bound on its
//! task), whether a retrier NAMES the error the read raised, how many attempts that
//! retrier has, and whether the state declares a catcher for the error a worker reports.
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION (a token
//! being handed out, the execution leaving `RUNNING`) under a generous deadline, and what
//! the store holds is read from the store rather than waited for.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the activity helpers are
//! `activity_tasks`'; `tests/all/main.rs` picks this file up, so each is reached through
//! `crate::<module>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::activity_tasks::{create_activity, poll, queued_tasks};
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// How often a condition is looked at again, and how long it is waited for at all.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`]: generous, because what is waited for is the CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);

/// The error the language names a JSONata expression that misevaluated with
/// ("States.QueryEvaluationError — the JSONata expression evaluation failed").
const QUERY_EVALUATION_ERROR: &str = "States.QueryEvaluationError";

/// The error a worker reports for its task in the budget table below.
const WORKER_ERROR: &str = "WorkerBroke";

/// A JSONata expression that MISEVALUATES on the state's first attempt and resolves
/// `resolved` on every attempt after it: multiplying a string is a type error the language
/// reports as a query-evaluation failure, and the attempt the state is on is what
/// `$$.State.RetryCount` reports — so the member can be read only by a RETRIED attempt.
fn unreadable_until_retried(resolved: &str) -> String {
    format!(r#"{{% $states.context.State.RetryCount = 0 ? "a" * 2 : {resolved} %}}"#)
}

/// Which MEMBER of the `Task` state cannot be read on its first attempt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Unreadable {
    /// `Arguments` — "the document the worker is handed".
    Arguments,
    /// `TimeoutSeconds` — the bound the state puts on its task.
    TimeoutSeconds,
}

/// The `Task` state under test: it names `activity_arn`, cannot read `member` on its first
/// attempt, and carries whatever `extra` members the row declares.
fn definition(activity_arn: &str, member: Unreadable, extra: Value) -> String {
    let mut state = json!({
        "Type": "Task",
        "QueryLanguage": "JSONata",
        "Resource": activity_arn,
        "End": true,
    });
    let members = state.as_object_mut().expect("the state is an object");
    match member {
        Unreadable::Arguments => {
            members.insert(
                "Arguments".to_string(),
                json!({ "bound": unreadable_until_retried("7") }),
            );
        }
        Unreadable::TimeoutSeconds => {
            members.insert(
                "TimeoutSeconds".to_string(),
                Value::String(unreadable_until_retried("600")),
            );
        }
    }
    if let Value::Object(extra) = extra {
        for (name, value) in extra {
            members.insert(name, value);
        }
    }
    let mut states = json!({ "Work": state });
    // The state a catcher takes the execution on at, declared only where a row names one.
    if members_name_a_catcher(&states) {
        states.as_object_mut().expect("an object").insert(
            "Recovered".to_string(),
            json!({ "Type": "Pass", "End": true }),
        );
    }
    json!({ "StartAt": "Work", "States": states }).to_string()
}

/// Whether the `Task` state declares a `Catch`, which is what makes its `Next` state part
/// of the definition.
fn members_name_a_catcher(states: &Value) -> bool {
    states.pointer("/Work/Catch").is_some()
}

/// A `Retry` array of one retrier naming `errors`, with `max_attempts` attempts and no
/// interval, so no row below waits for a span.
fn retry(errors: &[&str], max_attempts: u64) -> Value {
    json!([{
        "ErrorEquals": errors,
        "IntervalSeconds": 0,
        "MaxAttempts": max_attempts,
        "BackoffRate": 1.0,
    }])
}

/// The event types the execution `execution_arn`'s history holds, in order.
async fn history(emulator: &Emulator, execution_arn: &str) -> Vec<String> {
    let read = emulator
        .ok(
            "GetExecutionHistory",
            &json!({ "executionArn": execution_arn }),
        )
        .await;
    read.get("events")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an events list in {read:?}"))
        .iter()
        .map(|event| string(event, "type"))
        .collect()
}

/// How many events of `kind` that history holds.
fn count(kinds: &[String], kind: &str) -> usize {
    kinds.iter().filter(|held| *held == kind).count()
}

/// The `taskToken` of a task of `activity_arn`, polled for again until a worker is handed
/// one or [`DEADLINE`] passes.
async fn handed_a_task(emulator: &Emulator, case: &str, activity_arn: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answer = poll(emulator, activity_arn, Some("retry-worker")).await;
        if let Some(token) = answer.get("taskToken").and_then(Value::as_str) {
            return token.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a task to be handed out, got {answer:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: a retrier that names the error a member read raised makes the next attempt, and
/// THAT attempt schedules the state's activity task — so the history holds its scheduling,
/// a worker is handed its token, and the reply carries the state on. A failure no retrier
/// names schedules nothing at all.
#[tokio::test]
async fn a_retrier_that_names_the_read_failure_schedules_the_next_attempts_task() {
    let emulator = Emulator::new();

    // (case, the member that cannot be read, the errors the retrier names, its attempts)
    let rows: [(&str, Unreadable, &[&str], u64); 4] = [
        (
            "the Arguments document, retried by a retrier naming the error",
            Unreadable::Arguments,
            &[QUERY_EVALUATION_ERROR],
            1,
        ),
        (
            "the same, with attempts to spare",
            Unreadable::Arguments,
            &[QUERY_EVALUATION_ERROR],
            3,
        ),
        (
            "the TimeoutSeconds bound, retried by a retrier naming States.ALL",
            Unreadable::TimeoutSeconds,
            &["States.ALL"],
            2,
        ),
        (
            "a retrier that names ANOTHER error, so the read is not re-attempted",
            Unreadable::Arguments,
            &["Nope"],
            3,
        ),
    ];

    for (index, (case, member, errors, max_attempts)) in rows.into_iter().enumerate() {
        let retried = errors != ["Nope"];
        let activity = create_activity(&emulator, &format!("retried-member-{index}")).await;
        let machine = create_machine(
            &emulator,
            &format!("retried-member-{index}"),
            &definition(
                &activity,
                member,
                json!({ "Retry": retry(errors, max_attempts) }),
            ),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;

        // A read no retrier answers for is the state's own failure: nothing is scheduled,
        // so no worker can be handed anything — the counter-case that holds the rule to
        // the retriers that really name the error.
        if !retried {
            let settled = settled_execution(&emulator, case, &execution).await;
            assert_eq!(
                (
                    settled.get("status").and_then(Value::as_str),
                    settled.get("error").and_then(Value::as_str),
                ),
                (Some("FAILED"), Some(QUERY_EVALUATION_ERROR)),
                "case {case:?}: expected the unanswered read to end the execution, got \
                 {settled:?}"
            );
            let kinds = history(&emulator, &execution).await;
            assert_eq!(
                count(&kinds, "ActivityScheduled"),
                0,
                "case {case:?}: expected no task to be scheduled, got {kinds:?}"
            );
            assert_eq!(
                queued_tasks(&emulator, &activity),
                (0, 0),
                "case {case:?}: expected the activity's queue to be empty"
            );
            continue;
        }

        // The retried attempt read its members, so it scheduled the state's task and a
        // worker is handed it.
        let token = handed_a_task(&emulator, case, &activity).await;
        assert!(
            !token.is_empty(),
            "case {case:?}: expected a non-empty taskToken"
        );
        let kinds = history(&emulator, &execution).await;
        assert_eq!(
            (
                count(&kinds, "TaskStateEntered"),
                count(&kinds, "ActivityScheduled"),
            ),
            (1, 1),
            "case {case:?}: expected the attempt that read its members to schedule one \
             task, got {kinds:?}"
        );

        // And the worker's reply is that state's result, so the execution carries on.
        emulator
            .ok(
                "SendTaskSuccess",
                &json!({ "taskToken": token, "output": r#"{"ok":true}"# }),
            )
            .await;
        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the retried attempt's task to carry the state on, got \
             {settled:?}"
        );
    }
}

/// RULE, continued: the budget a `Retry` gives is the STATE's, so the attempt a READ spent
/// is left spent for the task that attempt scheduled — a failure a worker reports is
/// weighed against what is LEFT of the retrier, and the state's `Catch` answers once
/// nothing is.
#[tokio::test]
async fn the_attempt_a_read_spent_is_left_spent_for_the_workers_reply() {
    let emulator = Emulator::new();

    // (case, the retrier's MaxAttempts, a catcher for the worker's error, the tasks
    //  scheduled in all, the status the execution reaches)
    let rows: [(&str, u64, bool, usize, &str); 3] = [
        ("one attempt, spent by the read", 1, false, 1, "FAILED"),
        (
            "one attempt and a catcher for the worker's error",
            1,
            true,
            1,
            "SUCCEEDED",
        ),
        (
            "two attempts, one left for the worker's failure",
            2,
            false,
            2,
            "FAILED",
        ),
    ];

    for (index, (case, max_attempts, catches, scheduled, status)) in rows.into_iter().enumerate()
    {
        let activity = create_activity(&emulator, &format!("spent-budget-{index}")).await;
        let mut extra = json!({
            "Retry": retry(&[QUERY_EVALUATION_ERROR, WORKER_ERROR], max_attempts),
        });
        if catches {
            let members = extra.as_object_mut().expect("an object");
            members.insert(
                "Catch".to_string(),
                json!([{ "ErrorEquals": [WORKER_ERROR], "Next": "Recovered" }]),
            );
            members.insert("End".to_string(), Value::Null);
            members.insert("Next".to_string(), json!("Recovered"));
        }
        let mut machine_definition: Value =
            serde_json::from_str(&definition(&activity, Unreadable::Arguments, extra))
                .expect("the definition is JSON");
        // A state a catcher leaves carries a `Next` instead of an `End`.
        if let Some(state) = machine_definition
            .pointer_mut("/States/Work")
            .and_then(Value::as_object_mut)
        {
            if state.get("End").is_some_and(Value::is_null) {
                state.remove("End");
            }
        }
        let machine = create_machine(
            &emulator,
            &format!("spent-budget-{index}"),
            &machine_definition.to_string(),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;

        // Every task the state queues is answered with the same reported failure, so what
        // decides how many there are is the budget the read left.
        for _ in 0..scheduled {
            let token = handed_a_task(&emulator, case, &activity).await;
            emulator
                .ok(
                    "SendTaskFailure",
                    &json!({
                        "taskToken": token,
                        "error": WORKER_ERROR,
                        "cause": "the worker reported this task failed",
                    }),
                )
                .await;
        }

        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some(status),
            "case {case:?}: expected the execution to be {status}, got {settled:?}"
        );
        let kinds = history(&emulator, &execution).await;
        assert_eq!(
            count(&kinds, "ActivityScheduled"),
            scheduled,
            "case {case:?}: expected {scheduled} task(s) scheduled in all, got {kinds:?}"
        );
        // And nothing is queued once the budget is spent: the store holds no further task
        // for a worker to be handed.
        assert_eq!(
            queued_tasks(&emulator, &activity),
            (0, 0),
            "case {case:?}: expected no task left under the activity"
        );
    }
}
