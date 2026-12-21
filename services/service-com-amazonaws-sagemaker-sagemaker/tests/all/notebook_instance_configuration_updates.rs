// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateNotebookInstance` and `StartNotebookInstance`, read
//! back through `DescribeNotebookInstance`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! `Emulator` harness `inference_deployment_lifecycle` owns.
//!
//! The rules under test: a member the request CARRIES replaces the stored one and a member
//! it omits leaves the stored value exactly as it was; a `Disassociate*` flag removes what
//! it names, idempotently; an update is taken only from a status in which nothing is running
//! for the instance, and from any other one it is refused naming that set; and a start
//! brings a `Stopped` instance back through `Pending` to `InService` on the clock. The rows
//! differ along what the rules generalise over: which members the update carries, the
//! volume sizes and IMDS versions the model admits, and the status the instance is in when
//! the call lands.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};
use crate::notebook_instance_lifecycle::{create_body, describe, ROLE, SMALL_INSTANCE};

/// How long a poll below gives the clock to settle an instance: far longer than the spans
/// the state gives a notebook instance's provisioning and its stop, so a loaded host still
/// settles well inside it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How often a poll looks again. Only the loop's condition decides when it stops.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A second role, so an update that re-points `RoleArn` states a value the create did not.
const OTHER_ROLE: &str = "arn:aws:iam::000000000000:role/SageMakerNotebookRoleB";

/// Poll `DescribeNotebookInstance` for `name` until it reports `expected`.
///
/// Waits for the CONDITION, never for a fixed time: the instance's transitions are the
/// clock's, and no call has to make them happen.
async fn wait_for_status(emulator: &Emulator, name: &str, expected: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = describe(emulator, name).await;
        if str_field(&described, "NotebookInstanceStatus") == expected {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case status-{name}: the instance must reach {expected} on the clock, last read \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create the notebook instance `name`, let the clock bring it up, stop it and let the clock
/// stop it — the state an update is taken from.
async fn stopped_instance(emulator: &Emulator, name: &str, extra: &Value) {
    emulator
        .ok("CreateNotebookInstance", &create_body(name, extra))
        .await;
    wait_for_status(emulator, name, "InService").await;
    emulator
        .ok(
            "StopNotebookInstance",
            &json!({ "NotebookInstanceName": name }),
        )
        .await;
    wait_for_status(emulator, name, "Stopped").await;
}

/// RULE: `UpdateNotebookInstance` assigns the members the request carries to the stored
/// instance and leaves every member it does not carry exactly as it was, so
/// `DescribeNotebookInstance` reports the updated configuration.
#[tokio::test]
async fn update_notebook_instance_assigns_the_members_it_carries() {
    // Rows differ along the axes the rule generalises over: which members the update
    // carries, the volume size it names (the create's 5 GB default is the floor of
    // `VolumeSizeInGB`'s modelled `range 5..16384`), both members of `RootAccess`, both
    // values `MinimumInstanceMetadataServiceVersion`'s `^(1|2)$` admits, and the update
    // that states nothing at all.
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "volume-size",
            json!({ "VolumeSizeInGB": 6 }),
            json!({ "VolumeSizeInGB": 6 }),
        ),
        (
            "largest-volume-size",
            json!({ "VolumeSizeInGB": 16384 }),
            json!({ "VolumeSizeInGB": 16384 }),
        ),
        (
            "root-access-disabled",
            json!({ "RootAccess": "Disabled" }),
            json!({ "RootAccess": "Disabled" }),
        ),
        (
            "root-access-enabled",
            json!({ "RootAccess": "Enabled" }),
            json!({ "RootAccess": "Enabled" }),
        ),
        (
            "imds-v2",
            json!({
                "InstanceMetadataServiceConfiguration": {
                    "MinimumInstanceMetadataServiceVersion": "2"
                }
            }),
            json!({
                "InstanceMetadataServiceConfiguration": {
                    "MinimumInstanceMetadataServiceVersion": "2"
                }
            }),
        ),
        (
            "imds-v1",
            json!({
                "InstanceMetadataServiceConfiguration": {
                    "MinimumInstanceMetadataServiceVersion": "1"
                }
            }),
            json!({
                "InstanceMetadataServiceConfiguration": {
                    "MinimumInstanceMetadataServiceVersion": "1"
                }
            }),
        ),
        (
            "instance-type-and-role",
            json!({ "InstanceType": "ml.t3.large", "RoleArn": OTHER_ROLE }),
            json!({ "InstanceType": "ml.t3.large", "RoleArn": OTHER_ROLE }),
        ),
        (
            "platform-identifier",
            json!({ "PlatformIdentifier": "notebook-al2-v1" }),
            json!({ "PlatformIdentifier": "notebook-al2-v1" }),
        ),
        (
            "code-repositories",
            json!({
                "DefaultCodeRepository": "https://github.example.com/team/default",
                "AdditionalCodeRepositories": ["https://github.example.com/team/extra"],
            }),
            json!({
                "DefaultCodeRepository": "https://github.example.com/team/default",
                "AdditionalCodeRepositories": ["https://github.example.com/team/extra"],
            }),
        ),
        (
            "every-member-at-once",
            json!({
                "VolumeSizeInGB": 20,
                "RootAccess": "Disabled",
                "InstanceMetadataServiceConfiguration": {
                    "MinimumInstanceMetadataServiceVersion": "2"
                },
                "InstanceType": "ml.m5.xlarge",
            }),
            json!({
                "VolumeSizeInGB": 20,
                "RootAccess": "Disabled",
                "InstanceMetadataServiceConfiguration": {
                    "MinimumInstanceMetadataServiceVersion": "2"
                },
                "InstanceType": "ml.m5.xlarge",
            }),
        ),
        (
            "no-member",
            json!({}),
            // The create's own values, so an update that states nothing changes nothing.
            json!({ "VolumeSizeInGB": 5, "RootAccess": "Enabled", "InstanceType": SMALL_INSTANCE }),
        ),
    ];

    for (index, (case, change, expected)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("nb{index}");
        stopped_instance(&emulator, &name, &json!({})).await;

        let mut request = change.clone();
        request["NotebookInstanceName"] = Value::String(name.clone());
        let (status, updated) = emulator.call("UpdateNotebookInstance", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200 from UpdateNotebookInstance, got {status} {updated}"
        );

        let described = describe(&emulator, &name).await;
        for (member, value) in expected.as_object().expect("an object of members") {
            assert_eq!(
                described.get(member),
                Some(value),
                "case {case}: {member} after the update, got {described:?}"
            );
        }
        // The update changed nothing it was not asked to: the instance keeps its identity
        // and its stopped status.
        assert_eq!(
            str_field(&described, "NotebookInstanceName"),
            name,
            "case {case}: the update must not rename the instance, got {described:?}"
        );
        assert_eq!(
            str_field(&described, "NotebookInstanceStatus"),
            "Stopped",
            "case {case}: an update must not move the status, got {described:?}"
        );
    }
}

/// RULE: a `Disassociate*` flag removes what it names from the stored instance, and "this
/// operation is idempotent": the flag set for something the instance does not have changes
/// nothing rather than failing.
#[tokio::test]
async fn update_notebook_instance_disassociates_what_it_names() {
    let emulator = Emulator::new();
    // The instance starts out holding everything the flags can remove. A lifecycle
    // configuration has to exist before an instance may name it.
    emulator
        .ok(
            "CreateNotebookInstanceLifecycleConfig",
            &json!({ "NotebookInstanceLifecycleConfigName": "hooks" }),
        )
        .await;
    stopped_instance(
        &emulator,
        "equipped",
        &json!({
            "LifecycleConfigName": "hooks",
            "DefaultCodeRepository": "https://github.example.com/team/default",
            "AdditionalCodeRepositories": ["https://github.example.com/team/extra"],
            // `AcceleratorTypes` is no longer a supported parameter, but the flag that
            // removes it is still modelled, so the rule is exercised on it too.
            "AcceleratorTypes": ["ml.eia2.medium"],
        }),
    )
    .await;

    // Rows: each flag, applied in turn, then applied a second time on an instance that no
    // longer has what it removes.
    let rows: [(&str, &str, &str); 4] = [
        (
            "lifecycle-config",
            "DisassociateLifecycleConfig",
            "NotebookInstanceLifecycleConfigName",
        ),
        (
            "default-code-repository",
            "DisassociateDefaultCodeRepository",
            "DefaultCodeRepository",
        ),
        (
            "additional-code-repositories",
            "DisassociateAdditionalCodeRepositories",
            "AdditionalCodeRepositories",
        ),
        (
            "accelerator-types",
            "DisassociateAcceleratorTypes",
            "AcceleratorTypes",
        ),
    ];

    for (case, flag, member) in rows {
        let described = describe(&emulator, "equipped").await;
        assert!(
            described.get(member).is_some(),
            "case {case}: the instance must hold {member} before the flag, got {described:?}"
        );

        for attempt in ["first", "repeated"] {
            let (status, updated) = emulator
                .call(
                    "UpdateNotebookInstance",
                    &json!({ "NotebookInstanceName": "equipped", flag: true }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case}/{attempt}: expected HTTP 200, got {status} {updated}"
            );
            let described = describe(&emulator, "equipped").await;
            assert!(
                described.get(member).is_none(),
                "case {case}/{attempt}: {member} must be gone, got {described:?}"
            );
        }
    }
}

/// RULE: an update is taken only from a status in which nothing is running for the instance
/// (`Stopped` or `Failed`); from any other status it is refused with HTTP 400
/// `ValidationException` naming the current status, the statuses it is taken from and the
/// status it could not move the instance to — and the stored instance keeps every member.
#[tokio::test]
async fn update_notebook_instance_is_refused_while_the_instance_is_running() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateNotebookInstance",
            &create_body("running", &json!({})),
        )
        .await;

    // Rows: the two non-quiescent statuses a client can observe — the `Pending` a fresh
    // create leaves, and the `InService` the clock owes it.
    for expected_status in ["Pending", "InService"] {
        if expected_status == "InService" {
            wait_for_status(&emulator, "running", "InService").await;
        }
        let described = describe(&emulator, "running").await;
        if str_field(&described, "NotebookInstanceStatus") != expected_status {
            // The clock moved past `Pending` before this row ran; the `InService` row below
            // asserts the same rule on the status it did reach.
            continue;
        }

        let (status, refused) = emulator
            .call(
                "UpdateNotebookInstance",
                &json!({ "NotebookInstanceName": "running", "VolumeSizeInGB": 30 }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {expected_status}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {expected_status}: error code, got {refused:?}"
        );
        assert!(
            message(&refused).contains(&format!("Status ({expected_status}) not in ([Stopped, Failed])"))
                && message(&refused).contains("Unable to transition to (Updating)"),
            "case {expected_status}: the refusal must name the status, the statuses an \
             update is taken from and the one it could not reach, got {:?}",
            message(&refused)
        );

        // Nothing moved: the volume is still the create's.
        let after = describe(&emulator, "running").await;
        assert_eq!(
            after.get("VolumeSizeInGB"),
            Some(&json!(5)),
            "case {expected_status}: a refused update must change nothing, got {after:?}"
        );
    }

    // And the same update lands once the instance is stopped, so the refusal is the status
    // and nothing else.
    emulator
        .ok(
            "StopNotebookInstance",
            &json!({ "NotebookInstanceName": "running" }),
        )
        .await;
    wait_for_status(&emulator, "running", "Stopped").await;
    emulator
        .ok(
            "UpdateNotebookInstance",
            &json!({ "NotebookInstanceName": "running", "VolumeSizeInGB": 30 }),
        )
        .await;
    let described = describe(&emulator, "running").await;
    assert_eq!(
        described.get("VolumeSizeInGB"),
        Some(&json!(30)),
        "case stopped: the same update must land, got {described:?}"
    );
}

/// RULE: `StartNotebookInstance` launches a `Stopped` instance — the status moves to
/// `Pending` and the clock owes `InService` — keeping every member the instance was
/// stopped with, including whatever an update changed while it was stopped; from any other
/// status the start is refused naming the status it could not move the instance to.
#[tokio::test]
async fn start_notebook_instance_brings_a_stopped_instance_back_up() {
    let emulator = Emulator::new();
    stopped_instance(&emulator, "restarted", &json!({})).await;
    // What the client changed while the instance was down.
    emulator
        .ok(
            "UpdateNotebookInstance",
            &json!({
                "NotebookInstanceName": "restarted",
                "VolumeSizeInGB": 6,
                "RootAccess": "Disabled",
            }),
        )
        .await;

    emulator
        .ok(
            "StartNotebookInstance",
            &json!({ "NotebookInstanceName": "restarted" }),
        )
        .await;
    let settled = wait_for_status(&emulator, "restarted", "InService").await;
    // The configuration the instance comes back with is the one it was stopped with, as
    // the update left it.
    assert_eq!(
        settled.get("VolumeSizeInGB"),
        Some(&json!(6)),
        "case restarted: the volume the update set must survive the restart, got {settled:?}"
    );
    assert_eq!(
        str_field(&settled, "RootAccess"),
        "Disabled",
        "case restarted: the root access the update set must survive the restart, \
         got {settled:?}"
    );
    // A running instance serves its Jupyter endpoint again.
    assert!(
        settled.get("Url").is_some(),
        "case restarted: an InService instance must report its endpoint, got {settled:?}"
    );

    // Rows: a start from every status it is NOT taken from — the instance that is already
    // running, and one that was never created.
    let (status, refused) = emulator
        .call(
            "StartNotebookInstance",
            &json!({ "NotebookInstanceName": "restarted" }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case already-running: expected HTTP 400, got {status} {refused}"
    );
    assert!(
        message(&refused).contains("Status (InService) not in ([Stopped])")
            && message(&refused).contains("Unable to transition to (Pending)"),
        "case already-running: the refusal must name the status and the set a start is \
         taken from, got {:?}",
        message(&refused)
    );

    let (status, refused) = emulator
        .call(
            "StartNotebookInstance",
            &json!({ "NotebookInstanceName": "absent" }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case absent: expected HTTP 400, got {status} {refused}"
    );
    assert_eq!(
        message(&refused),
        "RecordNotFound",
        "case absent: the start resolves the record, so its refusal is the bare sentinel \
         carrying nothing of the request, got {refused:?}"
    );
}

/// RULE: an `UpdateNotebookInstance` naming an instance nothing is stored under is refused
/// with HTTP 400 and creates nothing.
#[tokio::test]
async fn updating_a_notebook_instance_that_is_not_stored_is_refused() {
    let emulator = Emulator::new();
    // An instance that DOES exist, so the refusal below is about the name rather than an
    // empty store.
    emulator
        .ok(
            "CreateNotebookInstance",
            &create_body("present", &json!({ "RoleArn": ROLE })),
        )
        .await;

    let (status, refused) = emulator
        .call(
            "UpdateNotebookInstance",
            &json!({ "NotebookInstanceName": "absent", "VolumeSizeInGB": 30 }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case absent: expected HTTP 400, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "case absent: error code, got {refused:?}"
    );
    assert_eq!(
        message(&refused),
        "RecordNotFound",
        "case absent: the update resolves the record, so its refusal is the bare sentinel \
         carrying nothing of the request, got {refused:?}"
    );

    let (read_status, read_body) = emulator
        .call(
            "DescribeNotebookInstance",
            &json!({ "NotebookInstanceName": "absent" }),
        )
        .await;
    assert_eq!(
        read_status, 400,
        "case absent: the refused update must store nothing, got {read_status} {read_body}"
    );
}
