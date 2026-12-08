// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the payload-size quota sitting OUTSIDE a definition's error
//! handling, driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rule under test: a document past the bytes a state's input or output may carry
//! ends the execution with `States.DataLimitExceeded` and the quota sentence naming the
//! state that assembled it — no `Retry` re-runs that state and no `Catch` takes the
//! failure over, neither the breaching state's own nor one declared by the `Map` state,
//! the `Map` iteration or the `Parallel` state it travels out through, so no catch
//! handler and no `Next` of those states is entered and none of them records an outcome,
//! an abort or an exit of its own: the execution's own `ExecutionFailed` follows the last
//! event the breaching state wrote.
//!
//! The rows differ along what the rule generalises over — WHICH member assembled the
//! over-large document (a `ResultPath` placement, a `Parameters` template, a JSONata
//! `Output`), WHICH level breached the quota (a state of a `Map` iteration, a state of a
//! `Parallel` branch, a `Map` nested in a branch, the composite state's own output), how
//! the handler NAMES the error (`States.DataLimitExceeded`, `States.ALL`) and whether a
//! `Retry` is declared beside it — and the second test holds the same machine UNDER the
//! quota, where the iteration's document carries on through the `Map`'s `Next`. The byte
//! the bound itself sits on is pinned by `execution_failure_causes`.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`) is
//! the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` is this binary's crate root, so each is
//! reached through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{DATA_LIMIT_ERROR, MAX_PAYLOAD_BYTES};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{create_machine, settled_execution, start_execution, Emulator};

/// What the service states about a document larger than a state's output may carry, with
/// the state that produced it named in it (the sentence `execution_failure_causes` pins).
fn too_large(produced_by: &str) -> String {
    format!(
        "The state/task '{produced_by}' returned a result with a size exceeding the maximum \
         number of bytes service limit."
    )
}

/// A padding string two of which cannot both fit inside one state's document: a state
/// that carries its input twice — through a `ResultPath` placement or a two-member
/// `Parameters` template — breaches the quota on it, while ONE of them is well inside.
fn over_half_the_quota() -> String {
    "p".repeat(MAX_PAYLOAD_BYTES / 2 + 64)
}

/// A padding string two of which still fit inside one state's document, so the same
/// machine's iteration carries its result on.
fn under_half_the_quota() -> String {
    "p".repeat(MAX_PAYLOAD_BYTES / 2 - 2_048)
}

/// The states a handler a catcher would reach, and a `Next` a state would leave through,
/// are given: entering either of them would mean a catcher answered.
const HANDLED: &str = "Handled";
const AFTER: &str = "After";
/// The same two inside a `Parallel` branch, where the states of the nested list are
/// named apart from the ones around them.
const BRANCH_HANDLED: &str = "BranchHandled";
const BRANCH_AFTER: &str = "BranchAfter";

/// The event types a composite state records for having FAILED, for having been stopped
/// in flight, or for having been LEFT: the quota is breached by the state that assembled
/// the document, so none of them belongs to a run the quota ended.
const NEVER_RECORDED: &[&str] = &[
    "MapIterationFailed",
    "MapIterationAborted",
    "MapStateFailed",
    "MapStateExited",
    "ParallelStateFailed",
    "ParallelStateExited",
];

/// One row: a definition whose error handling must not answer for the quota.
struct Breach {
    case: &'static str,
    definition: Value,
    input: Value,
    /// The state that assembled the over-large document, which the cause names.
    produced_by: &'static str,
    /// The event types the history must END with, the last of them `ExecutionFailed`.
    tail: &'static [&'static str],
    /// The states a catcher or a `Next` would have reached.
    never_entered: &'static [&'static str],
}

/// The `type` of each event, in the order they were answered.
fn event_types(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .map(|event| {
            event
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("expected a type in {event:?}"))
                .to_string()
        })
        .collect()
}

/// The name of every state the execution ENTERED, in order.
fn entered(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event.pointer("/stateEnteredEventDetails/name"))
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// A `Map` state over `$.items` whose processor is `processor`, leaving through `next`
/// and carrying `handling`: its `Catch`, its `Retry` where the row declares one, and its
/// own result-side members.
fn map_over_items(processor: Value, next: &str, handling: Value) -> Value {
    let mut state = json!({
        "Type": "Map",
        "ItemsPath": "$.items",
        "ItemProcessor": processor,
        "Next": next,
    });
    let members = state.as_object_mut().expect("the state is an object");
    for (member, value) in handling.as_object().expect("the handling is an object") {
        members.insert(member.clone(), value.clone());
    }
    state
}

/// A `Catch` that names `error` and hands the execution to the state `handler`.
fn catching(error: &str, handler: &str) -> Value {
    json!({ "Catch": [{ "ErrorEquals": [error], "Next": handler }] })
}

/// A one-`Pass` processor: the state `name`, carrying `members`.
fn processor(name: &str, members: Value) -> Value {
    let mut state = json!({ "Type": "Pass", "End": true });
    let state_members = state.as_object_mut().expect("the state is an object");
    for (member, value) in members.as_object().expect("the members are an object") {
        state_members.insert(member.clone(), value.clone());
    }
    json!({ "StartAt": name, "States": { name: state } })
}

/// A whole definition: the state `name` of shape `state`, beside the handler a catcher
/// would reach and the `Next` the state would leave through.
fn definition(name: &str, state: Value) -> Value {
    json!({
        "StartAt": name,
        "States": {
            name: state,
            HANDLED: { "Type": "Pass", "ResultPath": "$.handled", "End": true },
            AFTER: { "Type": "Pass", "End": true },
        },
    })
}

/// A payload-quota breach is never retried and never caught: the execution ends with
/// `States.DataLimitExceeded`, whatever `Retry` or `Catch` the state that breached it or
/// the states around it declare.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_payload_quota_breach_is_neither_retried_nor_caught() {
    let pad = over_half_the_quota();
    let one_item = json!({ "items": [{ "s": pad }] });
    /// The members that place a `Pass` state's result beside the input it was entered
    /// with, so the state carries its own input twice.
    fn placed_beside_its_input() -> Value {
        json!({ "ResultPath": "$.copy" })
    }
    /// The members that build a `Pass` state's input out of its own input twice.
    fn its_input_twice() -> Value {
        json!({ "Parameters": { "a.$": "$.s", "b.$": "$.s" } })
    }

    let rows: Vec<Breach> = vec![
        Breach {
            case: "an iteration state that places its result beside its input, the Map \
                   catching the quota by name",
            definition: definition(
                "Expand",
                map_over_items(
                    processor("Fill", placed_beside_its_input()),
                    AFTER,
                    catching(DATA_LIMIT_ERROR, HANDLED),
                ),
            ),
            input: one_item.clone(),
            produced_by: "Fill",
            tail: &["PassStateEntered", "ExecutionFailed"],
            never_entered: &[HANDLED, AFTER],
        },
        Breach {
            case: "an iteration state whose Parameters carry its input twice, the Map \
                   catching every error",
            definition: definition(
                "Expand",
                map_over_items(
                    processor("Fill", its_input_twice()),
                    AFTER,
                    catching("States.ALL", HANDLED),
                ),
            ),
            input: one_item.clone(),
            produced_by: "Fill",
            tail: &["PassStateEntered", "ExecutionFailed"],
            never_entered: &[HANDLED, AFTER],
        },
        Breach {
            case: "an iteration state breaching the quota under a Map that retries and \
                   catches every error",
            definition: definition(
                "Expand",
                map_over_items(
                    processor("Fill", placed_beside_its_input()),
                    AFTER,
                    json!({
                        "Retry": [{
                            "ErrorEquals": ["States.ALL"],
                            "IntervalSeconds": 1,
                            "MaxAttempts": 3,
                        }],
                        "Catch": [{ "ErrorEquals": ["States.ALL"], "Next": HANDLED }],
                    }),
                ),
            ),
            input: one_item.clone(),
            produced_by: "Fill",
            tail: &["PassStateEntered", "ExecutionFailed"],
            never_entered: &[HANDLED, AFTER],
        },
        Breach {
            case: "a Parallel branch's state whose Parameters carry its input twice, the \
                   Parallel catching the quota by name",
            definition: definition(
                "Fan",
                json!({
                    "Type": "Parallel",
                    "Branches": [processor("Fill", its_input_twice())],
                    "Catch": [{ "ErrorEquals": [DATA_LIMIT_ERROR], "Next": HANDLED }],
                    "Next": AFTER,
                }),
            ),
            input: json!({ "s": pad }),
            produced_by: "Fill",
            tail: &["PassStateEntered", "ExecutionFailed"],
            never_entered: &[HANDLED, AFTER],
        },
        Breach {
            case: "a Map nested in a Parallel branch, each catching the quota by name",
            definition: definition(
                "Fan",
                json!({
                    "Type": "Parallel",
                    "Branches": [{
                        "StartAt": "Expand",
                        "States": {
                            "Expand": map_over_items(
                                processor("Fill", placed_beside_its_input()),
                                BRANCH_AFTER,
                                catching(DATA_LIMIT_ERROR, BRANCH_HANDLED),
                            ),
                            BRANCH_AFTER: { "Type": "Pass", "End": true },
                            BRANCH_HANDLED: { "Type": "Pass", "End": true },
                        },
                    }],
                    "Catch": [{ "ErrorEquals": [DATA_LIMIT_ERROR], "Next": HANDLED }],
                    "Next": AFTER,
                }),
            ),
            input: one_item.clone(),
            produced_by: "Fill",
            tail: &["PassStateEntered", "ExecutionFailed"],
            never_entered: &[HANDLED, AFTER, BRANCH_HANDLED, BRANCH_AFTER],
        },
        Breach {
            case: "an iteration state written in the other query language, whose Output \
                   builds the over-large document",
            definition: definition(
                "Expand",
                map_over_items(
                    processor(
                        "Fill",
                        json!({
                            "QueryLanguage": "JSONata",
                            // 2049 copies of a 128-byte member, which is one document
                            // past the quota.
                            "Output": "{% $join([1..2049].($states.input.s), '') %}",
                        }),
                    ),
                    AFTER,
                    catching(DATA_LIMIT_ERROR, HANDLED),
                ),
            ),
            input: json!({ "items": [{ "s": "p".repeat(128) }] }),
            produced_by: "Fill",
            // A JSONata state's own expressions failing is recorded as the evaluation
            // failure it is, before the execution's own event.
            tail: &["PassStateEntered", "EvaluationFailed", "ExecutionFailed"],
            never_entered: &[HANDLED, AFTER],
        },
        Breach {
            case: "a Map state placing its own results beside its input, catching every \
                   error itself",
            definition: definition(
                "Expand",
                map_over_items(
                    processor("Keep", json!({})),
                    AFTER,
                    json!({
                        "ResultPath": "$.copy",
                        "Catch": [{ "ErrorEquals": ["States.ALL"], "Next": HANDLED }],
                    }),
                ),
            ),
            input: one_item.clone(),
            // The state that ASSEMBLED the over-large document is the `Map` state
            // itself: each of its items stayed well inside the quota.
            produced_by: "Expand",
            tail: &["MapStateSucceeded", "ExecutionFailed"],
            never_entered: &[HANDLED, AFTER],
        },
    ];

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("quota-{index}"),
            &row.definition.to_string(),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &row.input.to_string()).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let case = row.case;
        // The wait is for the OUTCOME and never for a span: the shared reader looks
        // again until the execution has left `RUNNING`.
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
                described.get("cause").and_then(Value::as_str),
            ),
            (
                Some("FAILED"),
                Some(DATA_LIMIT_ERROR),
                Some(too_large(row.produced_by).as_str()),
            ),
            "case {case:?}: expected the quota to end the execution naming {:?}, got \
             {described:?}",
            row.produced_by
        );
        assert!(
            described.get("output").is_none_or(Value::is_null),
            "case {case:?}: an execution the quota ended carries no output, got {described:?}"
        );

        let events = history(&emulator, &execution, json!({})).await;
        let types = event_types(&events);
        let names = entered(&events);
        for handler in row.never_entered {
            assert!(
                !names.iter().any(|name| name == handler),
                "case {case:?}: expected the state {handler:?} never to be entered, got the \
                 states {names:?}"
            );
        }
        for event_type in NEVER_RECORDED {
            assert!(
                !types.iter().any(|written| written == event_type),
                "case {case:?}: expected no {event_type} event, got {types:?}"
            );
        }
        let tail: Vec<String> = types
            .iter()
            .rev()
            .take(row.tail.len())
            .rev()
            .cloned()
            .collect();
        assert_eq!(
            tail, row.tail,
            "case {case:?}: expected the history to end {:?}, got {types:?}",
            row.tail
        );
        // A `Retry` the row declares beside the catcher makes no further attempt
        // either: the state that breached the quota was entered once.
        assert_eq!(
            names.iter().filter(|name| *name == row.produced_by).count(),
            1,
            "case {case:?}: expected the state {:?} to be entered exactly once, got the \
             states {names:?}",
            row.produced_by
        );
    }
}

/// UNDER the quota the same machine carries on: the iteration's document is its result,
/// the `Map` leaves through its `Next`, and the catcher that cannot answer for a quota
/// breach is never reached.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_document_inside_the_quota_carries_on_through_the_maps_next() {
    let emulator = Emulator::new();
    let case = "an iteration whose placed result stays inside the quota";
    let definition = definition(
        "Expand",
        map_over_items(
            processor("Fill", json!({ "ResultPath": "$.copy" })),
            AFTER,
            catching(DATA_LIMIT_ERROR, HANDLED),
        ),
    );
    let pad = under_half_the_quota();
    let machine = create_machine(&emulator, "quota-inside", &definition.to_string()).await;
    let execution = start_execution(
        &emulator,
        &machine,
        "only",
        &json!({ "items": [{ "s": pad }] }).to_string(),
    )
    .await;

    let described = settled_execution(&emulator, case, &execution).await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: a document inside the quota carries on, got {described:?}"
    );
    let events = history(&emulator, &execution, json!({})).await;
    let names = entered(&events);
    assert!(
        names.iter().any(|name| name == AFTER) && !names.iter().any(|name| name == HANDLED),
        "case {case:?}: the Map leaves through its Next and no catcher is reached, got the \
         states {names:?}"
    );
    let types = event_types(&events);
    assert!(
        types.iter().any(|written| written == "MapStateExited"),
        "case {case:?}: the Map state is left by its own exited event, got {types:?}"
    );
    // The iteration placed its result beside the input it was entered with, which is
    // what the state put out.
    let output: Value = serde_json::from_str(
        described
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected an output in {described:?}")),
    )
    .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON output in {described:?}"));
    assert_eq!(
        output,
        json!([{ "s": pad, "copy": { "s": pad } }]),
        "case {case:?}: expected the iteration's placed result as the Map's only item"
    );
}
