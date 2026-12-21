// SPDX-License-Identifier: CC0-1.0

//! The ONE harness of this test crate, driven through an operation of each suite that
//! used to carry a private copy of it.
//!
//! How a request of this plane is put on the wire and how its answer is read back is
//! one rule — the engine holding the command an execution starts from, the router the
//! request is dispatched through, the host and credential scope it is addressed with,
//! and the empty-body-to-JSON-null reading of what comes back. These rows drive that
//! single path (`tests/all/support.rs`) through every operation the suites reach for:
//! `StartCommandExecution` in each of the three forms the shared entry points put it
//! on the wire in, then `GetPendingJobExecutions`, `StartNextPendingJobExecution`,
//! `DescribeJobExecution`, `UpdateJobExecution`, a refusal read off that same path,
//! and the stored record the shared store holds afterwards.

use serde_json::{json, Value};
use service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::state::{
    now_epoch_seconds, STATUS_IN_PROGRESS,
};
use service_common::iot_job_executions::STATUS_TIMED_OUT;

use crate::support::{error_code, job_ids, Emulator, COMMAND_ARN, STATUS_SUCCEEDED};

/// A read of one execution that names neither `includeJobDocument` nor
/// `executionNumber`.
const NO_QUERY: &str = "";

/// How a row puts its `StartCommandExecution` on the wire — one per entry point the
/// shared harness offers, since a suite reaches for whichever of them its table needs.
#[derive(Debug, Clone, Copy)]
enum StartForm {
    /// The whole request document, for a row that varies members no typed helper
    /// takes (a `clientToken`, an `executionTimeoutSeconds`).
    WholeDocument,
    /// The target, the command and the `parameters` a row supplies.
    Members,
    /// The accept asserted for the row, answering the minted id.
    MintedId,
}

/// Start one execution on `thing` the way `form` says, and answer the id it minted.
///
/// The device is registered first whichever form the start takes: an execution is
/// started only on a device the account's thing registry holds.
async fn start(emulator: &Emulator, form: StartForm, thing: &str) -> String {
    emulator.register_thing(thing);
    let target = format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}");
    match form {
        StartForm::WholeDocument => {
            let (status, body) = emulator
                .start_command_body(json!({
                    "targetArn": target,
                    "commandArn": COMMAND_ARN,
                    "clientToken": format!("token-for-{thing}"),
                }))
                .await;
            minted_id(form, status, &body)
        }
        StartForm::Members => {
            let (status, body) = emulator
                .start_command(
                    &target,
                    COMMAND_ARN,
                    Some(&json!({"mode": {"S": "pulse"}})),
                )
                .await;
            minted_id(form, status, &body)
        }
        StartForm::MintedId => emulator.start_command_on(thing, None).await,
    }
}

/// The `executionId` an accepted start answers with.
fn minted_id(form: StartForm, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 200,
        "case {form:?}: the start must be served, got {status} {body}"
    );
    body["executionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {form:?}: expected an executionId, got {body}"))
        .to_string()
}

/// RULE: every device-facing operation of this plane is reached over ONE request
/// path, so an execution started through any of the shared entry points is the same
/// execution the listing, the poll, the read, the write and the shared store report.
///
/// The rows differ in the form the start takes (the whole document, the members, the
/// minted id) and in the device they target; each then drives the four operations
/// behind it and reads the stored record back.
#[tokio::test]
async fn every_start_form_drives_this_plane_over_the_one_shared_path() {
    let emulator = Emulator::new();

    // (the form the start takes, the device it targets)
    let rows: [(StartForm, &str); 3] = [
        (StartForm::WholeDocument, "laser-shared-document"),
        (StartForm::Members, "laser-shared-members"),
        (StartForm::MintedId, "laser_shared:minted"),
    ];

    for (form, thing) in rows {
        let id = start(&emulator, form, thing).await;

        let (status, listed) = emulator.pending(thing).await;
        assert_eq!(
            (status, job_ids(&listed["queuedJobs"])),
            (200, vec![id.clone()]),
            "case {form:?}: the listing must report the started execution, got {status} {listed}"
        );

        let (status, started) = emulator.start_next(thing, json!({})).await;
        assert_eq!(
            (
                status,
                started["execution"]["jobId"].as_str(),
                started["execution"]["status"].as_str(),
            ),
            (200, Some(id.as_str()), Some(STATUS_IN_PROGRESS)),
            "case {form:?}: the poll must hand the device its execution, got {status} {started}"
        );

        let (status, described) = emulator.describe(thing, &id, NO_QUERY).await;
        assert_eq!(
            (status, described["execution"]["status"].as_str()),
            (200, Some(STATUS_IN_PROGRESS)),
            "case {form:?}: the read must report the taken-up execution, got {status} {described}"
        );

        let (status, updated) = emulator
            .update(
                thing,
                &id,
                json!({"status": STATUS_SUCCEEDED, "includeJobExecutionState": true}),
            )
            .await;
        assert_eq!(
            (status, updated["executionState"]["status"].as_str()),
            (200, Some(STATUS_SUCCEEDED)),
            "case {form:?}: the device's report must be accepted, got {status} {updated}"
        );

        let stored = emulator.stored_execution(thing, &id);
        assert_eq!(
            stored.status, STATUS_SUCCEEDED,
            "case {form:?}: the shared store must hold the reported status, got {stored:?}"
        );
    }
}

/// RULE: a refusal travels back over the same path as an accept — the status, the
/// error code the body names and the header a restJson1 client resolves the shape
/// from — and so does a transition the clock already owed, which the shared store
/// holds afterwards stamped at the deadline it was owed at.
#[tokio::test]
async fn a_refusal_and_a_clock_driven_move_come_back_over_the_same_path() {
    let emulator = Emulator::new();
    let thing = "laser-shared-refusal";

    // A `commandArn` the shared index does not hold: the start is refused, and the
    // refusal is read back off the harness's own answer.
    let answered = emulator
        .answer(
            "POST",
            "/command-executions",
            Some(json!({
                "targetArn": format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}"),
                "commandArn": "arn:aws:iot:us-east-1:111122223333:command/never-created",
            })),
        )
        .await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.body),
            answered.error_type.as_deref(),
        ),
        (400, "ValidationException", Some("ValidationException")),
        "an unregistered command must be refused as a validation failure, got {answered:?}"
    );

    // The deadline an accepted start armed, moved into the past through the harness's
    // own seeding accessor: the state a live service reaches by waiting.
    let id = emulator.start_command_on(thing, Some(300)).await;
    let deadline = now_epoch_seconds() - 1;
    emulator.with_stored_execution(thing, &id, |record| {
        record.execution_timeout_expires_at = Some(deadline);
    });

    let (status, described) = emulator.describe(thing, &id, NO_QUERY).await;
    assert_eq!(
        (status, error_code(&described)),
        (410, "TerminalStateException"),
        "an execution past its deadline must be refused as terminal, got {status} {described}"
    );
    let stored = emulator.stored_execution(thing, &id);
    assert_eq!(
        (stored.status.as_str(), stored.last_updated_at),
        (STATUS_TIMED_OUT, deadline),
        "the shared store must hold the move the clock owed, got {stored:?}"
    );
}
