// SPDX-License-Identifier: CC0-1.0

//! What the service STATES about a field a state's type declares for the OTHER query
//! language, driven end to end over this service's own wire protocol (`awsJson1_0`,
//! `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! router.
//!
//! The rule under test: a field the state's type declares but that only the OTHER query
//! language gives it is refused with a diagnostic naming the query language in force, the
//! field, and the query language that field belongs to — `The QueryLanguage is set to
//! '<in force>', but field '<field>' is only supported for the '<other>' QueryLanguage` —
//! because such a field IS supported at that position, just not under the language the
//! state is written in, so what a caller has to change (the member, or the state's
//! language) follows from the sentence. A field the state's type declares under NEITHER
//! language is a different defect and keeps the sentence for it (`Field '<field>' is not
//! supported`), which the rows below carry as their control.
//!
//! The rows differ along what the rule generalises over: the direction (a JSONPath member
//! on a JSONata state and a JSONata member on a JSONPath one), the member, the state TYPE
//! that declares it, the OBJECT that carries it (a state, a `Choice` rule), and the level
//! that decides the language in force (the state's own `QueryLanguage`, the definition's,
//! and the one a definition naming none is written in).
//!
//! Each row is read through both of the operations that judge a definition's fields with
//! this sentence: `TestState`, which states it as the one `InvalidDefinition` message of
//! the state it was handed, and `ValidateStateMachineDefinition`, which reports it as one
//! diagnostic with its own location.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` is this binary's crate root, so each is
//! reached through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    JSONATA, JSONPATH, SCHEMA_VALIDATION_FAILED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{SEVERITY_ERROR, VALIDATION_RESULT_FAIL};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The name `TestState` declares the one state a request sends alone under, which every
/// diagnostic about that state is located inside.
const SINGLE_STATE: &str = "StateName";

/// The name the full definitions below declare the state under test as.
const DECLARED_STATE: &str = "Work";

/// The envelope every `InvalidDefinition` of this service states its subjects in.
fn refusal(subject: &str) -> String {
    format!("Invalid State Machine Definition: '{subject}'")
}

/// One diagnostic as a refusal states it: the code, the detail and the position.
fn subject(detail: &str, location: &str) -> String {
    format!("{SCHEMA_VALIDATION_FAILED}: {detail} at {location}")
}

/// RECORDED text: what the service says about a field the query language in force does
/// not give the state, while the other one does.
fn of_the_other_language(language: &str, field: &str, declared_by: &str) -> String {
    format!(
        "The QueryLanguage is set to '{language}', but field '{field}' is only supported for the \
         '{declared_by}' QueryLanguage"
    )
}

/// RECORDED text: what the service says about a field the language declares nowhere at
/// the position it was written at — the control the rows above are told from.
fn not_supported(field: &str) -> String {
    format!("Field '{field}' is not supported")
}

/// One row: the state under test, the language in force for it, and the sentence its
/// offending member earns.
struct Row {
    case: &'static str,
    /// The state object, carrying its own `QueryLanguage` where the row declares one
    /// there.
    state: Value,
    /// The `QueryLanguage` the DEFINITION declares, where the row declares one at all.
    definition_language: Option<&'static str>,
    /// The sentence the diagnostic must state.
    detail: String,
    /// What the diagnostic's location is, under the state's own position: the empty
    /// string for a diagnostic about the state itself, and the path to the object that
    /// carries the member otherwise.
    under: &'static str,
}

/// A `Task` state's work, which that type requires.
const RESOURCE: &str = "arn:aws:states:::aws-sdk:sts:getCallerIdentity";

/// The rows: both directions of the rule, over the members each query language gives a
/// state, the types that declare them, and every level that decides the language.
fn rows() -> Vec<Row> {
    let jsonpath_on_jsonata = |case, state_type: &str, member: &str, value: Value| {
        let mut state = match state_type {
            "Task" => json!({ "Type": "Task", "Resource": RESOURCE, "End": true }),
            "Wait" => json!({ "Type": "Wait", "End": true }),
            "Fail" => json!({ "Type": "Fail", "Error": "Boom" }),
            "Map" => json!({
                "Type": "Map",
                "ItemProcessor": {
                    "StartAt": "I",
                    "States": { "I": { "Type": "Pass", "End": true } },
                },
                "End": true,
            }),
            _ => json!({ "Type": "Pass", "End": true }),
        };
        state["QueryLanguage"] = json!(JSONATA);
        state[member] = value;
        Row {
            case,
            state,
            definition_language: None,
            detail: of_the_other_language(JSONATA, member, JSONPATH),
            under: "",
        }
    };

    let mut rows = vec![
        // ---- a member of JSONPath on a state written in JSONata ----
        // The recorded shape the issue was filed about: the payload template JSONPath
        // renders, on a state written in the other language.
        jsonpath_on_jsonata(
            "the payload template JSONPath renders, on a JSONata Pass",
            "Pass",
            "Parameters",
            json!({ "keep": 1 }),
        ),
        jsonpath_on_jsonata(
            "the static result JSONPath writes out, on a JSONata Pass",
            "Pass",
            "Result",
            json!({ "fixed": true }),
        ),
        jsonpath_on_jsonata(
            "the path JSONPath selects its input through, on a JSONata Pass",
            "Pass",
            "InputPath",
            json!("$.detail"),
        ),
        jsonpath_on_jsonata(
            "the path JSONPath selects its output through, on a JSONata Pass",
            "Pass",
            "OutputPath",
            json!("$.detail"),
        ),
        jsonpath_on_jsonata(
            "the path JSONPath places its result at, on a JSONata Pass",
            "Pass",
            "ResultPath",
            json!("$.placed"),
        ),
        jsonpath_on_jsonata(
            "the filter JSONPath builds its result with, on a JSONata Task",
            "Task",
            "ResultSelector",
            json!({ "kept": 1 }),
        ),
        jsonpath_on_jsonata(
            "the path JSONPath reads a Task's timeout from, on a JSONata Task",
            "Task",
            "TimeoutSecondsPath",
            json!("$.limit"),
        ),
        jsonpath_on_jsonata(
            "the path JSONPath reads a Wait's seconds from, on a JSONata Wait",
            "Wait",
            "SecondsPath",
            json!("$.seconds"),
        ),
        jsonpath_on_jsonata(
            "the path JSONPath reads a Fail's cause from, on a JSONata Fail",
            "Fail",
            "CausePath",
            json!("$.why"),
        ),
        jsonpath_on_jsonata(
            "the path JSONPath reads a Map's items from, on a JSONata Map",
            "Map",
            "ItemsPath",
            json!("$.items"),
        ),
        // ---- and a member of JSONata on a state written in JSONPath ----
        Row {
            case: "the payload JSONata hands its work, on a Task of a JSONPath definition",
            state: json!({
                "Type": "Task",
                "Resource": RESOURCE,
                "Arguments": { "keep": 1 },
                "End": true,
            }),
            definition_language: Some(JSONPATH),
            detail: of_the_other_language(JSONPATH, "Arguments", JSONATA),
            under: "",
        },
        Row {
            case: "what JSONata puts out, on a Pass that declares no language at all",
            state: json!({ "Type": "Pass", "Output": { "keep": 1 }, "End": true }),
            definition_language: None,
            detail: of_the_other_language(JSONPATH, "Output", JSONATA),
            under: "",
        },
        Row {
            case: "what JSONata puts out, on a state that declares JSONPath itself",
            state: json!({
                "Type": "Succeed",
                "QueryLanguage": JSONPATH,
                "Output": { "keep": 1 },
            }),
            definition_language: None,
            detail: of_the_other_language(JSONPATH, "Output", JSONATA),
            under: "",
        },
        // ---- the same rule over the object a `Choice` state decides with ----
        Row {
            case: "the value a JSONPath rule tests, on a rule of a JSONata Choice state",
            state: json!({
                "Type": "Choice",
                "QueryLanguage": JSONATA,
                "Choices": [{ "Variable": "$.x", "NumericEquals": 1, "Next": "Done" }],
                "Default": "Done",
            }),
            definition_language: None,
            detail: of_the_other_language(JSONATA, "Variable", JSONPATH),
            under: "/Choices[0]",
        },
        Row {
            case: "the same rule nested under a combinator of a JSONata Choice state",
            state: json!({
                "Type": "Choice",
                "QueryLanguage": JSONATA,
                "Choices": [{
                    "Or": [{ "Variable": "$.x", "NumericEquals": 1 }],
                    "Next": "Done",
                }],
                "Default": "Done",
            }),
            definition_language: None,
            detail: of_the_other_language(JSONATA, "Variable", JSONPATH),
            under: "/Choices[0]/Or[0]",
        },
        // ---- the CONTROL: a field the type declares under NEITHER language ----
        Row {
            case: "a Task's own work member, on a Pass state written in JSONata",
            state: json!({
                "Type": "Pass",
                "QueryLanguage": JSONATA,
                "Resource": RESOURCE,
                "End": true,
            }),
            definition_language: None,
            detail: not_supported("Resource"),
            under: "",
        },
        Row {
            case: "a member the language declares nowhere, on a JSONPath Pass state",
            state: json!({ "Type": "Pass", "Transform": { "keep": 1 }, "End": true }),
            definition_language: None,
            detail: not_supported("Transform"),
            under: "",
        },
    ];
    // The level that decides the language in force is the other dimension: the same
    // member, with the DEFINITION naming JSONata and the state naming nothing.
    let mut inherited = json!({ "Type": "Pass", "End": true });
    inherited["Parameters"] = json!({ "keep": 1 });
    rows.push(Row {
        case: "a JSONPath member on a state a JSONata DEFINITION decides the language of",
        state: inherited,
        definition_language: Some(JSONATA),
        detail: of_the_other_language(JSONATA, "Parameters", JSONPATH),
        under: "",
    });
    rows
}

/// `TestState` with the state under test sent alone, and what it answered.
async fn test_state(emulator: &Emulator, state: &Value) -> (u16, Value) {
    emulator
        .call(
            "TestState",
            &json!({ "definition": state.to_string(), "input": "{}", "roleArn": ROLE_ARN }),
        )
        .await
}

/// RULE: a field the state's type declares for the OTHER query language is refused in a
/// sentence naming both languages and the field — through `TestState`, which judges the
/// one state it is handed as the one state of a state machine.
///
/// A row whose language is the DEFINITION's is sent to `TestState` with that language
/// declared on the state itself, which is the same language in force for it: the operation
/// is handed one state and no definition around it.
#[tokio::test]
async fn test_state_states_both_languages_for_a_field_of_the_other_one() {
    let emulator = Emulator::new();

    for Row { case, state, definition_language, detail, under } in rows() {
        let mut state = state;
        if let Some(language) = definition_language {
            state["QueryLanguage"] = json!(language);
        }
        let (status, body) = test_state(&emulator, &state).await;
        let code = error_code(&body);
        let expected = refusal(&subject(&detail, &format!("/States/{SINGLE_STATE}{under}")));
        let answered = body.get("message").and_then(Value::as_str);
        assert_eq!(
            (status, code.as_str(), answered),
            (400, "InvalidDefinition", Some(expected.as_str())),
            "case {case:?}: expected {expected:?}, got {status} {code} with {body:?}"
        );
    }
}

/// RULE, through the operation that REPORTS a definition's diagnostics rather than
/// refusing it: the same sentence, at the location of the object that carries the member.
#[tokio::test]
async fn a_validation_reports_both_languages_for_a_field_of_the_other_one() {
    let emulator = Emulator::new();

    for Row { case, state, definition_language, detail, under } in rows() {
        let mut definition = json!({
            "StartAt": DECLARED_STATE,
            "States": { DECLARED_STATE: state, "Done": { "Type": "Succeed" } },
        });
        if let Some(language) = definition_language {
            definition["QueryLanguage"] = json!(language);
        }
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string(), "severity": SEVERITY_ERROR }),
        )
        .await;
        assert_eq!(
            result_of(&body),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: a field of the other query language fails the definition, got {body:?}"
        );
        let expected = json!({
            "severity": SEVERITY_ERROR,
            "code": SCHEMA_VALIDATION_FAILED,
            "message": detail,
            "location": format!("/States/{DECLARED_STATE}{under}"),
        });
        let reported = diagnostics(&body);
        assert!(
            reported.contains(&expected),
            "case {case:?}: expected the diagnostic {expected:?}, got {reported:?}"
        );
    }
}

/// The control: the same states WITHOUT the member of the other language are accepted, so
/// what the refusals above report is the member rather than the state or its language.
#[tokio::test]
async fn the_same_state_written_in_one_language_alone_is_accepted() {
    let emulator = Emulator::new();

    // (case, the state, the states it continues to)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "a JSONata Pass that puts out what that language builds",
            json!({
                "Type": "Pass",
                "QueryLanguage": JSONATA,
                "Output": { "keep": 1 },
                "End": true,
            }),
            json!({}),
        ),
        (
            "a JSONPath Pass that renders the payload template that language declares",
            json!({ "Type": "Pass", "Parameters": { "keep": 1 }, "End": true }),
            json!({}),
        ),
        (
            "a JSONata Choice state whose rule states its own Condition",
            json!({
                "Type": "Choice",
                "QueryLanguage": JSONATA,
                "Choices": [{ "Condition": "{% $states.input.x = 1 %}", "Next": "Done" }],
                "Default": "Done",
            }),
            json!({ "Done": { "Type": "Succeed" } }),
        ),
    ];

    for (case, state, beside) in rows {
        let mut states = json!({ DECLARED_STATE: state });
        for (name, declared) in beside.as_object().expect("the row's states") {
            states[name] = declared.clone();
        }
        let definition = json!({ "StartAt": DECLARED_STATE, "States": states });
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string(), "severity": SEVERITY_ERROR }),
        )
        .await;
        assert_eq!(
            (result_of(&body), diagnostics(&body).len()),
            ("OK", 0),
            "case {case:?}: expected a definition written in one language to pass, got {body:?}"
        );
    }
}

/// The message a create and an update refuse such a definition with is the same sentence
/// in the same envelope: one diagnostic builder serves every reader of a definition, so a
/// client cannot be told two things about one field.
#[tokio::test]
async fn a_create_refuses_the_field_in_the_same_sentence() {
    let emulator = Emulator::new();

    let definition = json!({
        "QueryLanguage": JSONATA,
        "StartAt": DECLARED_STATE,
        "States": { DECLARED_STATE: { "Type": "Pass", "Parameters": { "keep": 1 }, "End": true } },
    })
    .to_string();
    let (status, body) = emulator
        .call(
            "CreateStateMachine",
            &json!({
                "name": "mixed-query-languages",
                "definition": definition,
                "roleArn": ROLE_ARN,
            }),
        )
        .await;
    let expected = refusal(&subject(
        &of_the_other_language(JSONATA, "Parameters", JSONPATH),
        &format!("/States/{DECLARED_STATE}"),
    ));
    assert_eq!(
        (status, error_code(&body).as_str(), string(&body, "message")),
        (400, "InvalidDefinition", expected.clone()),
        "expected the create to be refused with {expected:?}, got {status} with {body:?}"
    );
}
