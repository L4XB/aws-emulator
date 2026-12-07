// SPDX-License-Identifier: CC0-1.0

//! What a started `DeleteStateMachine` WAITS FOR, driven over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`.
//!
//! RULE: `DeleteStateMachine` "is an asynchronous operation. It sets the state machine's
//! status to DELETING and begins the deletion process", and what it waits for is the
//! CONDITION the same documentation states — "a state machine is deleted only when all its
//! executions are completed" — and nothing else. So a state machine with no unfinished run
//! has nothing to wait for and is REMOVED by the delete itself: the first read of its ARN
//! afterwards already reports the modelled `StateMachineDoesNotExist`, and so does every
//! other call addressed to it. One whose runs have not completed keeps reporting `DELETING`
//! until the termination those runs are owed falls due, and then goes the same way. The one
//! exception is the workflow type the service publishes a span for — "for EXPRESS state
//! machines, the deletion happens eventually (usually in less than a minute)" — whose record
//! reports `DELETING` for that span whatever is running on it.
//!
//! The rows differ along what the rule generalises over: whether the state machine has a run
//! the deletion waits for (none at all, one that has already completed, one still going) and
//! the workflow type (`STANDARD`, and the `EXPRESS` type with its published span).
//!
//! Nothing here is asserted against the clock: a row whose deletion waits reads until the
//! ANSWER CHANGES, under a deadline far longer than any span this emulator holds a deletion
//! open for.
//!
//! The harness (`Emulator`, `string`, `error_code`) is the one `state_machine_lifecycle`
//! builds; `tests/all/main.rs` picks every suite of this target up, so it is reached through
//! `crate::state_machine_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::{
    resource_error_message, STATE_MACHINE_DOES_NOT_EXIST,
};

use crate::state_machine_lifecycle::{error_code, string, Emulator, HELLO_DEFINITION, ROLE_ARN};

/// How long a row whose deletion waits reads for before giving up: generous next to every
/// span this emulator holds a deletion open for, because what the loop waits for is the
/// answer changing.
const DELETION_DEADLINE: Duration = Duration::from_secs(120);

/// How long one read pauses before looking again.
const READ_PAUSE: Duration = Duration::from_millis(50);

/// The status a state machine whose deletion is still waiting for something reports
/// (`StateMachineStatus`: ACTIVE | DELETING).
const STATUS_DELETING: &str = "DELETING";

/// A definition whose run WAITS for far longer than this suite's own deadline, so a run
/// started on it is one the deletion of its state machine is still waiting for.
const HELD_DEFINITION: &str =
    r#"{"StartAt":"Hold","States":{"Hold":{"Type":"Wait","Seconds":1200,"End":true}}}"#;

/// What the state machine of a row carries when the delete arrives.
#[derive(Clone, Copy, Debug)]
enum Runs {
    /// Nothing was ever started on it.
    None,
    /// One run, which has already completed before the delete.
    OneCompleted,
    /// One run that is still going.
    OneUnfinished,
}

/// One row: how the state machine was made and what it is running, and whether the deletion
/// therefore still has something to wait for.
struct Row {
    case: &'static str,
    machine_type: &'static str,
    definition: &'static str,
    runs: Runs,
    /// Whether the delete leaves the record reporting `DELETING` rather than removing it.
    waits: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a STANDARD machine nothing was ever started on",
            machine_type: "STANDARD",
            definition: HELLO_DEFINITION,
            runs: Runs::None,
            waits: false,
        },
        Row {
            case: "a STANDARD machine whose only run has already completed",
            machine_type: "STANDARD",
            definition: HELLO_DEFINITION,
            runs: Runs::OneCompleted,
            waits: false,
        },
        Row {
            case: "a STANDARD machine whose run is still going",
            machine_type: "STANDARD",
            definition: HELD_DEFINITION,
            runs: Runs::OneUnfinished,
            waits: true,
        },
        Row {
            case: "an EXPRESS machine nothing was started on, whose span is published",
            machine_type: "EXPRESS",
            definition: HELLO_DEFINITION,
            runs: Runs::None,
            waits: true,
        },
    ]
}

/// Create the state machine of a row and answer its ARN.
async fn create_of_type(
    emulator: &Emulator,
    name: &str,
    definition: &str,
    machine_type: &str,
) -> String {
    let created = emulator
        .ok(
            "CreateStateMachine",
            &json!({
                "name": name,
                "definition": definition,
                "roleArn": ROLE_ARN,
                "type": machine_type,
            }),
        )
        .await;
    string(&created, "stateMachineArn")
}

/// Read the execution `execution` until it is no longer `RUNNING`, so a row that wants a
/// COMPLETED run has one. The wait is for the status, never for a span.
async fn read_until_completed(emulator: &Emulator, case: &str, execution: &str) {
    let deadline = Instant::now() + DELETION_DEADLINE;
    loop {
        let described = emulator
            .ok("DescribeExecution", &json!({ "executionArn": execution }))
            .await;
        let status = string(&described, "status");
        if status != "RUNNING" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the run to complete, still {status:?}"
        );
        ::tokio::time::sleep(READ_PAUSE).await;
    }
}

/// `(status, errorCode)` of `DescribeStateMachine` for `machine`, plus the body, so a row
/// asserts on the answer a client reads.
async fn read(emulator: &Emulator, machine: &str) -> (u16, Value) {
    emulator
        .call("DescribeStateMachine", &json!({ "stateMachineArn": machine }))
        .await
}

/// Assert that every call addressed to `machine` reports it as absent: the read, the start of
/// a run on it, and the listing it would appear in.
async fn assert_absent(emulator: &Emulator, case: &str, machine: &str) {
    let expected_message = resource_error_message(STATE_MACHINE_DOES_NOT_EXIST, machine);
    let (status, body) = read(emulator, machine).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "StateMachineDoesNotExist"),
        "case {case:?}: a removed state machine must not describe, got {status} with body \
         {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(expected_message.as_str()),
        "case {case:?}: expected the message {expected_message:?}, got {body:?}"
    );

    let (status, body) = emulator
        .call(
            "StartExecution",
            &json!({ "stateMachineArn": machine, "input": "{}" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "StateMachineDoesNotExist"),
        "case {case:?}: no run starts on a removed state machine, got {status} with body \
         {body:?}"
    );

    let listed = emulator.ok("ListStateMachines", &json!({})).await;
    let names: Vec<String> = listed
        .get("stateMachines")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|item| string(item, "stateMachineArn"))
        .collect();
    assert!(
        !names.iter().any(|arn| arn == machine),
        "case {case:?}: a removed state machine must not be listed, got {names:?}"
    );
}

/// RULE: the deletion waits for the state machine's unfinished runs and for nothing else, so
/// one with none is gone by the time the next call is answered.
#[tokio::test]
async fn a_deletion_waits_for_unfinished_runs_and_for_nothing_else() {
    let emulator = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            machine_type,
            definition,
            runs,
            waits,
        } = row;
        let machine = create_of_type(
            &emulator,
            &format!("deletion-condition-{index}"),
            definition,
            machine_type,
        )
        .await;

        // An EXPRESS workflow is started synchronously, so only the STANDARD rows carry a
        // run this read can follow; what each row needs is a run in the state it names.
        match runs {
            Runs::None => {}
            Runs::OneCompleted => {
                let execution = string(
                    &emulator
                        .ok(
                            "StartExecution",
                            &json!({
                                "stateMachineArn": &machine,
                                "name": "completed",
                                "input": "{}",
                            }),
                        )
                        .await,
                    "executionArn",
                );
                read_until_completed(&emulator, case, &execution).await;
            }
            Runs::OneUnfinished => {
                let execution = string(
                    &emulator
                        .ok(
                            "StartExecution",
                            &json!({
                                "stateMachineArn": &machine,
                                "name": "unfinished",
                                "input": "{}",
                            }),
                        )
                        .await,
                    "executionArn",
                );
                let described = emulator
                    .ok("DescribeExecution", &json!({ "executionArn": &execution }))
                    .await;
                assert_eq!(
                    string(&described, "status"),
                    "RUNNING",
                    "case {case:?}: the run the deletion must wait for is still going, got \
                     {described:?}"
                );
            }
        }

        emulator
            .ok("DeleteStateMachine", &json!({ "stateMachineArn": &machine }))
            .await;

        if waits {
            // The deletion still has something to wait for, so the record is there and
            // reports the status the delete set.
            let (status, body) = read(&emulator, &machine).await;
            assert_eq!(
                (status, body.get("status").and_then(Value::as_str)),
                (200, Some(STATUS_DELETING)),
                "case {case:?}: a deletion with something to wait for reports {STATUS_DELETING}, \
                 got {status} with body {body:?}"
            );
            // And it still GOES THROUGH: the loop reads until the answer changes.
            let deadline = Instant::now() + DELETION_DEADLINE;
            loop {
                let (status, body) = read(&emulator, &machine).await;
                if status != 200 {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected the deletion to go through, still answered \
                     {status} with body {body:?}"
                );
                ::tokio::time::sleep(READ_PAUSE).await;
            }
        }

        // Whichever way the row got here, the record is gone and every call addressed to it
        // says so — and for a row with nothing to wait for, this is the FIRST call after the
        // delete, with no wait of any kind in between.
        assert_absent(&emulator, case, &machine).await;

        // Deleting it again is the same success: the post-condition the caller asked for
        // already holds, and the operation models no does-not-exist error.
        emulator
            .ok("DeleteStateMachine", &json!({ "stateMachineArn": &machine }))
            .await;
        assert_absent(&emulator, case, &machine).await;
    }
}
