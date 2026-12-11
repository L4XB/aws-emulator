// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a DISTRIBUTED `Map` state's TOLERATED-FAILURE THRESHOLD does
//! to the items the run has not started, driven over this service's own wire protocol
//! (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the
//! production `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **the threshold is "the maximum number of failed
//! items before the Map Run fails", so once the items that failed are past it the run has
//! FAILED and the items it had not reached are never started — they are counted as items
//! the run has not started (`itemCounts.pending`), and no child workflow execution exists
//! for them — while failures INSIDE the threshold leave the run working through every
//! item.**
//!
//! The rows differ along what the rule generalises over: how many items the state fans out
//! over, which member states the threshold (`ToleratedFailureCount`,
//! `ToleratedFailurePercentage`, neither), where the failing item sits in the array, and
//! whether the failures end up inside the threshold or past it.
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION (the Map
//! Run leaving `RUNNING`) under a generous deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `string`) is the one
//! `state_machine_lifecycle` builds; `tests/all/main.rs` picks this file up, so it is
//! reached through `crate::state_machine_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{create_machine, start_execution, string, Emulator};

/// How often a condition is looked at again, and how long it is waited for at all.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`]: generous, because what is waited for is the CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);

/// A state machine whose one state is a DISTRIBUTED `Map` over `items`, one item at a
/// time, with the tolerated-failure members `declared` states. An item whose `ok` is
/// `false` fails its own child workflow execution.
fn definition(items: Value, declared: Value) -> String {
    let mut state = json!({
        "Type": "Map",
        "Items": items,
        "MaxConcurrency": 1,
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
            "StartAt": "Which",
            "States": {
                "Which": {
                    "Type": "Choice",
                    "Choices": [{ "Variable": "$.ok", "BooleanEquals": false, "Next": "Break" }],
                    "Default": "Keep",
                },
                "Keep": { "Type": "Pass", "End": true },
                "Break": { "Type": "Fail", "Error": "ItemBroke", "Cause": "this item failed" },
            },
        },
        "End": true,
    });
    if let Value::Object(declared) = declared {
        for (member, value) in declared {
            state[member] = value;
        }
    }
    json!({ "StartAt": "Fan", "States": { "Fan": state } }).to_string()
}

/// `items` items, the one at `fails_at` failing.
fn items(items: usize, fails_at: usize) -> Value {
    Value::Array(
        (0..items)
            .map(|index| json!({ "id": index, "ok": index != fails_at }))
            .collect(),
    )
}

/// The ARN of the one Map Run `execution_arn` started.
async fn map_run_of(emulator: &Emulator, case: &str, execution_arn: &str) -> String {
    let listed = emulator
        .ok("ListMapRuns", &json!({ "executionArn": execution_arn }))
        .await;
    let runs = listed
        .get("mapRuns")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a mapRuns list in {listed:?}"));
    assert_eq!(
        runs.len(),
        1,
        "case {case:?}: expected the one Map Run the state started, got {runs:?}"
    );
    string(&runs[0], "mapRunArn")
}

/// The record of the Map Run `map_run_arn` once it has left `RUNNING`, looked for again
/// until it has or [`DEADLINE`] passes.
async fn settled_map_run(emulator: &Emulator, case: &str, map_run_arn: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = emulator
            .ok("DescribeMapRun", &json!({ "mapRunArn": map_run_arn }))
            .await;
        if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the Map Run to settle, got {described:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// One item count of a described Map Run.
fn count(case: &str, described: &Value, member: &str) -> i64 {
    described
        .pointer(&format!("/itemCounts/{member}"))
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: expected an itemCounts.{member} in {described:?}"))
}

/// How many child workflow executions the Map Run really started.
async fn children_of(emulator: &Emulator, case: &str, map_run_arn: &str) -> usize {
    let listed = emulator
        .ok("ListExecutions", &json!({ "mapRunArn": map_run_arn }))
        .await;
    listed
        .get("executions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an executions list in {listed:?}"))
        .len()
}

/// RULE: the items a Map Run had not started when its failed items went past its
/// tolerated-failure threshold are never started — they stay counted as items the run has
/// not started and no child exists for them — while failures inside the threshold leave
/// every item run.
#[tokio::test]
async fn a_breached_threshold_leaves_the_items_the_run_had_not_started_pending() {
    let emulator = Emulator::new();

    // (case, items, which one fails, the threshold the state declares, the status the run
    //  reaches, how many items it started)
    let rows: [(&str, usize, usize, Value, &str, i64); 6] = [
        (
            "no threshold at all, so the first item's failure breaches it",
            4,
            0,
            json!({}),
            "FAILED",
            1,
        ),
        (
            "a zero percentage, which tolerates nothing either",
            4,
            0,
            json!({ "ToleratedFailurePercentage": 0 }),
            "FAILED",
            1,
        ),
        (
            "a count of one, which the second item's failure fits",
            4,
            1,
            json!({ "ToleratedFailureCount": 1 }),
            "SUCCEEDED",
            4,
        ),
        (
            "a count of nothing over three items, breached by the one that fails",
            3,
            0,
            json!({ "ToleratedFailureCount": 0 }),
            "FAILED",
            1,
        ),
        (
            "a percentage of 50, which one failure of four fits",
            4,
            2,
            json!({ "ToleratedFailurePercentage": 50 }),
            "SUCCEEDED",
            4,
        ),
        (
            "the LAST item failing, which the threshold does not tolerate",
            3,
            2,
            json!({}),
            "FAILED",
            3,
        ),
    ];

    for (index, (case, total, fails_at, declared, status, started)) in rows.into_iter().enumerate()
    {
        let machine = create_machine(
            &emulator,
            &format!("threshold-{index}"),
            &definition(items(total, fails_at), declared),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        let map_run = map_run_of(&emulator, case, &execution).await;
        let described = settled_map_run(&emulator, case, &map_run).await;

        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some(status),
            "case {case:?}: expected the Map Run to be {status}, got {described:?}"
        );
        let total = i64::try_from(total).expect("a small count");
        assert_eq!(
            count(case, &described, "total"),
            total,
            "case {case:?}: the run reports every item of the state, got {described:?}"
        );
        // The items it never started are the remainder, counted as items it has not
        // started; the ones it did start are counted under what they reached.
        assert_eq!(
            (
                count(case, &described, "pending"),
                count(case, &described, "succeeded"),
                count(case, &described, "failed"),
            ),
            (total - started, started - 1, 1),
            "case {case:?}: expected {started} of {total} items started, got {described:?}"
        );
        // And no child workflow execution exists for an item the run never began.
        assert_eq!(
            i64::try_from(children_of(&emulator, case, &map_run).await).expect("a small count"),
            started,
            "case {case:?}: expected one child per item the run started"
        );
    }
}
