// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a `Map` state that fails BEFORE any iteration of it runs, driven
//! over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! TWO rules, asserted over one table:
//!
//! 1. **`MapStateFailed` reports the failure of the state's ITERATIONS**, so a state that
//!    could not read its items, or could not build the document an iteration is handed,
//!    records none: nothing was iterated for it, and the execution's own failure is what
//!    reports it. A state whose ITERATION failed records the event as ever.
//! 2. **a reference path applied STEP BY STEP to the document it names a place in fails
//!    with `States.ReferencePathConflict` where one of its steps could not be applied at
//!    all** — a member of a value that is not an object, an index of a value that is not an
//!    array — carrying `Unable to apply step "<step>" to input <document>`, while a step
//!    that names a place the document simply does not carry selects nothing and is the
//!    service's own `States.Runtime` no-results failure.
//!
//! The rows span what the rules generalise over: WHERE the failure was raised (the items
//! source, an iteration's own input template, the iteration itself), the TYPE the
//! conflicting step was applied to (an array, a string, a number), and how deep in the path
//! that step sits.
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

/// How long a row waits for an execution to reach a terminal status, and how often it
/// looks: generous, because what it waits for is the emulator's own settle delay.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(25);

/// The event a `Map` state records for the failure of its ITERATIONS.
const MAP_STATE_FAILED: &str = "MapStateFailed";

/// One row: the `Map` state's own members, the input it is started with, the failure it
/// ends with and whether the history holds the event above.
struct Row {
    case: &'static str,
    /// The members the `Map` state carries beside its processor.
    declared: Value,
    input: Value,
    error: &'static str,
    cause: &'static str,
    /// Whether the cause is the state's own diagnosis, which it names itself around.
    names_its_state: bool,
    /// Whether an ITERATION of the state failed, which is what the event reports.
    iteration_failed: bool,
}

/// A `Map` state carrying `declared`, whose processor either passes or fails each item.
fn definition(declared: &Value, fails: bool) -> String {
    let item = match fails {
        true => json!({ "Type": "Fail", "Error": "ItemBroke", "Cause": "this item failed" }),
        false => json!({ "Type": "Pass", "End": true }),
    };
    let mut state = json!({
        "Type": "Map",
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "INLINE" },
            "StartAt": "Item",
            "States": { "Item": item },
        },
        "End": true,
    });
    let members = state.as_object_mut().expect("the state is an object");
    for (member, value) in declared.as_object().expect("the declaration is an object") {
        members.insert(member.clone(), value.clone());
    }
    json!({ "StartAt": "M", "States": { "M": state } }).to_string()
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

/// A `Map` state records `MapStateFailed` for the failure of its iterations alone, and a
/// reference-path step that cannot be applied to the document it names a place in is the
/// language's own reference-path conflict.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_map_state_that_iterated_nothing_records_no_failure_of_its_iterations() {
    let rows = [
        Row {
            case: "an items path stepping into the array the input itself is",
            declared: json!({ "ItemsPath": "$.items" }),
            input: json!(["A", "A"]),
            error: "States.ReferencePathConflict",
            cause: r#"Unable to apply step "items" to input ["A","A"]"#,
            names_its_state: false,
            iteration_failed: false,
        },
        Row {
            case: "an items path stepping into a string",
            declared: json!({ "ItemsPath": "$.items" }),
            input: json!("just text"),
            error: "States.ReferencePathConflict",
            cause: r#"Unable to apply step "items" to input "just text""#,
            names_its_state: false,
            iteration_failed: false,
        },
        Row {
            case: "an items path whose SECOND step enters a number",
            declared: json!({ "ItemsPath": "$.batch.items" }),
            input: json!({ "batch": 7 }),
            error: "States.ReferencePathConflict",
            cause: r#"Unable to apply step "items" to input 7"#,
            names_its_state: false,
            iteration_failed: false,
        },
        Row {
            case: "an items path the object input does not carry, which selects nothing",
            declared: json!({ "ItemsPath": "$.items" }),
            input: json!({ "other": [1] }),
            error: "States.Runtime",
            cause: "Invalid path '$.items' : No results for path: $['items']",
            names_its_state: true,
            iteration_failed: false,
        },
        Row {
            case: "an item selector naming a path the state's input does not carry",
            declared: json!({
                "ItemsPath": "$.items",
                "ItemSelector": { "ref.$": "$.nope" },
            }),
            input: json!({ "items": [{ "id": 1 }] }),
            error: "States.Runtime",
            cause: "The JSONPath '$.nope' specified for the field 'ref.$' could not be found in \
                    the input '{\"items\":[{\"id\":1}]}'",
            names_its_state: true,
            iteration_failed: false,
        },
    ];

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len() + 1);
    for (index, row) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("map-before-{index}"),
            &definition(&row.declared, false),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &row.input.to_string()).await);
    }
    // The control case: an ITERATION of the state fails, which is the failure the event
    // reports.
    let failing = Row {
        case: "an iteration that failed, which the state records",
        declared: json!({ "ItemsPath": "$.items" }),
        input: json!({ "items": [1] }),
        error: "ItemBroke",
        cause: "this item failed",
        names_its_state: false,
        iteration_failed: true,
    };
    let machine = create_machine(
        &emulator,
        "map-before-iteration",
        &definition(&failing.declared, true),
    )
    .await;
    started.push(start_execution(&emulator, &machine, "only", &failing.input.to_string()).await);

    for (row, execution) in rows.iter().chain(::std::iter::once(&failing)).zip(started) {
        let case = row.case;
        let described = settled(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(row.error)),
            "case {case:?}: expected FAILED with {}, got {described:?}",
            row.error
        );
        let events = history(&emulator, &execution, json!({})).await;
        let kinds: Vec<String> = events
            .iter()
            .map(|event| string(event, "type"))
            .collect();
        let cause = string(&described, "cause");
        match row.names_its_state {
            // A diagnosis the state worded about its own expression is reported under the
            // sentence naming that state and the event it was entered at.
            true => {
                let entered = events
                    .iter()
                    .find(|event| event.get("type").and_then(Value::as_str) == Some("MapStateEntered"))
                    .and_then(|event| event.get("id").and_then(Value::as_i64))
                    .unwrap_or_else(|| panic!("case {case:?}: expected a MapStateEntered in {kinds:?}"));
                let expected = format!(
                    "An error occurred while executing the state 'M' (entered at the event id \
                     #{entered}). {}",
                    row.cause
                );
                assert_eq!(
                    cause, expected,
                    "case {case:?}: expected the cause {expected:?}, got {described:?}"
                );
            }
            false => assert_eq!(
                cause, row.cause,
                "case {case:?}: expected the cause {:?}, got {described:?}",
                row.cause
            ),
        }
        let recorded = kinds.iter().filter(|kind| *kind == MAP_STATE_FAILED).count();
        assert_eq!(
            recorded,
            usize::from(row.iteration_failed),
            "case {case:?}: expected {MAP_STATE_FAILED} only for the failure of an iteration, \
             got {kinds:?}"
        );
    }
}
