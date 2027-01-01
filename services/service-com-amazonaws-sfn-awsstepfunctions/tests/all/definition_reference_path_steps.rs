// SPDX-License-Identifier: CC0-1.0

//! What the STEPS of a RAW REFERENCE PATH — the member a state, and each of its catchers,
//! PLACES its result through — may name, judged where the definition is submitted.
//!
//! RULE: a reference path "can identify only a single node in a JSON structure", so each
//! step it writes outside a subscript names ONE member: the deep scan (`..`), which applies
//! what follows it at every depth, and the wildcard (`*`), which names every member of the
//! value it is applied to, each name a LIST instead, so the placement the field declares is
//! one no execution could make. The definition is a defect of the language's schema,
//! reported `FAIL` by `ValidateStateMachineDefinition` with the schema code, the sentence
//! such a value is worded with — that the value is no reference path, then the step the
//! reading could not admit, quoted — and the JSON path of the field that carries it, and
//! refused `InvalidDefinition` (HTTP 400) by `CreateStateMachine` with that same subject.
//!
//! The rows span what the rule generalises over: WHICH step is illegal (the deep scan and
//! the wildcard), WHERE in the path it is written (at the root, after a member, before a
//! further step), and WHERE the member sits (a state's own, a `Catch` catcher's, a state of
//! a `Map`'s item processor). The controls are what such a path MAY carry: the root itself,
//! a member, an index, a bracketed member, and the two characters written INSIDE a quoted
//! member name, which are characters of that name rather than steps.
//!
//! Driven end to end over this service's own wire protocol through the production router.
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    NOT_A_REFERENCE_PATH_MESSAGE, SCHEMA_VALIDATION_FAILED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The whole sentence a path carrying the step `step` earns: that the value is no reference
/// path, and then the reading's own diagnosis of the step it could not admit.
///
/// RECORDED text, stated here as the service words it rather than read off the
/// implementation, which is what makes this an assertion about the wording.
fn sentence(step: &str) -> String {
    format!("{NOT_A_REFERENCE_PATH_MESSAGE}: Illegal '{step}'")
}

/// Every reported diagnostic as the quadruple this suite states: severity, code, location
/// and message.
fn reported(body: &Value) -> Vec<(String, String, String, String)> {
    diagnostics(body)
        .iter()
        .map(|found| {
            (
                string(found, "severity"),
                string(found, "code"),
                string(found, "location"),
                string(found, "message"),
            )
        })
        .collect()
}

/// A definition whose state `Place` places its result through `written`.
fn placing(written: Value) -> Value {
    json!({
        "StartAt": "Place",
        "States": {
            "Place": {
                "Type": "Pass",
                "Result": 1,
                "ResultPath": written,
                "End": true,
            },
        },
    })
}

/// What `CreateStateMachine` answers for `definition`: the status, the error code and the
/// message.
async fn created(emulator: &Emulator, name: &str, definition: &Value) -> (u16, String, String) {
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
    let message = match status {
        200 => String::new(),
        _ => string(&answered, "message"),
    };
    (status, error_code(&answered), message)
}

/// Every place a step naming more than one node can be written at in a reference path,
/// paired with the step the diagnosis names.
///
/// Source: the Amazon States Language's own definition of a Reference Path ("a Path with
/// syntax limited in such a way that it can only identify a single node in a JSON
/// structure") and of the two selectors that name a list — the deep scan written `..` and
/// the wildcard written `*`.
fn steps_naming_more_than_one_node() -> Vec<(&'static str, Value, &'static str)> {
    vec![
        ("the deep scan at the root", json!("$..a"), ".."),
        ("the deep scan after a member", json!("$.a..b"), ".."),
        (
            "the deep scan before a subscript",
            json!("$.a..['b']"),
            "..",
        ),
        ("the wildcard at the root", json!("$.*"), "*"),
        ("the wildcard after a member", json!("$.items.*"), "*"),
        (
            "the wildcard with a member step after it",
            json!("$.items.*.id"),
            "*",
        ),
    ]
}

/// A `ResultPath` whose steps name more than one node breaks the schema, whichever step it
/// is and wherever in the path it was written: the validation fails with that one subject
/// at the field, and the create refuses the same definition with it.
#[tokio::test]
async fn a_result_path_step_naming_many_nodes_breaks_the_schema() {
    let emulator = Emulator::new();
    let location = "/States/Place/ResultPath";
    for (index, (case, written, step)) in steps_naming_more_than_one_node()
        .into_iter()
        .enumerate()
    {
        let definition = placing(written);
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {validated:?}"
        );
        let expected = vec![(
            "ERROR".to_string(),
            SCHEMA_VALIDATION_FAILED.to_string(),
            location.to_string(),
            sentence(step),
        )];
        assert_eq!(
            reported(&validated),
            expected,
            "case {case:?}: expected exactly {expected:?}, got {:?}",
            reported(&validated)
        );

        let (status, code, message) =
            created(&emulator, &format!("illegal-step-{index}"), &definition).await;
        let refused = format!(
            "{INVALID_STATE_MACHINE_DEFINITION}: '{SCHEMA_VALIDATION_FAILED}: {} at {location}'",
            sentence(step)
        );
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        assert_eq!(
            message, refused,
            "case {case:?}: expected the message {refused:?}, got {message:?}"
        );
    }
}

/// WHERE the member sits is the only part of the subject that varies: the same text is
/// reported at the place the field was written at, wherever in the document that is.
#[tokio::test]
async fn the_place_of_the_field_is_the_only_variable_part() {
    // (case, the definition, the place the subject must be placed at)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a state's own ResultPath",
            placing(json!("$..a")),
            "/States/Place/ResultPath",
        ),
        (
            "a Catch catcher's own ResultPath",
            json!({
                "StartAt": "Work",
                "States": {
                    "Work": {
                        "Type": "Task",
                        "Resource": "arn:aws:states:::aws-sdk:s3:listBuckets",
                        "Catch": [{
                            "ErrorEquals": ["States.ALL"],
                            "ResultPath": "$..caught",
                            "Next": "Done",
                        }],
                        "End": true,
                    },
                    "Done": { "Type": "Succeed" },
                },
            }),
            "/States/Work/Catch[0]/ResultPath",
        ),
        (
            "a state of a Map's item processor",
            json!({
                "StartAt": "Each",
                "States": {
                    "Each": {
                        "Type": "Map",
                        "ItemProcessor": {
                            "StartAt": "Item",
                            "States": {
                                "Item": {
                                    "Type": "Pass",
                                    "Result": 1,
                                    "ResultPath": "$.item.*",
                                    "End": true,
                                },
                            },
                        },
                        "End": true,
                    },
                },
            }),
            "/States/Each/ItemProcessor/States/Item/ResultPath",
        ),
    ];

    let emulator = Emulator::new();
    for (case, definition, location) in rows {
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {validated:?}"
        );
        let located: Vec<String> = diagnostics(&validated)
            .iter()
            .map(|found| string(found, "location"))
            .collect();
        assert!(
            located.iter().any(|at| at == location),
            "case {case:?}: expected a diagnostic at {location}, got {validated:?}"
        );
    }
}

/// The control: a path whose every step names ONE node is served, and so are the two
/// characters written INSIDE a quoted member name, which are characters of that name.
///
/// The rows differ along the form of the path (the root itself, a member, a deeper member,
/// an index, a bracketed member) and along where the two characters sit.
#[tokio::test]
async fn a_path_whose_steps_each_name_one_node_is_served() {
    // (case, the ResultPath)
    let rows: Vec<(&str, Value)> = vec![
        ("the root itself", json!("$")),
        ("a member of the state's data", json!("$.placed")),
        ("a member of a member", json!("$.placed.at")),
        ("an index of a list", json!("$.placed[0]")),
        ("a bracketed member", json!("$['placed']")),
        (
            "a dot inside a quoted member name",
            json!("$['placed.at']"),
        ),
        ("a wildcard inside a quoted member name", json!("$['*']")),
        (
            "a deep scan inside a quoted member name",
            json!("$['a..b'].at"),
        ),
        ("null, which discards the result", json!(null)),
    ];

    let emulator = Emulator::new();
    for (index, (case, written)) in rows.into_iter().enumerate() {
        let definition = placing(written);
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
        let (status, code, message) =
            created(&emulator, &format!("legal-step-{index}"), &definition).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the definition to be served, got {status} {code} with \
             {message:?}"
        );
    }
}
