// SPDX-License-Identifier: CC0-1.0

//! What the value of a FIGURE must be, what an object a state carries may not be written
//! WITHOUT, and which query language a data-flow field belongs to — the three value-and-
//! structure rules a definition is judged by where it is submitted.
//!
//! RULES:
//!
//! * a member the Amazon States Language declares as a NUMBER carries the number it is
//!   written as, so a value of another JSON type declares work the service cannot do and is
//!   reported with the type the schema expected;
//! * an object the language declares requires the member that names what the object is FOR
//!   — the role a task's call is made under, the workflow type a DISTRIBUTED processor runs
//!   its children as — so an object carrying neither that member nor the reference field
//!   that reads it is reported as owing it, at the object;
//! * a state is written in ONE query language, and a data-flow field of the OTHER one is a
//!   field the schema does not declare at that position, reported with the language in
//!   effect, the field, and the language that field belongs to.
//!
//! Each is reported `FAIL` by `ValidateStateMachineDefinition` with the schema code and the
//! JSON path of the object or field it is about, and refused `InvalidDefinition` (HTTP 400)
//! by `CreateStateMachine` with the same subject.
//!
//! The rows span what each rule generalises over: for the figures, the MEMBER the figure is
//! written at (a window, a count, a concurrency, a fraction) and the TYPE the definition
//! wrote instead (a string, a boolean, an object, an array, `null`); for the owed members,
//! the OBJECT that owes one and the FORM that satisfies it; for the query languages, the
//! direction the mismatch runs in.
//!
//! Driven end to end over this service's own wire protocol through the production router.
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::SCHEMA_VALIDATION_FAILED;
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The subjects a validation reported, as this suite states them: the location and the
/// message of each ERROR diagnostic.
fn subjects(body: &Value) -> Vec<(String, String)> {
    diagnostics(body)
        .iter()
        .map(|found| (string(found, "location"), string(found, "message")))
        .collect()
}

/// Validate `definition`, assert it FAILS, and answer the subjects it was reported with.
async fn failed(emulator: &Emulator, case: &str, definition: &Value) -> Vec<(String, String)> {
    let validated = validate(
        emulator,
        case,
        &json!({ "definition": definition.to_string() }),
    )
    .await;
    assert_eq!(
        result_of(&validated),
        VALIDATION_RESULT_FAIL,
        "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {validated:?}"
    );
    let codes: Vec<String> = diagnostics(&validated)
        .iter()
        .map(|found| string(found, "code"))
        .collect();
    assert!(
        codes.iter().any(|code| code == SCHEMA_VALIDATION_FAILED),
        "case {case:?}: expected a {SCHEMA_VALIDATION_FAILED} diagnostic, got {codes:?}"
    );
    subjects(&validated)
}

/// Assert that `CreateStateMachine` refuses `definition` with the one subject `subject`,
/// which is the same subject the validation reports.
async fn refused(emulator: &Emulator, case: &str, name: &str, definition: &Value) {
    let (status, answered) = emulator
        .call(
            "CreateStateMachine",
            &json!({
                "name": name,
                "definition": definition.to_string(),
                "roleArn": ROLE_ARN,
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "InvalidDefinition"),
        "case {case:?}: expected 400 InvalidDefinition, got {status} with {answered:?}"
    );
}

/// The JSON types a figure may be written at that carry no number.
///
/// Source: the JSON types the language's schema admits nowhere a number is declared — a
/// string (the text a figure reads as), a boolean, an object, an array and `null`.
fn values_that_are_no_number() -> Vec<(&'static str, Value)> {
    vec![
        ("a string", json!("1")),
        ("a boolean", json!(true)),
        ("a JSON object", json!({ "seconds": 1 })),
        ("a JSON array", json!([1])),
        ("null", json!(null)),
    ]
}

/// A figure written at another type breaks the schema, whichever member carries it and
/// whatever type was written: the diagnostic names the type the schema expected and is
/// located at the figure itself.
///
/// The members are the four the language bounds on a state — a `Task`'s two windows, a
/// `Wait`'s seconds and a `Map`'s concurrency — crossed with every type that is no number.
#[tokio::test]
async fn a_figure_written_at_another_type_names_the_type_the_schema_expected() {
    let emulator = Emulator::new();

    // (the state the figure is written on, the member, the state's name)
    let members: Vec<(&str, &str, Value)> = vec![
        (
            "a Task's own timeout",
            "TimeoutSeconds",
            json!({
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                "End": true,
            }),
        ),
        (
            "a Task's heartbeat window",
            "HeartbeatSeconds",
            json!({
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                "End": true,
            }),
        ),
        (
            "a Wait's seconds",
            "Seconds",
            json!({ "Type": "Wait", "End": true }),
        ),
        (
            "a Map's concurrency",
            "MaxConcurrency",
            json!({
                "Type": "Map",
                "Items": [1],
                "ItemProcessor": {
                    "StartAt": "I",
                    "States": { "I": { "Type": "Pass", "End": true } },
                },
                "End": true,
            }),
        ),
    ];

    for (member_case, member, state) in members {
        for (type_case, written) in values_that_are_no_number() {
            let case = format!("{member_case} written as {type_case}");
            let mut state = state.clone();
            state[member] = written;
            let definition = json!({ "StartAt": "S", "States": { "S": state } });
            let expected = (
                format!("/States/S/{member}"),
                "Expected value of type Integer".to_string(),
            );
            let found = failed(&emulator, &case, &definition).await;
            assert!(
                found.contains(&expected),
                "case {case:?}: expected the subject {expected:?}, got {found:?}"
            );
        }
    }
}

/// The FRACTIONAL figure the language declares — the percentage of its items a `Map`
/// tolerates failing — earns the sentence the service states for a figure it documents as a
/// number rather than as a whole one.
#[tokio::test]
async fn a_fractional_figure_earns_the_numeric_value_sentence() {
    let emulator = Emulator::new();
    let case = "a tolerated-failure percentage written as a string";
    let definition = json!({
        "StartAt": "S",
        "States": {
            "S": {
                "Type": "Map",
                "Items": [1],
                "ToleratedFailurePercentage": "50.0",
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
                    "StartAt": "I",
                    "States": { "I": { "Type": "Pass", "End": true } },
                },
                "End": true,
            },
        },
    });
    let expected = (
        "/States/S/ToleratedFailurePercentage".to_string(),
        "Expected numeric value".to_string(),
    );
    let found = failed(&emulator, case, &definition).await;
    assert!(
        found.contains(&expected),
        "case {case:?}: expected the subject {expected:?}, got {found:?}"
    );
    refused(&emulator, case, "fractional-figure", &definition).await;
}

/// A JSONata state writes an embedded EXPRESSION wherever the language admits one, and what
/// it evaluates to is known when the state runs: the type rule above is the JSONPath half's,
/// so the same member carrying an expression is served.
#[tokio::test]
async fn a_jsonata_state_may_write_an_expression_where_a_figure_belongs() {
    let emulator = Emulator::new();
    let case = "a JSONata Task whose timeout is an expression";
    let definition = json!({
        "QueryLanguage": "JSONata",
        "StartAt": "S",
        "States": {
            "S": {
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                "TimeoutSeconds": "{% $states.input.seconds %}",
                "End": true,
            },
        },
    });
    let validated = validate(
        &emulator,
        case,
        &json!({ "definition": definition.to_string() }),
    )
    .await;
    assert_eq!(
        (result_of(&validated), diagnostics(&validated).len()),
        (VALIDATION_RESULT_OK, 0),
        "case {case:?}: expected a clean verification, got {validated:?}"
    );
}

/// An object the language declares requires the member that names what it is for, and an
/// object carrying neither that member nor the reference field that reads it is reported as
/// owing it — at the object, in the sentence the service words that field's absence with.
///
/// The rows differ along the OBJECT that owes one: the `Credentials` a task's call is made
/// under, which owes the role, and the `ProcessorConfig` of a DISTRIBUTED processor, which
/// owes the workflow type its children run as.
#[tokio::test]
async fn an_object_owing_a_member_is_reported_at_the_object() {
    let emulator = Emulator::new();

    // (case, the definition, the object that owes it, the sentence it is stated with)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a Credentials naming no role",
            json!({
                "StartAt": "A",
                "States": {
                    "A": {
                        "Type": "Task",
                        "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                        "Credentials": {},
                        "End": true,
                    },
                },
            }),
            "/States/A/Credentials",
            "The field 'RoleArn' is required but was missing",
        ),
        (
            "a DISTRIBUTED processor naming no ExecutionType",
            json!({
                "StartAt": "M",
                "States": {
                    "M": {
                        "Type": "Map",
                        "Items": [1],
                        "ItemProcessor": {
                            "ProcessorConfig": { "Mode": "DISTRIBUTED" },
                            "StartAt": "I",
                            "States": { "I": { "Type": "Pass", "End": true } },
                        },
                        "End": true,
                    },
                },
            }),
            "/States/M/ItemProcessor/ProcessorConfig",
            "These fields are required: [ExecutionType]",
        ),
    ];

    for (index, (case, definition, location, stated)) in rows.into_iter().enumerate() {
        let expected = (location.to_string(), stated.to_string());
        let found = failed(&emulator, case, &definition).await;
        assert!(
            found.contains(&expected),
            "case {case:?}: expected the subject {expected:?}, got {found:?}"
        );
        refused(&emulator, case, &format!("owed-{index}"), &definition).await;
    }
}

/// The control: an object that NAMES what it is for is served, in either of the two forms
/// the language writes the member in, and an INLINE processor owes no workflow type at all.
#[tokio::test]
async fn an_object_that_names_what_it_is_for_is_served() {
    let emulator = Emulator::new();

    // (case, the definition)
    let rows: Vec<(&str, Value)> = vec![
        (
            "a Credentials naming the role itself",
            json!({
                "StartAt": "A",
                "States": {
                    "A": {
                        "Type": "Task",
                        "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                        "Credentials": { "RoleArn": "arn:aws:iam::111122223333:role/target" },
                        "End": true,
                    },
                },
            }),
        ),
        (
            "a Credentials reading the role from the state's data",
            json!({
                "StartAt": "A",
                "States": {
                    "A": {
                        "Type": "Task",
                        "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                        "Credentials": { "RoleArn.$": "$.role" },
                        "End": true,
                    },
                },
            }),
        ),
        (
            "an INLINE processor, which starts no execution of its own",
            json!({
                "StartAt": "M",
                "States": {
                    "M": {
                        "Type": "Map",
                        "Items": [1],
                        "ItemProcessor": {
                            "ProcessorConfig": { "Mode": "INLINE" },
                            "StartAt": "I",
                            "States": { "I": { "Type": "Pass", "End": true } },
                        },
                        "End": true,
                    },
                },
            }),
        ),
        (
            "a DISTRIBUTED processor naming the type its children run as",
            json!({
                "StartAt": "M",
                "States": {
                    "M": {
                        "Type": "Map",
                        "Items": [1],
                        "ItemProcessor": {
                            "ProcessorConfig": {
                                "Mode": "DISTRIBUTED",
                                "ExecutionType": "STANDARD",
                            },
                            "StartAt": "I",
                            "States": { "I": { "Type": "Pass", "End": true } },
                        },
                        "End": true,
                    },
                },
            }),
        ),
    ];

    for (case, definition) in rows {
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            (result_of(&validated), diagnostics(&validated).len()),
            (VALIDATION_RESULT_OK, 0),
            "case {case:?}: expected a clean verification, got {validated:?}"
        );
    }
}

/// A data-flow field of one query language written on a state the OTHER is in effect for is
/// reported with BOTH languages and the field: the field is one the language knows, so what
/// makes it a defect is the language in effect for that state.
///
/// The rows differ along the direction the mismatch runs in and along the member, and the
/// language is declared at the DEFINITION for one half of them and at the STATE for the
/// other, because either is what decides the language a state is written in.
#[tokio::test]
async fn a_field_of_the_other_query_language_names_both_languages() {
    let emulator = Emulator::new();

    // (case, where the language is declared, the language, the member, its value, the
    //  language the member belongs to)
    let rows: Vec<(&str, bool, &str, &str, Value, &str)> = vec![
        (
            "what JSONata puts out, on a JSONPath state",
            false,
            "JSONPath",
            "Output",
            json!({ "keep": 1 }),
            "JSONata",
        ),
        (
            "the payload JSONata hands its work, declared at the state",
            true,
            "JSONPath",
            "Arguments",
            json!({ "keep": 1 }),
            "JSONata",
        ),
        (
            "the payload JSONPath renders, on a JSONata state",
            false,
            "JSONata",
            "Parameters",
            json!({ "keep": 1 }),
            "JSONPath",
        ),
        (
            "the path JSONPath places its result through, declared at the state",
            true,
            "JSONata",
            "ResultPath",
            json!("$.kept"),
            "JSONPath",
        ),
        (
            "the path JSONPath reads its input through, on a JSONata state",
            false,
            "JSONata",
            "InputPath",
            json!("$.in"),
            "JSONPath",
        ),
    ];

    for (index, (case, at_the_state, language, member, written, belongs_to)) in
        rows.into_iter().enumerate()
    {
        let mut state = json!({
            "Type": "Task",
            "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
            "End": true,
        });
        state[member] = written;
        let mut definition = json!({ "StartAt": "S", "States": { "S": state } });
        match at_the_state {
            true => definition["States"]["S"]["QueryLanguage"] = json!(language),
            false => definition["QueryLanguage"] = json!(language),
        }
        let expected = (
            "/States/S".to_string(),
            format!(
                "The QueryLanguage is set to '{language}', but field '{member}' is only \
                 supported for the '{belongs_to}' QueryLanguage"
            ),
        );
        let found = failed(&emulator, case, &definition).await;
        assert!(
            found.contains(&expected),
            "case {case:?}: expected the subject {expected:?}, got {found:?}"
        );
        refused(&emulator, case, &format!("languages-{index}"), &definition).await;
    }
}
