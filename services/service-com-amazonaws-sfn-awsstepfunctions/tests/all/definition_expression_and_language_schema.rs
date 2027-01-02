// SPDX-License-Identifier: CC0-1.0

//! What the Amazon States Language admits in the EXPRESSIONS a definition writes and in
//! the members each QUERY LANGUAGE gives a state, driven end to end over this service's
//! own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production router.
//!
//! The rules under test, each over a table whose rows differ along what the rule
//! generalises over rather than along the one definition that exposed it:
//!
//! 1. a member whose name ends in `.$` is READ, so its value is a path the language can
//!    read or an invocation of an intrinsic function: a path is judged by the service's
//!    own reading of one (the dot form spells an identifier, the bracket form a name it
//!    cannot) and an invocation by the grammar of its argument list (every argument a
//!    path, a quoted literal whose escapes are the four the language defines, a scalar
//!    literal or another invocation);
//! 2. an EXPRESS definition performs no work that waits for an answer from outside the
//!    execution, so a `Task` naming an ACTIVITY is refused where it is submitted;
//! 3. a state is written in ONE query language, and a member of the other is a field that
//!    language does not give it, refused in a sentence naming both languages;
//! 4. a `Choice` rule nested under a boolean combinator is a CONDITION of the rule that
//!    holds it and declares no transition of its own;
//! 5. a literal timestamp conforms to the RFC 3339 profile, whose date and time are
//!    separated by `T`;
//! 6. a field of the language and the `*Path` that READS that field's value are
//!    ALTERNATIVES wherever the schema declares both — inside the objects a `Map` state
//!    carries as much as on a state itself — and an object carrying both has declared the
//!    same thing twice.
//!
//! Each rule is read through the same definition by every reader of one: the write path
//! (`CreateStateMachine`, which refuses it), the reporting path
//! (`ValidateStateMachineDefinition`, which reports `FAIL` with the diagnostic) and, for
//! the single state rule 6 is shown on, `TestState`.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` is this binary's crate root, so each is
//! reached through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::{
    SEVERITY_ERROR, VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{members, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The name the state under test is declared under.
const STATE: &str = "Work";

/// The code every defect of the language's SCHEMA is reported under.
const SCHEMA: &str = "SCHEMA_VALIDATION_FAILED";

/// The definition of a `Pass` state whose payload template reads `label.$`.
fn reading_definition(written: &Value) -> String {
    json!({
        "StartAt": STATE,
        "States": {
            STATE: { "Type": "Pass", "Parameters": { "label.$": written }, "End": true },
        },
    })
    .to_string()
}

/// `CreateStateMachine` with `definition`, and what it answered: the status and either
/// the created ARN or the error body.
async fn create(emulator: &Emulator, name: &str, definition: &str) -> (u16, Value) {
    emulator
        .call(
            "CreateStateMachine",
            &json!({ "name": name, "definition": definition, "roleArn": ROLE_ARN }),
        )
        .await
}

/// The ERROR diagnostics a validation reported, as `(message, location)` pairs.
fn subjects(body: &Value) -> Vec<(String, String)> {
    members(body, "message")
        .into_iter()
        .zip(members(body, "location"))
        .collect()
}

/// Assert that `definition` is REFUSED by the write path and reported `FAIL` with the
/// diagnostic `(message, location)` by the reporting path.
async fn refused(
    emulator: &Emulator,
    case: &str,
    name: &str,
    definition: &str,
    expected: (&str, &str),
) {
    let (status, body) = create(emulator, name, definition).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidDefinition"),
        "case {case:?}: the write path refuses the definition, got {status} {body:?}"
    );
    let stated = format!("'{SCHEMA}: {} at {}'", expected.0, expected.1);
    let message = string(&body, "message");
    assert!(
        message.contains(&stated),
        "case {case:?}: expected the refusal to state {stated:?}, got {message:?}"
    );
    let reported = validate(
        emulator,
        case,
        &json!({ "definition": definition, "severity": SEVERITY_ERROR }),
    )
    .await;
    assert_eq!(
        result_of(&reported),
        VALIDATION_RESULT_FAIL,
        "case {case:?}: the reporting path fails the definition, got {reported:?}"
    );
    let found = subjects(&reported);
    assert!(
        found
            .iter()
            .any(|(message, location)| message == expected.0 && location == expected.1),
        "case {case:?}: expected the diagnostic {expected:?}, got {found:?}"
    );
}

/// Assert that `definition` is ACCEPTED by both readers.
async fn accepted(emulator: &Emulator, case: &str, name: &str, definition: &str) {
    let (status, body) = create(emulator, name, definition).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the write path accepts the definition, got {status} {body:?}"
    );
    let reported = validate(
        emulator,
        case,
        &json!({ "definition": definition, "severity": SEVERITY_ERROR }),
    )
    .await;
    assert_eq!(
        result_of(&reported),
        VALIDATION_RESULT_OK,
        "case {case:?}: the reporting path passes the definition, got {reported:?}"
    );
}

/// Rule 1: what a reference field may hold, over a table spanning the FORMS the language
/// gives an evaluated value and the ways each of them is written wrong.
///
/// The rows differ along the form (a path, an intrinsic invocation), along where the
/// value is read from (the state's data, the context object), along how a member name is
/// spelled (the dot shorthand, the bracket form that reads a name the shorthand cannot)
/// and along which part of an invocation is malformed (an argument that is no path, a
/// literal escape the language does not define).
#[tokio::test]
async fn a_reference_field_holds_a_path_or_an_intrinsic_invocation() {
    let emulator = Emulator::new();

    // (case, the value the reference field holds, whether the language admits it)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("a path into the state's data", json!("$.order"), true),
        ("the whole of the state's data", json!("$"), true),
        (
            "a path into the context object",
            json!("$$.Execution.Name"),
            true,
        ),
        (
            // The bracket form reads a name the dot shorthand cannot spell, and the dot
            // before it is a separator that names nothing of its own.
            "a bracket path naming members the shorthand cannot spell",
            json!("$['order id'].['line-total']"),
            true,
        ),
        (
            "an intrinsic invocation over bracket paths",
            json!("States.Format('{}|{}', $['order id'], $.ship['to-city'])"),
            true,
        ),
        (
            // `\\` is one of the four escapes the language defines in a literal.
            "an intrinsic literal carrying an escaped backslash",
            json!(r"States.Format('C:\\{}', $.dir)"),
            true,
        ),
        ("a literal that reads as neither form", json!("label"), false),
        (
            // The shorthand spells an identifier: a name carrying whitespace is read in
            // brackets.
            "a dot-form member name carrying whitespace",
            json!("States.Format('{}', $.order id)"),
            false,
        ),
        (
            "a bracket subscript nothing closes",
            json!("$['order id"),
            false,
        ),
        (
            "a subscript that names no member and no position",
            json!("$[order]"),
            false,
        ),
        (
            // `\q` opens an escape the language does not define.
            "an intrinsic literal carrying an escape the language does not define",
            json!(r"States.Format('C:\q{}', $.dir)"),
            false,
        ),
        (
            "an intrinsic argument that is neither path, literal nor call",
            json!("States.Format('{}', order)"),
            false,
        ),
        (
            "an intrinsic invocation whose argument list never closes",
            json!("States.Format('{}', $.order"),
            false,
        ),
    ];

    for (index, (case, written, admitted)) in rows.into_iter().enumerate() {
        let definition = reading_definition(&written);
        let name = format!("reads-{index}");
        if admitted {
            accepted(&emulator, case, &name, &definition).await;
            continue;
        }
        refused(
            &emulator,
            case,
            &name,
            &definition,
            (
                "The value for the field 'label.$' must be a valid JSONPath or a valid \
                 intrinsic function call",
                &format!("/States/{STATE}/Parameters"),
            ),
        )
        .await;
    }
}

/// Rule 2: an EXPRESS definition performs no work that waits for an answer from outside
/// the execution, so a `Task` naming an activity is refused where it is submitted — and
/// the same definition is accepted for the STANDARD type, which does wait.
#[tokio::test]
async fn an_express_definition_refuses_a_task_that_names_an_activity() {
    let emulator = Emulator::new();

    let activity = "arn:aws:states:us-west-2:000000000000:activity:worker";
    let definition = json!({
        "StartAt": STATE,
        "States": { STATE: { "Type": "Task", "Resource": activity, "End": true } },
    })
    .to_string();

    // (case, the workflow type the definition is judged as, whether it is admitted)
    for (case, workflow_type, admitted) in [
        ("an EXPRESS workflow", "EXPRESS", false),
        ("a STANDARD workflow", "STANDARD", true),
    ] {
        let (status, body) = emulator
            .call(
                "CreateStateMachine",
                &json!({
                    "name": format!("activity-{workflow_type}"),
                    "definition": &definition,
                    "type": workflow_type,
                    "roleArn": ROLE_ARN,
                }),
            )
            .await;
        let reported = validate(
            &emulator,
            case,
            &json!({
                "definition": &definition,
                "type": workflow_type,
                "severity": SEVERITY_ERROR,
            }),
        )
        .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the write path accepts the definition, got {status} {body:?}"
            );
            assert_eq!(
                result_of(&reported),
                VALIDATION_RESULT_OK,
                "case {case:?}: the reporting path passes the definition, got {reported:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: the write path refuses the definition, got {status} {body:?}"
        );
        let found = subjects(&reported);
        let expected = (
            "Express state machine does not support Activity ARN".to_string(),
            format!("/States/{STATE}/Resource"),
        );
        assert!(
            found.contains(&expected),
            "case {case:?}: expected the diagnostic {expected:?}, got {found:?}"
        );
    }
}

/// Rule 3: a state is written in ONE query language, and a member of the other is a field
/// that language does not give it — reported in the sentence naming the language in force,
/// the member and the language that member belongs to, located at the state that carries
/// it.
///
/// The rows differ along the language the state is written in and along the member of the
/// other language it carries, in BOTH directions.
#[tokio::test]
async fn a_state_carrying_a_member_of_the_other_query_language_is_refused() {
    let emulator = Emulator::new();

    // (case, the query language the definition declares, the state under test, the
    //  member of the OTHER language it carries, the language that member belongs to)
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "the payload JSONata hands its work, on a JSONPath Task",
            "JSONPath",
            json!({
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                "Arguments": { "keep": 1 },
                "End": true,
            }),
            "Arguments",
            "JSONata",
        ),
        (
            "what JSONata puts out, on a JSONPath Pass",
            "JSONPath",
            json!({ "Type": "Pass", "Output": { "keep": 1 }, "End": true }),
            "Output",
            "JSONata",
        ),
        (
            "the payload JSONPath renders, on a JSONata Pass",
            "JSONata",
            json!({ "Type": "Pass", "Parameters": { "keep": 1 }, "End": true }),
            "Parameters",
            "JSONPath",
        ),
        (
            "the path JSONPath places its result through, on a JSONata Pass",
            "JSONata",
            json!({ "Type": "Pass", "ResultPath": "$.kept", "End": true }),
            "ResultPath",
            "JSONPath",
        ),
    ];

    for (index, (case, language, state, member, belongs_to)) in rows.into_iter().enumerate() {
        let definition = json!({
            "QueryLanguage": language,
            "StartAt": STATE,
            "States": { STATE: state },
        })
        .to_string();
        refused(
            &emulator,
            case,
            &format!("language-{index}"),
            &definition,
            (
                // RECORDED text: the member IS supported at that position, under the
                // other query language, so the sentence states both languages.
                &format!(
                    "The QueryLanguage is set to '{language}', but field '{member}' is only \
                     supported for the '{belongs_to}' QueryLanguage"
                ),
                &format!("/States/{STATE}"),
            ),
        )
        .await;
    }
}

/// Rule 4: a `Choice` rule nested under a boolean combinator is a CONDITION of the rule
/// that holds it, so the member that says where the execution goes is no field of it —
/// while the rule of the state's own `Choices` array, which IS a branch of the decision,
/// must carry one.
///
/// The rows differ along the combinator the rule is nested under, and along whether the
/// nested rule carries the transition at all.
#[tokio::test]
async fn a_choice_rule_nested_under_a_combinator_declares_no_transition() {
    let emulator = Emulator::new();

    let condition = json!({ "Variable": "$.a", "IsPresent": true });
    // (case, the combinator, the pointer the nested rule sits at, whether it carries Next)
    let rows: Vec<(&str, &str, String, bool)> = vec![
        (
            "a rule nested under And carrying a transition",
            "And",
            format!("/States/{STATE}/Choices[0]/And[0]"),
            true,
        ),
        (
            "a rule nested under Or carrying a transition",
            "Or",
            format!("/States/{STATE}/Choices[0]/Or[0]"),
            true,
        ),
        (
            "a rule nested under And carrying none",
            "And",
            String::new(),
            false,
        ),
    ];

    for (index, (case, combinator, at_rule, carries)) in rows.into_iter().enumerate() {
        let mut nested = condition.clone();
        if carries {
            nested["Next"] = json!("Done");
        }
        let definition = json!({
            "StartAt": STATE,
            "States": {
                STATE: {
                    "Type": "Choice",
                    "Choices": [{ combinator: [nested], "Next": "Done" }],
                    "Default": "Done",
                },
                "Done": { "Type": "Succeed" },
            },
        })
        .to_string();
        let name = format!("nested-{index}");
        if !carries {
            accepted(&emulator, case, &name, &definition).await;
            continue;
        }
        refused(
            &emulator,
            case,
            &name,
            &definition,
            ("Field 'Next' is not supported", &at_rule),
        )
        .await;
    }
}

/// Rule 5: a literal timestamp "MUST conform to the RFC3339 profile of ISO 8601", whose
/// date and time are separated by `T`.
///
/// The rows differ along how the instant is written: the profile's own form, the forms it
/// also admits (a lower-case separator, a numeric offset, fractional seconds), and the
/// forms that denote no instant of the profile (a space separator, a date alone, a word).
#[tokio::test]
async fn a_literal_timestamp_is_read_as_the_rfc3339_profile() {
    let emulator = Emulator::new();

    // (case, the Timestamp the Wait state waits until, whether the profile admits it)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("the profile's own form", "2026-01-01T00:00:00Z", true),
        (
            "the separator the profile also spells lower case",
            "2026-01-01t00:00:00Z",
            true,
        ),
        (
            "an instant stated at a numeric offset",
            "2026-01-01T00:00:00+01:00",
            true,
        ),
        (
            "an instant carrying fractional seconds",
            "2026-01-01T00:00:00.500Z",
            true,
        ),
        (
            "a date and time separated by a space",
            "2026-01-01 00:00:00Z",
            false,
        ),
        ("a date with no time at all", "2026-01-01", false),
        ("a word", "soon", false),
    ];

    for (index, (case, written, admitted)) in rows.into_iter().enumerate() {
        let definition = json!({
            "StartAt": STATE,
            "States": { STATE: { "Type": "Wait", "Timestamp": written, "End": true } },
        })
        .to_string();
        let name = format!("instant-{index}");
        if admitted {
            accepted(&emulator, case, &name, &definition).await;
            continue;
        }
        refused(
            &emulator,
            case,
            &name,
            &definition,
            (
                "String does not match RFC3339 timestamp",
                &format!("/States/{STATE}/Timestamp"),
            ),
        )
        .await;
    }
}

/// Rule 6: a figure an object of the language states and the `*Path` that READS that
/// figure from the state's input are ALTERNATIVES, so an object carrying both has
/// declared the same thing twice — the rule a state's own alternative fields are held to,
/// read off the objects a `Map` state carries.
///
/// The rows differ along the object (an `ItemBatcher`, an `ItemReader`'s `ReaderConfig`),
/// along the pair of alternatives inside it, and along whether the object carries one of
/// them or both. The same `Map` state is read by `TestState`, which judges the single
/// state it is handed by the same walk.
#[tokio::test]
async fn an_object_carries_one_of_each_pair_of_alternatives() {
    let emulator = Emulator::new();

    let processor = json!({
        "StartAt": "Each",
        "States": { "Each": { "Type": "Pass", "End": true } },
    });
    // (case, the member carrying the object, the object, the pair the sentence names)
    let rows: Vec<(&str, &str, Value, Option<&str>)> = vec![
        (
            "an ItemBatcher stating the item count and reading it",
            "ItemBatcher",
            json!({ "MaxItemsPerBatch": 10, "MaxItemsPerBatchPath": "$.size" }),
            Some("MaxItemsPerBatchPath, MaxItemsPerBatch"),
        ),
        (
            "an ItemBatcher stating the byte count and reading it",
            "ItemBatcher",
            json!({
                "MaxInputBytesPerBatch": 1024,
                "MaxInputBytesPerBatchPath": "$.bytes",
            }),
            Some("MaxInputBytesPerBatchPath, MaxInputBytesPerBatch"),
        ),
        (
            "an ItemBatcher stating the item count alone",
            "ItemBatcher",
            json!({ "MaxItemsPerBatch": 10 }),
            None,
        ),
        (
            "an ItemBatcher reading the item count alone",
            "ItemBatcher",
            json!({ "MaxItemsPerBatchPath": "$.size" }),
            None,
        ),
    ];

    for (index, (case, member, object, named)) in rows.into_iter().enumerate() {
        let state = json!({
            "Type": "Map",
            "ItemsPath": "$.rows",
            "ItemProcessor": processor,
            member: object,
            "End": true,
        });
        let definition = json!({ "StartAt": STATE, "States": { STATE: state } }).to_string();
        let name = format!("batcher-{index}");
        let at_object = format!("/States/{STATE}/{member}");
        match named {
            None => accepted(&emulator, case, &name, &definition).await,
            Some(named) => {
                let message = format!("There should only be one of the following fields: [{named}]");
                refused(&emulator, case, &name, &definition, (&message, &at_object)).await;
                // `TestState` judges the ONE state it is handed by the same walk, under
                // the name it declares such a state as, so the same object earns the same
                // subject there.
                let (status, body) = emulator
                    .call(
                        "TestState",
                        &json!({
                            "definition": json!({
                                "Type": "Map",
                                "ItemsPath": "$.rows",
                                "ItemProcessor": processor,
                                member: object,
                                "End": true,
                            })
                            .to_string(),
                            "input": "{}",
                        }),
                    )
                    .await;
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "InvalidDefinition"),
                    "case {case:?}: TestState refuses the state, got {status} {body:?}"
                );
                let stated = format!("'{SCHEMA}: {message} at /States/StateName/{member}'");
                let reported = string(&body, "message");
                assert!(
                    reported.contains(&stated),
                    "case {case:?}: expected TestState to state {stated:?}, got {reported:?}"
                );
            }
        }
    }
}
