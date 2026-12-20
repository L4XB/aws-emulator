// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a RUN-A-JOB (`.sync`) integration inside a `Map` state's ITERATION,
//! driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule: **an iteration of an INLINE `Map` is a concurrent unit of the execution
//! around it, so a `Task` state of one whose `Resource` asks for the run-a-job pattern
//! starts its job and PARKS at it** — exactly as a `Parallel` branch does: the item has
//! neither produced a result nor failed until the job ends, the report the job's own
//! service answers with is what that item's result is, and a job that ended without doing
//! its work fails the iteration, which fails the `Map` state around it.
//!
//! The rows span what the rule generalises over: how many items the state fans out over,
//! how many of them it admits at once, and whether every child the items start does its
//! work.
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
/// looks: generous, because what it waits for is the child executions the items started
/// reaching their own outcomes and never how fast the host runs.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(50);

/// The `Resource` of the run-a-job revision of this service's own start, whose report
/// carries the child's output as the parsed document.
const NESTED_SYNC: &str = "arn:aws:states:::states:startExecution.sync:2";

/// The error a `Task` whose job ended without doing its work reports.
const TASK_FAILED: &str = "States.TaskFailed";

/// A child state machine that fails the items whose `ok` is `false` and echoes the others.
const CHILD: &str = r#"{
    "StartAt": "Which",
    "States": {
        "Which": {
            "Type": "Choice",
            "Choices": [{ "Variable": "$.ok", "BooleanEquals": false, "Next": "Break" }],
            "Default": "Keep"
        },
        "Keep": { "Type": "Pass", "Parameters": { "ran.$": "$.id" }, "End": true },
        "Break": { "Type": "Fail", "Error": "ChildBroke", "Cause": "this child failed" }
    }
}"#;

/// A parent whose one state is an INLINE `Map` over `$.items`, admitting `concurrency` of
/// them at a time, each iteration starting `child` through the run-a-job pattern and
/// parking until it ends.
fn parent(child: &str, concurrency: i64) -> String {
    json!({
        "StartAt": "Fan",
        "States": {
            "Fan": {
                "Type": "Map",
                "ItemsPath": "$.items",
                "MaxConcurrency": concurrency,
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "INLINE" },
                    "StartAt": "RunChild",
                    "States": {
                        "RunChild": {
                            "Type": "Task",
                            "Resource": NESTED_SYNC,
                            "Parameters": {
                                "StateMachineArn": child,
                                "Input": { "ok.$": "$.ok", "id.$": "$.id" },
                            },
                            "End": true,
                        },
                    },
                },
                "End": true,
            },
        },
    })
    .to_string()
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

/// A `Map` iteration parks at the job its `Task` state started, reports that job's own
/// report as the item's result, and fails the state around it when a job ends without
/// doing its work.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_map_iteration_parks_at_the_job_its_task_started() {
    // (case, items, MaxConcurrency, whether every child does its work)
    let rows: [(&str, Value, i64, bool); 3] = [
        (
            "two items, one at a time, both children doing their work",
            json!([{ "id": 0, "ok": true }, { "id": 1, "ok": true }]),
            1,
            true,
        ),
        (
            "three items, every one of them admitted at once",
            json!([{ "id": 0, "ok": true }, { "id": 1, "ok": true }, { "id": 2, "ok": true }]),
            3,
            true,
        ),
        (
            "two items whose second child ends without doing its work",
            json!([{ "id": 0, "ok": true }, { "id": 1, "ok": false }]),
            2,
            false,
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, items, concurrency, succeeds)) in rows.iter().enumerate() {
        let child = create_machine(&emulator, &format!("sync-child-{index}"), CHILD).await;
        let machine = create_machine(
            &emulator,
            &format!("sync-map-{index}"),
            &parent(&child, *concurrency),
        )
        .await;
        let input = json!({ "items": items }).to_string();
        let execution = start_execution(&emulator, &machine, "only", &input).await;
        let described = settled(&emulator, case, &execution).await;

        if !succeeds {
            // The job ended without doing its work, so the iteration failed and the `Map`
            // state around it failed with it.
            assert_eq!(
                (
                    string(&described, "status"),
                    described.get("error").and_then(Value::as_str),
                ),
                ("FAILED".to_string(), Some(TASK_FAILED)),
                "case {case:?}: expected the child's failure to fail the parent, got {described:?}"
            );
            continue;
        }

        assert_eq!(
            string(&described, "status"),
            "SUCCEEDED",
            "case {case:?}: expected the parked iterations to carry the state on, got \
             {described:?}"
        );
        // "The output is a JSON array, where each element is the result of an iteration":
        // one element per item, each the REPORT of the child workflow execution that item
        // started, carrying what that child produced.
        let output: Value = serde_json::from_str(&string(&described, "output"))
            .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON output in {described:?}"));
        let reports = output
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected one result per item, got {output}"));
        assert_eq!(
            reports.len(),
            items.as_array().map(Vec::len).unwrap_or_default(),
            "case {case:?}: expected one result per item, got {output}"
        );
        for (position, report) in reports.iter().enumerate() {
            assert_eq!(
                report.get("Status").and_then(Value::as_str),
                Some("SUCCEEDED"),
                "case {case:?}: expected item {position}'s child to have done its work, got \
                 {report}"
            );
            assert_eq!(
                report.get("Output"),
                Some(&json!({ "ran": position })),
                "case {case:?}: expected item {position}'s own output in its report, got {report}"
            );
            // The report is the child EXECUTION's own document, which names the state
            // machine it ran and the execution it ran as.
            assert_eq!(
                report.get("StateMachineArn").and_then(Value::as_str),
                Some(child.as_str()),
                "case {case:?}: expected the report to name the child state machine, got {report}"
            );
            assert!(
                report.get("ExecutionArn").and_then(Value::as_str).is_some(),
                "case {case:?}: expected the report to name the child execution, got {report}"
            );
        }
    }
}
