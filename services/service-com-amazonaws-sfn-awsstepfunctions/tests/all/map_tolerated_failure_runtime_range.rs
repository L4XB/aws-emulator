// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RUN-TIME reading of a `Map` state's TOLERATED-FAILURE
//! THRESHOLD, driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! RULE: as a `Map` state is entered each tolerated-failure threshold it declares is READ
//! and held to the range the member publishes — `ToleratedFailureCount` is a count, so it
//! admits none below zero and has no ceiling of its own, and `ToleratedFailurePercentage`
//! is a share of the state's items, so it admits only a figure between 0 and 100 — and an
//! execution whose threshold is outside that range ends `FAILED` with `States.Runtime`
//! instead of running the state under a threshold of the emulator's choosing. The cause
//! names the state, the id of the history event it was entered at and the THRESHOLD's own
//! member, whichever of the two forms (the member, its `*Path`) the definition wrote it in.
//!
//! The rows span what the rule generalises over: WHICH threshold is declared, the FORM it
//! is written in (a stated figure, a reference path), and where the figure sits relative to
//! the range — inside it, at each published bound, and one past each bound.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` declares every suite of this target, so both
//! are reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, start_execution, string, Emulator,
};

/// The error an execution that cannot be run under the threshold it read fails with.
const RUNTIME_ERROR: &str = "States.Runtime";

/// The name of the one `Map` state every row below runs, which its cause must name.
const MAP_STATE: &str = "M";

/// The event the `Map` state is entered at, whose id the cause names.
const MAP_ENTERED: &str = "MapStateEntered";

/// How long a row waits for an execution to reach a terminal status, and how often it
/// looks: generous, because what it waits for is the emulator's own settle delay and never
/// how fast the host runs.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(25);

/// What a row's execution must end as.
enum Outcome {
    /// The threshold is one the state can run under, so its items run.
    Runs,
    /// It fails at the state, with this diagnosis after the sentence naming the state.
    Fails(&'static str),
}

/// One row: the threshold members the state declares, the input that resolves them and
/// what the execution then ends as.
struct Row {
    case: &'static str,
    declared: Value,
    input: Value,
    outcome: Outcome,
}

/// A DISTRIBUTED `Map` over `$.items` carrying `declared`, whose processor is one `Pass`.
fn definition(declared: &Value) -> String {
    let mut state = json!({
        "Type": "Map",
        "ItemsPath": "$.items",
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
            "StartAt": "Keep",
            "States": { "Keep": { "Type": "Pass", "End": true } },
        },
        "End": true,
    });
    let members = state.as_object_mut().expect("the state is an object");
    for (member, value) in declared.as_object().expect("the declaration is an object") {
        members.insert(member.clone(), value.clone());
    }
    json!({ "StartAt": MAP_STATE, "States": { MAP_STATE: state } }).to_string()
}

/// Poll `execution` until it reports a status other than `RUNNING`, and answer that record.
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

/// The id of the event the `Map` state was ENTERED at, which the cause of a failure at that
/// state names.
async fn entered_at(emulator: &Emulator, case: &str, execution: &str) -> i64 {
    let events = history(emulator, execution, json!({})).await;
    events
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some(MAP_ENTERED))
        .and_then(|event| event.get("id").and_then(Value::as_i64))
        .unwrap_or_else(|| panic!("case {case:?}: expected a {MAP_ENTERED} in {events:?}"))
}

/// A `Map` state's tolerated-failure thresholds are read as the state is entered, and an
/// execution whose threshold is outside the range its member publishes fails with
/// `States.Runtime` naming the state, the entry event and the threshold's own member.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_map_states_tolerated_failure_thresholds_are_read_at_its_entry() {
    let rows = [
        Row {
            case: "a count resolved below none at all",
            declared: json!({ "ToleratedFailureCountPath": "$.allowed" }),
            input: json!({ "items": [1], "allowed": -1 }),
            outcome: Outcome::Fails("ToleratedFailureCount cannot be negative."),
        },
        Row {
            case: "a count resolved far below none at all",
            declared: json!({ "ToleratedFailureCountPath": "$.allowed" }),
            input: json!({ "items": [1, 2], "allowed": -2_147_483_648_i64 }),
            outcome: Outcome::Fails("ToleratedFailureCount cannot be negative."),
        },
        Row {
            case: "a count resolved at the floor the member admits",
            declared: json!({ "ToleratedFailureCountPath": "$.allowed" }),
            input: json!({ "items": [1, 2], "allowed": 0 }),
            outcome: Outcome::Runs,
        },
        Row {
            case: "a count resolved far above the state's own item total, which has no ceiling",
            declared: json!({ "ToleratedFailureCountPath": "$.allowed" }),
            input: json!({ "items": [1], "allowed": 1_000_000 }),
            outcome: Outcome::Runs,
        },
        Row {
            case: "a share resolved one past the ceiling the member admits",
            declared: json!({ "ToleratedFailurePercentagePath": "$.share" }),
            input: json!({ "items": [1], "share": 101 }),
            outcome: Outcome::Fails("ToleratedFailurePercentage must be between 0 and 100."),
        },
        Row {
            case: "a share resolved far past that ceiling",
            declared: json!({ "ToleratedFailurePercentagePath": "$.share" }),
            input: json!({ "items": [1, 2], "share": 1_000 }),
            outcome: Outcome::Fails("ToleratedFailurePercentage must be between 0 and 100."),
        },
        Row {
            case: "a share resolved at that ceiling, which every item failing is inside",
            declared: json!({ "ToleratedFailurePercentagePath": "$.share" }),
            input: json!({ "items": [1, 2], "share": 100 }),
            outcome: Outcome::Runs,
        },
        Row {
            case: "a share resolved below none at all",
            declared: json!({ "ToleratedFailurePercentagePath": "$.share" }),
            input: json!({ "items": [1], "share": -1 }),
            outcome: Outcome::Fails("ToleratedFailurePercentage cannot be negative."),
        },
        Row {
            case: "a share STATED past that ceiling, reported under the same member",
            // The definition states the figure itself rather than naming a path to it:
            // what is wrong with the figure is wrong with it however it was named. (A
            // definition stating one is refused at create time, so this row states it
            // through the path form of the OTHER member to reach the run-time read.)
            declared: json!({
                "ToleratedFailurePercentagePath": "$.share",
                "ToleratedFailureCount": 1,
            }),
            input: json!({ "items": [1], "share": 100.5 }),
            outcome: Outcome::Fails("ToleratedFailurePercentage must be between 0 and 100."),
        },
        Row {
            case: "both thresholds resolved inside their own ranges",
            declared: json!({
                "ToleratedFailureCountPath": "$.allowed",
                "ToleratedFailurePercentagePath": "$.share",
            }),
            input: json!({ "items": [1, 2, 3], "allowed": 1, "share": 50 }),
            outcome: Outcome::Runs,
        },
        Row {
            case: "a count inside its range beside a share past the ceiling",
            declared: json!({
                "ToleratedFailureCountPath": "$.allowed",
                "ToleratedFailurePercentagePath": "$.share",
            }),
            input: json!({ "items": [1], "allowed": 0, "share": 200 }),
            outcome: Outcome::Fails("ToleratedFailurePercentage must be between 0 and 100."),
        },
    ];

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("map-threshold-{index}"),
            &definition(&row.declared),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &row.input.to_string()).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let case = row.case;
        let described = settled(&emulator, case, &execution).await;
        match &row.outcome {
            Outcome::Runs => {
                assert_eq!(
                    (
                        described.get("status").and_then(Value::as_str),
                        described.get("error").and_then(Value::as_str),
                    ),
                    (Some("SUCCEEDED"), None),
                    "case {case:?}: expected the state to run, got {described:?}"
                );
            }
            Outcome::Fails(diagnosis) => {
                assert_eq!(
                    (
                        described.get("status").and_then(Value::as_str),
                        described.get("error").and_then(Value::as_str),
                    ),
                    (Some("FAILED"), Some(RUNTIME_ERROR)),
                    "case {case:?}: expected FAILED with {RUNTIME_ERROR}, got {described:?}"
                );
                let entered = entered_at(&emulator, case, &execution).await;
                let expected = format!(
                    "An error occurred while executing the state '{MAP_STATE}' (entered at the \
                     event id #{entered}). {diagnosis}"
                );
                assert_eq!(
                    string(&described, "cause"),
                    expected,
                    "case {case:?}: expected the cause {expected:?}, got {described:?}"
                );
            }
        }
    }
}
