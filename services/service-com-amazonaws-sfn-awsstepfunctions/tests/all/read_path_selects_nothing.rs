// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a reference path a state READS that selects no value, driven over
//! this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **reading a reference path applies nothing to the
//! document, so a path that selects no value is the executing state's own `States.Runtime`
//! failure — whatever the document along the path looks like** (a member of a value that
//! carries no members, an index of a value that is no array, a place the document simply does
//! not carry). The cause is the diagnosis the READING words — a `*Path` member naming that
//! member, a `Choice` rule's condition naming the path it was written with — inside the
//! sentence the executing state names itself and its entry event in. The step-conflict failure
//! `States.ReferencePathConflict` belongs to a result being PLACED through a reference path,
//! which `reference_path_conflict_is_terminal` spans.
//!
//! The rows differ along what the rule generalises over: WHICH reading evaluates the path (a
//! `Wait` state's `SecondsPath` and `TimestampPath`, a `Choice` rule's `Variable`), the value
//! the path's last step was read at (`null`, a string, a number, an object carrying no such
//! member, an array read past its end), which segment it was (a member, an index), and how
//! deep in the path it sits.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// The error name every reading of a path that selected nothing fails under.
const RUNTIME: &str = "States.Runtime";

/// One row: the state to run, the input to run it on, and the diagnosis the state names
/// itself around.
struct Row {
    case: &'static str,
    /// The state the definition declares under the name [`STATE`].
    state: Value,
    input: &'static str,
    /// The event the state records when it is ENTERED, which the sentence names the id of.
    entered: &'static str,
    /// What the reading says, with no state named in it.
    diagnosis: String,
}

/// The one state every row declares, so the sentence names the same state in each.
const STATE: &str = "Readers";

/// The diagnosis a `*Path` member whose path selected nothing states.
fn parameter_without_input_value(member: &str, path: &str) -> String {
    format!("The {member} parameter does not reference an input value: {path}")
}

/// The diagnosis a `Choice` rule's condition path that selected nothing states.
fn invalid_choice_condition_path(path: &str) -> String {
    format!("Invalid path '{path}': The choice state's condition path references an invalid value.")
}

/// A `Choice` state whose single rule reads `variable`, with a `Default` so a rule that
/// merely did not match would transition rather than fail.
fn choice(variable: &str) -> Value {
    json!({
        "Type": "Choice",
        "Choices": [{ "Variable": variable, "StringEquals": "never", "Next": "Done" }],
        "Default": "Done",
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Wait state's SecondsPath whose last step reads a null member",
            state: json!({ "Type": "Wait", "SecondsPath": "$.val.seconds", "Next": "Done" }),
            input: r#"{"val":null}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("SecondsPath", "$.val.seconds"),
        },
        Row {
            case: "a Wait state's SecondsPath whose last step reads a member of a string",
            state: json!({ "Type": "Wait", "SecondsPath": "$.val.seconds", "Next": "Done" }),
            input: r#"{"val":"ten"}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("SecondsPath", "$.val.seconds"),
        },
        Row {
            case: "a Wait state's SecondsPath naming a member the input does not carry",
            state: json!({ "Type": "Wait", "SecondsPath": "$.seconds", "Next": "Done" }),
            input: r#"{"other":5}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("SecondsPath", "$.seconds"),
        },
        Row {
            case: "a Wait state's SecondsPath reading past the end of an array",
            state: json!({ "Type": "Wait", "SecondsPath": "$.vals[3]", "Next": "Done" }),
            input: r#"{"vals":[1,2]}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("SecondsPath", "$.vals[3]"),
        },
        Row {
            case: "a Wait state's TimestampPath whose last step reads a member of a number",
            state: json!({ "Type": "Wait", "TimestampPath": "$.when.at", "Next": "Done" }),
            input: r#"{"when":7}"#,
            entered: "WaitStateEntered",
            diagnosis: parameter_without_input_value("TimestampPath", "$.when.at"),
        },
        Row {
            case: "a Choice rule indexing a scalar string",
            state: choice("$.a[0]"),
            input: r#"{"a":"a-scalar-string"}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.a[0]"),
        },
        Row {
            case: "a Choice rule reading a member of a null value",
            state: choice("$.a.b"),
            input: r#"{"a":null}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.a.b"),
        },
        Row {
            case: "a Choice rule naming a member the input does not carry",
            state: choice("$.missing"),
            input: r#"{"a":1}"#,
            entered: "ChoiceStateEntered",
            diagnosis: invalid_choice_condition_path("$.missing"),
        },
    ]
}

/// The id of the event `kind` that entered the state [`STATE`].
fn entered_event_id(case: &str, events: &[Value], kind: &str) -> i64 {
    events
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some(kind))
        .and_then(|event| event.get("id").and_then(Value::as_i64))
        .unwrap_or_else(|| panic!("case {case:?}: expected a {kind} event, got {events:?}"))
}

/// RULE: a path a state READS that selected no value ends the execution under
/// `States.Runtime`, with the reading's own diagnosis inside the sentence the state names
/// itself and its entry event in — never the step-conflict failure of a result being placed.
#[tokio::test]
async fn a_path_that_selects_nothing_is_the_states_own_runtime_failure() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every row is started first and read afterwards, so what each wait is for is the
    // CONDITION — the execution leaving `RUNNING` — rather than a span.
    let mut started = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let definition = json!({
            "StartAt": STATE,
            "States": {
                STATE: row.state,
                "Done": { "Type": "Pass", "End": true },
            },
        });
        let machine = create_machine(
            &emulator,
            &format!("reads-nothing-{index}"),
            &definition.to_string(),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", row.input).await);
    }

    for (row, execution) in rows.iter().zip(started) {
        let case = row.case;
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(RUNTIME)),
            "case {case:?}: expected the execution to fail with {RUNTIME}, got {described:?}"
        );
        let events = history(&emulator, &execution, json!({})).await;
        let entered = entered_event_id(case, &events, row.entered);
        let expected = format!(
            "An error occurred while executing the state '{STATE}' (entered at the event id \
             #{entered}). {}",
            row.diagnosis
        );
        let cause = string(&described, "cause");
        assert_eq!(
            cause, expected,
            "case {case:?}: expected the cause {expected:?}, got {cause:?}"
        );
    }
}
