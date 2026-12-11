// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ACTIVITY TASKS a `Task` state scheduled from inside a
//! CONCURRENT unit of one execution schedules — an inline `Map` state's iteration, and a
//! `Parallel` branch inside one — driven over this service's own wire protocol
//! (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the
//! production `MultiServiceRouter`, so what is asserted is what a signed AWS SDK request
//! observes.
//!
//! ONE rule, asserted over tables: **a `Task` state whose `Resource` names an activity
//! queues its task under that activity whichever unit of the definition reached it, and
//! the unit waits there — so `GetActivityTask` hands that task out like any other, the
//! worker's reply is that state's result and carries the unit on, and a failure that
//! stops the unit while a worker still holds its task aborts the task.**
//!
//! An inline `Map`'s iteration is such a unit, so the execution around it stays `RUNNING`
//! while a worker holds the iteration's task, the iteration's own events are the
//! execution's history, and the state has a result only once every iteration has one.
//!
//! The rows differ along what the rule generalises over: how many items the state fans out
//! over, how many of them its `MaxConcurrency` admits at once, how deep inside the
//! iteration the scheduling state sits (directly, and inside a `Parallel` branch of the
//! iteration's own), and which reply the worker sends.
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION (a token
//! being handed out, an execution leaving `RUNNING`) under a generous deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `string`) is the one
//! `state_machine_lifecycle` builds and the activity helpers are `activity_tasks`';
//! `tests/all/main.rs` picks this file up, so each is reached through `crate::<module>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::activity_tasks::{create_activity, poll};
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, error_code, settled_execution, start_execution, string,
    Emulator,
};

/// How often a condition is looked at again, and how long it is waited for at all. The
/// wait is for the CONDITION, so the deadline is generous and a host that gets there
/// quickly spends none of it.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`].
const DEADLINE: Duration = Duration::from_secs(60);

/// The name the workers below poll under, which the service only logs.
const WORKER: &str = "iteration-worker";

/// The bound the iteration's `Task` state declares on its task, in seconds: long enough
/// that no row below is answered by the clock instead of by its worker.
const TASK_BOUND_SECONDS: u64 = 600;

/// How deep inside the iteration the state that schedules the activity task sits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Nesting {
    /// The iteration's own first state is the `Task` state.
    Directly,
    /// The iteration runs a `Parallel` whose one branch holds it, so the task is two
    /// concurrent units deep.
    InAParallelBranch,
}

/// The `Task` state that schedules a task of `activity_arn`.
fn activity_task(activity_arn: &str) -> Value {
    json!({
        "Type": "Task",
        "Resource": activity_arn,
        "TimeoutSeconds": TASK_BOUND_SECONDS,
        "End": true,
    })
}

/// The states ONE iteration runs, with the scheduling state at `nesting`.
fn processor(activity_arn: &str, nesting: Nesting) -> Value {
    match nesting {
        Nesting::Directly => json!({
            "StartAt": "Ship",
            "States": { "Ship": activity_task(activity_arn) },
        }),
        // The branch's output is an array of one, which the `Parallel`'s `OutputPath`
        // unwraps, so both rows produce the same shape for the item.
        Nesting::InAParallelBranch => json!({
            "StartAt": "Both",
            "States": {
                "Both": {
                    "Type": "Parallel",
                    "Branches": [{
                        "StartAt": "Ship",
                        "States": { "Ship": activity_task(activity_arn) },
                    }],
                    "OutputPath": "$[0]",
                    "End": true,
                },
            },
        }),
    }
}

/// A state machine whose one state is an INLINE `Map` over the items its input carries,
/// admitting `concurrency` of them at a time, each iteration scheduling a task of
/// `activity_arn` at `nesting`. `extra` carries whatever other members the `Map` state
/// declares.
fn definition(activity_arn: &str, concurrency: i64, nesting: Nesting, extra: Value) -> String {
    let mut map_state = json!({
        "Type": "Map",
        "ItemsPath": "$.items",
        "MaxConcurrency": concurrency,
        "ItemProcessor": processor(activity_arn, nesting),
        "End": true,
    });
    let members = map_state.as_object_mut().expect("the state is an object");
    if let Value::Object(extra) = extra {
        for (member, value) in extra {
            members.insert(member, value);
        }
    }
    json!({ "StartAt": "Fan", "States": { "Fan": map_state } }).to_string()
}

/// The execution input of a run over `items` items, each item a document of its own so a
/// worker can tell which item it was handed.
fn input(items: i64) -> String {
    let items: Vec<Value> = (0..items).map(|id| json!({ "id": id })).collect();
    json!({ "items": items }).to_string()
}

/// The `(taskToken, input)` of one task of `activity_arn`, polled for again until a
/// worker is handed one or [`DEADLINE`] passes.
///
/// The wait is for the CONDITION — a task being available — because what queues the task
/// of a later item is the `Map` state starting that item, which happens when an earlier
/// one is answered.
async fn handed_a_task(emulator: &Emulator, case: &str, activity_arn: &str) -> (String, Value) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answer = poll(emulator, activity_arn, Some(WORKER)).await;
        if let Some(token) = answer.get("taskToken").and_then(Value::as_str) {
            let text = answer
                .get("input")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected the task's input in {answer:?}"));
            let input: Value = serde_json::from_str(text)
                .unwrap_or_else(|_| panic!("case {case:?}: expected JSON input, got {text:?}"));
            return (token.to_string(), input);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a task to be handed out, got {answer:?}"
        );
        tokio::time::sleep(POLL).await;
    }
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

/// RULE: a task an INLINE `Map` iteration scheduled is queued under its activity like any
/// other, so every iteration the state has started has a task a worker is handed — and
/// the worker's reply is that state's result, which carries the iteration on, so the
/// `Map` state's own output holds one entry per item once they are all answered.
#[tokio::test]
async fn an_inline_map_iterations_activity_task_is_handed_out_and_answered() {
    let emulator = Emulator::new();

    // (case, items, MaxConcurrency, how deep the scheduling state sits)
    let rows: [(&str, i64, i64, Nesting); 5] = [
        ("one item", 1, 1, Nesting::Directly),
        ("two items, both admitted at once", 2, 2, Nesting::Directly),
        ("three items, one at a time", 3, 1, Nesting::Directly),
        ("two items with no declared limit", 2, 0, Nesting::Directly),
        (
            "two items whose task sits in a Parallel branch",
            2,
            2,
            Nesting::InAParallelBranch,
        ),
    ];

    for (index, (case, items, concurrency, nesting)) in rows.into_iter().enumerate() {
        let activity = create_activity(&emulator, &format!("inline-map-{index}")).await;
        let machine = create_machine(
            &emulator,
            &format!("inline-map-{index}"),
            &definition(&activity, concurrency, nesting, json!({})),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", &input(items)).await;

        // One task per item, each handed out carrying the item that iteration was given,
        // and each answered with a result of its own. A row whose concurrency admits
        // fewer items than it has proves the next item is STARTED once an earlier one is
        // answered — the poll below is what waits for its task.
        let mut handed: Vec<i64> = Vec::new();
        for _ in 0..items {
            let (token, task_input) = handed_a_task(&emulator, case, &activity).await;
            assert!(
                !token.is_empty(),
                "case {case:?}: expected a non-empty taskToken, got {token:?}"
            );
            let id = task_input
                .get("id")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| panic!("case {case:?}: expected the item, got {task_input:?}"));
            handed.push(id);
            // While a worker holds the task the execution has no outcome: its `Map` state
            // is still working on its items.
            let described = describe_execution(&emulator, &execution).await;
            assert_eq!(
                described.get("status").and_then(Value::as_str),
                Some("RUNNING"),
                "case {case:?}: expected the execution to be RUNNING, got {described:?}"
            );
            emulator
                .ok(
                    "SendTaskSuccess",
                    &json!({
                        "taskToken": token,
                        "output": json!({ "by": id }).to_string(),
                    }),
                )
                .await;
        }
        handed.sort_unstable();
        assert_eq!(
            handed,
            (0..items).collect::<Vec<i64>>(),
            "case {case:?}: expected one task per item, each carrying its own item"
        );

        // Every iteration answered: "the output is a JSON array, where each element is
        // the result of an iteration", in item order, carrying what the worker replied.
        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the execution to succeed, got {settled:?}"
        );
        let output: Value = serde_json::from_str(&string(&settled, "output"))
            .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON output in {settled:?}"));
        let expected: Vec<Value> = (0..items).map(|id| json!({ "by": id })).collect();
        assert_eq!(
            output,
            Value::Array(expected),
            "case {case:?}: expected the iterations' own results in item order, got {output:?}"
        );

        // And the iterations' own events are the ENCLOSING execution's history: one
        // scheduling, claim and closure per item, under the `Map` state's own iteration
        // events.
        let kinds = history(&emulator, &execution).await;
        for (event, expected) in [
            ("MapIterationStarted", items),
            ("MapIterationSucceeded", items),
            ("ActivityScheduled", items),
            ("ActivityStarted", items),
            ("ActivitySucceeded", items),
        ] {
            let seen = i64::try_from(kinds.iter().filter(|kind| *kind == event).count())
                .expect("a small count");
            assert_eq!(
                seen, expected,
                "case {case:?}: expected {expected} {event} events, got {kinds:?}"
            );
        }
    }
}

/// RULE, continued: the reply is the result of the state that scheduled the task, so a
/// worker that reports its task FAILED fails that state — and the failure travels out of
/// the iteration exactly as an iteration's own failure does, so the `Map` state's `Catch`
/// answers for it where it names the error and the execution fails with it where nothing
/// does.
#[tokio::test]
async fn a_reported_failure_fails_the_iteration_and_reaches_the_map_states_catch() {
    let emulator = Emulator::new();

    const ERROR: &str = "WorkerBroke";

    // (case, the Map state's extra members, the status, the error the execution reports)
    let rows: [(&str, Value, &str, Option<&str>); 2] = [
        ("no catcher", json!({}), "FAILED", Some(ERROR)),
        (
            "a catcher naming the worker's error",
            json!({
                "Catch": [{ "ErrorEquals": [ERROR], "Next": "Recovered" }],
                "End": Value::Null,
                "Next": "Recovered",
            }),
            "SUCCEEDED",
            None,
        ),
    ];

    for (index, (case, extra, status, error)) in rows.into_iter().enumerate() {
        let activity = create_activity(&emulator, &format!("inline-map-failed-{index}")).await;
        let mut machine_definition: Value = serde_json::from_str(&definition(
            &activity,
            1,
            Nesting::Directly,
            extra,
        ))
        .expect("the definition is JSON");
        let states = machine_definition
            .pointer_mut("/States")
            .and_then(Value::as_object_mut)
            .expect("the states");
        // The state a catcher takes the execution on at, which carries the error output
        // through: a row with no catcher declares none, because no transition would
        // reach it.
        if error.is_none() {
            states.insert(
                "Recovered".to_string(),
                json!({ "Type": "Pass", "End": true }),
            );
        }
        // A `Map` state a catcher leaves carries no `End`, which the row's own members
        // replaced with a `Next`: the null the table wrote is removed here.
        let map_state = machine_definition
            .pointer_mut("/States/Fan")
            .and_then(Value::as_object_mut)
            .expect("the Map state");
        if map_state.get("End").is_some_and(Value::is_null) {
            map_state.remove("End");
        }
        let machine = create_machine(
            &emulator,
            &format!("inline-map-failed-{index}"),
            &machine_definition.to_string(),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", &input(1)).await;

        let (token, _) = handed_a_task(&emulator, case, &activity).await;
        emulator
            .ok(
                "SendTaskFailure",
                &json!({
                    "taskToken": token,
                    "error": ERROR,
                    "cause": "the worker reported this iteration failed",
                }),
            )
            .await;

        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some(status),
            "case {case:?}: expected the execution to be {status}, got {settled:?}"
        );
        assert_eq!(
            settled.get("error").and_then(Value::as_str),
            error,
            "case {case:?}: expected the error {error:?}, got {settled:?}"
        );
        let kinds = history(&emulator, &execution).await;
        assert!(
            kinds.iter().any(|kind| kind == "ActivityFailed")
                && kinds.iter().any(|kind| kind == "MapIterationFailed"),
            "case {case:?}: expected the iteration's own failure in the history, got {kinds:?}"
        );
    }
}

/// RULE, continued: the unit the task was scheduled in need not be a `Map` iteration —
/// a `Parallel` branch is such a unit too, so a branch that FAILS stops its siblings and
/// the task each of them was holding is aborted: every `Task` state the failure caught in
/// flight records that it was aborted, the failing one included, because the work it
/// handed over was stopped rather than finished.
#[tokio::test]
async fn a_failing_branch_aborts_the_task_its_sibling_branch_was_holding() {
    let emulator = Emulator::new();

    let case = "two branches each holding a task, one reported failed";
    let activity = create_activity(&emulator, "parallel-aborted").await;
    let machine_definition = json!({
        "StartAt": "Both",
        "States": {
            "Both": {
                "Type": "Parallel",
                "Branches": [
                    {
                        "StartAt": "One",
                        "States": { "One": activity_task(&activity) },
                    },
                    {
                        "StartAt": "Two",
                        "States": { "Two": activity_task(&activity) },
                    },
                ],
                "End": true,
            },
        },
    })
    .to_string();
    let machine = create_machine(&emulator, "parallel-aborted", &machine_definition).await;
    let execution = start_execution(&emulator, &machine, "only", "{}").await;

    // Both branches hand their work over, so a worker is handed one task per branch.
    let (first, _) = handed_a_task(&emulator, case, &activity).await;
    let (second, _) = handed_a_task(&emulator, case, &activity).await;

    emulator
        .ok(
            "SendTaskFailure",
            &json!({
                "taskToken": first,
                "error": "WorkerBroke",
                "cause": "the worker reported this branch failed",
            }),
        )
        .await;

    let settled = settled_execution(&emulator, case, &execution).await;
    assert_eq!(
        settled.get("status").and_then(Value::as_str),
        Some("FAILED"),
        "case {case:?}: expected the branch's failure to end the execution, got {settled:?}"
    );

    // Two `Task` states were entered and two were aborted: the one whose worker reported
    // the failure, whose own work never finished, and the sibling's, which a worker was
    // still holding when the state failed.
    let kinds = history(&emulator, &execution).await;
    for (event, expected) in [
        ("TaskStateEntered", 2),
        ("ActivityScheduled", 2),
        ("TaskStateAborted", 2),
        ("ParallelStateFailed", 1),
    ] {
        let seen = kinds.iter().filter(|kind| *kind == event).count();
        assert_eq!(
            seen, expected,
            "case {case:?}: expected {expected} {event} event(s), got {kinds:?}"
        );
    }

    // And the token the sibling's worker still holds answers nothing.
    let (status, body) = emulator
        .call(
            "SendTaskSuccess",
            &json!({ "taskToken": second, "output": r#"{"late":true}"# }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the late reply to be refused, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "TaskTimedOut",
        "case {case:?}: expected TaskTimedOut, got {body:?}"
    );
}

/// RULE, continued: a failure that stops the `Map` state's work while a worker still
/// holds an iteration's task aborts that task — the iteration is reported aborted rather
/// than left running, and the token the worker holds answers nothing afterwards, because
/// the task it names has been closed.
#[tokio::test]
async fn a_sibling_iterations_failure_aborts_the_iteration_holding_a_task() {
    let emulator = Emulator::new();

    let case = "one item fails while its sibling holds a task";
    let activity = create_activity(&emulator, "inline-map-aborted").await;
    // Two items, both admitted at once: the item whose `id` is 0 hands its work to a
    // worker, and the other fails on its own.
    let machine_definition = json!({
        "StartAt": "Fan",
        "States": {
            "Fan": {
                "Type": "Map",
                "ItemsPath": "$.items",
                "MaxConcurrency": 2,
                "ItemProcessor": {
                    "StartAt": "Which",
                    "States": {
                        "Which": {
                            "Type": "Choice",
                            "Choices": [{
                                "Variable": "$.id",
                                "NumericEquals": 0,
                                "Next": "Ship",
                            }],
                            "Default": "Break",
                        },
                        "Ship": activity_task(&activity),
                        "Break": { "Type": "Fail", "Error": "ItemBroke", "Cause": "this item fails" },
                    },
                },
                "End": true,
            },
        },
    })
    .to_string();
    let machine = create_machine(&emulator, "inline-map-aborted", &machine_definition).await;
    let execution = start_execution(&emulator, &machine, "only", &input(2)).await;

    let (token, task_input) = handed_a_task(&emulator, case, &activity).await;
    assert_eq!(
        task_input.get("id").and_then(Value::as_i64),
        Some(0),
        "case {case:?}: expected the item that hands its work over, got {task_input:?}"
    );

    // The sibling's failure is the `Map` state's, so the execution fails with it.
    let settled = settled_execution(&emulator, case, &execution).await;
    assert_eq!(
        settled.get("status").and_then(Value::as_str),
        Some("FAILED"),
        "case {case:?}: expected the sibling's failure to end the execution, got {settled:?}"
    );
    assert_eq!(
        settled.get("error").and_then(Value::as_str),
        Some("ItemBroke"),
        "case {case:?}: expected the failing item's own error, got {settled:?}"
    );

    // The iteration that was holding the task is reported ABORTED, with the state it was
    // waiting at aborted too: it was stopped rather than never started. ONE of each, for
    // the one iteration the failure caught in flight — the iteration that FAILED reported
    // its own failure and is not aborted beside it.
    let kinds = history(&emulator, &execution).await;
    for (event, expected) in [
        ("ActivityScheduled", 1),
        ("TaskStateAborted", 1),
        ("MapIterationAborted", 1),
        ("MapIterationFailed", 1),
    ] {
        let seen = kinds.iter().filter(|kind| *kind == event).count();
        assert_eq!(
            seen, expected,
            "case {case:?}: expected {expected} {event} event(s), got {kinds:?}"
        );
    }

    // And the token the worker still holds names a task that has been closed.
    let (status, body) = emulator
        .call(
            "SendTaskSuccess",
            &json!({ "taskToken": token, "output": r#"{"late":true}"# }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the late reply to be refused, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "TaskTimedOut",
        "case {case:?}: expected TaskTimedOut, got {body:?}"
    );
}
