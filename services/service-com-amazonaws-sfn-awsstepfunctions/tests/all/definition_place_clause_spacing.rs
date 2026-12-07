// SPDX-License-Identifier: CC0-1.0

//! How the subject of an `InvalidDefinition` JOINS a diagnostic's sentence to the place it
//! was found, byte for byte, driven end to end over this service's own wire protocol
//! (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the
//! production router.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > Every subject an `InvalidDefinition` quotes joins the sentence and the place with the
//! > ONE-space ` at <location>` clause, whatever the defect and however deeply the place is
//! > nested; a second space stands before the place only where the sentence the service words
//! > that one refusal with closes with a space of its own, which of the two unsupported
//! > integration patterns' sentences is true of the callback pattern's alone.
//!
//! So the rows differ along the DEFECT diagnosed (a field the language does not declare, the
//! fields an object owes, a state type that is not one of the language's, a `Resource` that is
//! no ARN, and each unsupported integration pattern), along how deeply the place is nested,
//! and along the name of the state that carries the defect. Each row is submitted to both
//! operations that quote a subject, `CreateStateMachine` and `UpdateStateMachine`, so neither
//! can join one rule two ways.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the EXPRESS create is `sync_execution`'s;
//! `tests/all/main.rs` picks this file up, so each is reached through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::INVALID_STATE_MACHINE_DEFINITION;

use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};
use crate::sync_execution::create_express;

/// One row: the case, the definition to submit, and how many of the subjects it earns carry a
/// second space before the place (the sentence's own closing).
struct Row {
    case: &'static str,
    definition: String,
    doubled: usize,
}

/// A one-state definition whose state `state` is `body`.
fn one_state(state: &str, body: Value) -> String {
    json!({ "StartAt": state, "States": { state: body } }).to_string()
}

/// The defects this suite spans, each located somewhere under `/States/`.
fn rows() -> Vec<Row> {
    let mut rows = vec![
        Row {
            case: "a state carrying a field the language does not declare",
            definition: one_state("Finish", json!({ "Type": "Succeed", "Nope": true })),
            doubled: 0,
        },
        Row {
            case: "a Parallel branch that carries neither field it owes",
            definition: one_state(
                "Fork",
                json!({ "Type": "Parallel", "Branches": [{}], "End": true }),
            ),
            doubled: 0,
        },
        Row {
            case: "a Map's processor carrying a field the language does not declare, one level \
                   further down",
            definition: one_state(
                "Iterate",
                json!({
                    "Type": "Map",
                    "ItemProcessor": {
                        "StartAt": "Inner",
                        "States": { "Inner": { "Type": "Pass", "End": true } },
                        "Nope": true,
                    },
                    "End": true,
                }),
            ),
            doubled: 0,
        },
        Row {
            case: "a state whose Type is none of the language's",
            definition: one_state("Mystery", json!({ "Type": "Nope", "End": true })),
            doubled: 0,
        },
        Row {
            case: "a Task naming its work by name rather than by ARN",
            definition: one_state(
                "CallIt",
                json!({ "Type": "Task", "Resource": "my-function", "End": true }),
            ),
            doubled: 0,
        },
        Row {
            case: "a container task through the run-a-job pattern",
            definition: one_state(
                "RunTask",
                json!({
                    "Type": "Task",
                    "Resource": "arn:aws:states:::ecs:runTask.sync",
                    "End": true,
                }),
            ),
            doubled: 0,
        },
        Row {
            case: "a query of an unmounted service through the run-a-job pattern's second \
                   revision",
            definition: one_state(
                "RunQuery",
                json!({
                    "Type": "Task",
                    "Resource": "arn:aws:states:::athena:startQueryExecution.sync:2",
                    "End": true,
                }),
            ),
            doubled: 0,
        },
    ];
    // The ONE sentence that closes with a space of its own, at two integrations and two
    // depths, so nothing but the sentence decides the second space.
    for (case, state, resource) in [
        (
            "a queue through the callback pattern",
            "AwaitApproval",
            "arn:aws:states:::sqs:sendMessage.waitForTaskToken",
        ),
        (
            "this service's own nested execution through the callback pattern, at a state of \
             another name",
            "AskTheChild",
            "arn:aws:states:::states:startExecution.waitForTaskToken",
        ),
    ] {
        rows.push(Row {
            case,
            definition: one_state(
                state,
                json!({ "Type": "Task", "Resource": resource, "End": true }),
            ),
            doubled: 1,
        });
    }
    rows.push(Row {
        case: "the callback pattern inside a Parallel branch, one level further down",
        definition: one_state(
            "Fork",
            json!({
                "Type": "Parallel",
                "Branches": [{
                    "StartAt": "AwaitApproval",
                    "States": {
                        "AwaitApproval": {
                            "Type": "Task",
                            "Resource": "arn:aws:states:::sqs:sendMessage.waitForTaskToken",
                            "End": true,
                        },
                    },
                }],
                "End": true,
            }),
        ),
        doubled: 1,
    });
    rows
}

/// What the subjects of one refusal say about the join: the whole message, how many places it
/// states, and how many of those a second space stands before.
fn joins(message: &str) -> (usize, usize) {
    (
        message.matches(" at /States/").count(),
        message.matches("  at /States/").count(),
    )
}

/// Asserts the one join rule over the message `message` of the row `case`.
fn assert_joined(case: &str, operation: &str, message: &str, doubled: usize) {
    let (places, seconds) = joins(message);
    assert!(
        places >= 1,
        "case {case:?}: expected {operation} to state a place under /States/, got {message:?}"
    );
    assert_eq!(
        seconds, doubled,
        "case {case:?}: expected {doubled} of the {places} place(s) {operation} states to carry \
         a second space before it, got {seconds} in {message:?}"
    );
}

/// RULE: `CreateStateMachine` and `UpdateStateMachine` quote every subject with the one-space
/// ` at <location>` clause, and a second space stands before the place only where the
/// sentence of that refusal closes with one.
#[tokio::test]
async fn both_writers_join_the_sentence_and_the_place_with_one_space() {
    let emulator = Emulator::new();
    // One EXPRESS state machine the update rows submit the refused definition TO, created from
    // a definition that carries no defect at all.
    let standing = create_express(
        &emulator,
        "place-clause-standing",
        &json!({"StartAt": "Done", "States": {"Done": {"Type": "Pass", "End": true}}}).to_string(),
    )
    .await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let (status, body) = emulator
            .call(
                "CreateStateMachine",
                &json!({
                    "name": format!("place-clause-{index}"),
                    "definition": &row.definition,
                    "roleArn": ROLE_ARN,
                    "type": "EXPRESS",
                }),
            )
            .await;
        let (code, message) = (error_code(&body), string(&body, "message"));
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition from the create, got {status} {code} \
             with {message:?}"
        );
        assert!(
            message.starts_with(&format!("{INVALID_STATE_MACHINE_DEFINITION}: '")),
            "case {case:?}: expected the create to quote its subjects in this service's \
             envelope, got {message:?}"
        );
        assert_joined(case, "the create", &message, row.doubled);

        let (status, body) = emulator
            .call(
                "UpdateStateMachine",
                &json!({ "stateMachineArn": &standing, "definition": &row.definition }),
            )
            .await;
        let (code, updated) = (error_code(&body), string(&body, "message"));
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition from the update, got {status} {code} \
             with {updated:?}"
        );
        assert_eq!(
            updated, message,
            "case {case:?}: expected the update to answer the create's message {message:?}, got \
             {updated:?}"
        );
    }
}
