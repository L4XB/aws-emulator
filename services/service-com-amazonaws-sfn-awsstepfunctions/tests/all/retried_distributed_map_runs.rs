// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Map Runs a RETRIED Distributed `Map` state starts, driven over
//! this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule: **each ATTEMPT at a Distributed `Map` state is a Map Run of its own** — a
//! resource with its own ARN, its own items and its own counts — so a state whose `Retry`
//! made N attempts has N Map Runs, reported in the order the attempts were made, and the
//! run of an attempt that failed is closed under that attempt's own failure while the run
//! of the attempt the state ended on carries the state's outcome.
//!
//! The rows span what the rule generalises over: how many attempts the retrier declares and
//! how many it spends (none, one, every one of them), and whether the state ends up
//! succeeding or failing.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `string`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs` declares
//! every suite of this target, so it is reached through `crate::state_machine_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, describe_execution, start_execution, string, Emulator,
};

/// How long a row waits for an execution to reach a terminal status, and how often it
/// looks: generous, because what it waits for is the emulator's own settle delay.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(25);

/// The error the items below fail their Map Run with.
const THRESHOLD_ERROR: &str = "States.ExceedToleratedFailureThreshold";

/// A DISTRIBUTED `Map` over two items, neither of which the run tolerates failing, with a
/// `Retry` of `attempts` further attempts on the threshold error. An item whose `ok` is
/// `false` fails its own child workflow execution.
fn definition(attempts: Option<i64>, items: Value) -> String {
    let mut state = json!({
        "Type": "Map",
        "Items": items,
        "ToleratedFailureCount": 0,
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
    if let Some(attempts) = attempts {
        state.as_object_mut().expect("the state is an object").insert(
            "Retry".to_string(),
            json!([{
                "ErrorEquals": [THRESHOLD_ERROR],
                "MaxAttempts": attempts,
                "IntervalSeconds": 1,
                "BackoffRate": 1,
            }]),
        );
    }
    json!({ "StartAt": "Fan", "States": { "Fan": state } }).to_string()
}

/// Poll `execution` until it reports a status other than `RUNNING`.
async fn settled(emulator: &Emulator, case: &str, execution: &str) -> Value {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let described = describe_execution(emulator, execution).await;
        if string(&described, "status") != "RUNNING" {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to reach a terminal status, got {described:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The Map Run ARNs `ListMapRuns` reports for `execution`, in the order it reports them.
async fn map_runs_of(emulator: &Emulator, case: &str, execution: &str) -> Vec<String> {
    let listed = emulator
        .ok("ListMapRuns", &json!({ "executionArn": execution }))
        .await;
    listed
        .get("mapRuns")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a mapRuns list in {listed:?}"))
        .iter()
        .map(|run| string(run, "mapRunArn"))
        .collect()
}

/// A state's attempts are each a Map Run of their own, so `ListMapRuns` reports one per
/// attempt the state made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_attempt_at_a_distributed_map_is_a_map_run_of_its_own() {
    // (case, the retrier's MaxAttempts, the items, how many runs the state makes, status)
    let rows: [(&str, Option<i64>, Value, usize, &str); 4] = [
        (
            "no retrier at all, so the one attempt is the one run",
            None,
            json!([{ "ok": false }, { "ok": true }]),
            1,
            "FAILED",
        ),
        (
            "a retrier of one attempt, which also fails",
            Some(1),
            json!([{ "ok": false }, { "ok": true }]),
            2,
            "FAILED",
        ),
        (
            "a retrier of two attempts, both of which fail",
            Some(2),
            json!([{ "ok": false }, { "ok": true }]),
            3,
            "FAILED",
        ),
        (
            "a retrier nothing fails, so no attempt follows the first",
            Some(2),
            json!([{ "ok": true }, { "ok": true }]),
            1,
            "SUCCEEDED",
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, attempts, items, runs, status)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("map-attempts-{index}"),
            &definition(*attempts, items.clone()),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        let described = settled(&emulator, case, &execution).await;
        assert_eq!(
            string(&described, "status"),
            *status,
            "case {case:?}: expected the state to end {status}, got {described:?}"
        );

        let listed = map_runs_of(&emulator, case, &execution).await;
        assert_eq!(
            listed.len(),
            *runs,
            "case {case:?}: expected one Map Run per attempt, got {listed:?}"
        );
        let mut distinct = listed.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            listed.len(),
            "case {case:?}: expected each attempt's Map Run to be a resource of its own, got \
             {listed:?}"
        );
        // Each of them is describable in its own right, and reports the items that
        // attempt ran.
        for arn in &listed {
            let run = emulator
                .ok("DescribeMapRun", &json!({ "mapRunArn": arn }))
                .await;
            assert_eq!(
                run.get("executionArn").and_then(Value::as_str),
                Some(execution.as_str()),
                "case {case:?}: expected the run to name its execution, got {run:?}"
            );
            let total = run
                .pointer("/itemCounts/total")
                .and_then(Value::as_i64)
                .unwrap_or_default();
            assert_eq!(
                total,
                i64::try_from(items.as_array().map(Vec::len).unwrap_or_default())
                    .expect("a small count"),
                "case {case:?}: expected the attempt's run to count the state's items, got {run:?}"
            );
        }
    }
}
