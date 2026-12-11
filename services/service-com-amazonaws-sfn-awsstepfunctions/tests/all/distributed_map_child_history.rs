// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the HISTORY of a DISTRIBUTED `Map` state's child workflow
//! executions, driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **`GetExecutionHistory` "returns the history of the
//! specified execution as a list of events", and the states an item's `ItemProcessor` ran
//! are the CHILD workflow execution's own — so that child's history holds them, between
//! the `ExecutionStarted` it opens with and the terminal event it ends on, each numbered
//! in order and naming the state it belongs to.** The parent execution records the Map Run
//! instead, which `distributed_map_run_history` pins.
//!
//! The rows differ along what the rule generalises over: how many states the processor
//! runs, their types, and the outcome the child reached (one that succeeded, and one that
//! failed inside the run's tolerated-failure budget).
//!
//! Nothing here asserts on how fast the host runs: the wait is for the CONDITION (the
//! execution leaving `RUNNING`) under the harness's own generous deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs` picks this
//! file up, so it is reached through `crate::state_machine_lifecycle`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// A state machine whose one state is a DISTRIBUTED `Map` over one item, each item's own
/// child workflow execution running `states` from `start_at`, tolerating `tolerated`
/// failed items.
fn definition(start_at: &str, states: Value, tolerated: i64) -> String {
    json!({
        "StartAt": "Fan",
        "States": {
            "Fan": {
                "Type": "Map",
                "Items": [{ "id": 0 }],
                "ToleratedFailureCount": tolerated,
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
                    "StartAt": start_at,
                    "States": states,
                },
                "End": true,
            },
        },
    })
    .to_string()
}

/// The ARN of the one child workflow execution the execution `execution_arn`'s Map Run
/// started.
async fn child_of(emulator: &Emulator, case: &str, execution_arn: &str) -> String {
    let listed = emulator
        .ok("ListMapRuns", &json!({ "executionArn": execution_arn }))
        .await;
    let runs = listed
        .get("mapRuns")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a mapRuns list in {listed:?}"));
    let map_run = string(
        runs.first()
            .unwrap_or_else(|| panic!("case {case:?}: expected one Map Run, got {runs:?}")),
        "mapRunArn",
    );
    let listed = emulator
        .ok("ListExecutions", &json!({ "mapRunArn": map_run }))
        .await;
    let children = listed
        .get("executions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an executions list in {listed:?}"));
    assert_eq!(
        children.len(),
        1,
        "case {case:?}: expected the one child the run started, got {children:?}"
    );
    string(&children[0], "executionArn")
}

/// The `(id, previousEventId, type, stateName)` of every event in `execution_arn`'s
/// history.
async fn history(emulator: &Emulator, execution_arn: &str) -> Vec<(i64, i64, String, String)> {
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
        .map(|event| {
            (
                event.get("id").and_then(Value::as_i64).unwrap_or(-1),
                event
                    .get("previousEventId")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                string(event, "type"),
                event
                    .get("stateEnteredEventDetails")
                    .or_else(|| event.get("stateExitedEventDetails"))
                    .and_then(|details| details.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// RULE: the states an item's `ItemProcessor` ran are the child workflow execution's own,
/// so the child's history holds them between its `ExecutionStarted` and the terminal event
/// it ends on — in order, numbered from the first, each event naming the state it belongs
/// to.
#[tokio::test]
async fn a_child_executions_history_holds_the_states_its_processor_ran() {
    let emulator = Emulator::new();

    // (case, StartAt, the processor's states, tolerated failures, the event types the
    // child's history holds)
    let rows: [(&str, &str, Value, i64, Vec<&str>); 3] = [
        (
            "one Pass state",
            "Only",
            json!({ "Only": { "Type": "Pass", "End": true } }),
            0,
            vec![
                "ExecutionStarted",
                "PassStateEntered",
                "PassStateExited",
                "ExecutionSucceeded",
            ],
        ),
        (
            "a Pass state and a Wait state after it",
            "First",
            json!({
                "First": { "Type": "Pass", "Next": "Then" },
                "Then": { "Type": "Wait", "Seconds": 1, "End": true },
            }),
            0,
            vec![
                "ExecutionStarted",
                "PassStateEntered",
                "PassStateExited",
                "WaitStateEntered",
                "WaitStateExited",
                "ExecutionSucceeded",
            ],
        ),
        (
            "a child that fails inside the tolerated budget",
            "Break",
            json!({ "Break": { "Type": "Fail", "Error": "ItemBroke", "Cause": "on purpose" } }),
            1,
            vec!["ExecutionStarted", "FailStateEntered", "ExecutionFailed"],
        ),
    ];

    for (index, (case, start_at, states, tolerated, expected)) in rows.into_iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("child-history-{index}"),
            &definition(start_at, states, tolerated),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        // The parent reaches its own outcome once the run's items are done, so the child
        // is finished by then.
        settled_execution(&emulator, case, &execution).await;
        let child = child_of(&emulator, case, &execution).await;
        let events = history(&emulator, &child).await;

        let kinds: Vec<&str> = events.iter().map(|(_, _, kind, _)| kind.as_str()).collect();
        assert_eq!(
            kinds, expected,
            "case {case:?}: expected the child's own states in its history, got {events:?}"
        );
        // "Each event is numbered in order", from the event the execution opened with,
        // and each names the one before it; the event after an `ExecutionStarted` has no
        // predecessor.
        for (position, (id, previous, kind, _)) in events.iter().enumerate() {
            let expected_id = i64::try_from(position + 1).expect("a small count");
            assert_eq!(
                *id, expected_id,
                "case {case:?}: expected event {position} to carry id {expected_id}, got \
                 {events:?}"
            );
            let expected_previous = match position {
                0 | 1 => 0,
                _ => expected_id - 1,
            };
            assert_eq!(
                *previous, expected_previous,
                "case {case:?}: expected event {kind} to follow {expected_previous}, got \
                 {events:?}"
            );
        }
        // And each state event NAMES the state it belongs to, which is how a client reads
        // per-item diagnosis off a child.
        for (_, _, kind, state_name) in &events {
            if kind.ends_with("StateEntered") || kind.ends_with("StateExited") {
                assert!(
                    !state_name.is_empty(),
                    "case {case:?}: expected the state's own name on {kind}, got {events:?}"
                );
            }
        }
        let first = events
            .iter()
            .find(|(_, _, kind, _)| kind.ends_with("StateEntered"))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a state entry in {events:?}"));
        assert_eq!(
            first.3, start_at,
            "case {case:?}: expected the processor's own entry point to be entered first, \
             got {events:?}"
        );
    }
}
