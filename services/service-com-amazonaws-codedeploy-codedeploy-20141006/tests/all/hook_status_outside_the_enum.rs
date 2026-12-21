// SPDX-License-Identifier: CC0-1.0

//! What a lifecycle event hook result OUTSIDE the `LifecycleEventStatus` value set is
//! refused with, driven over the wire.
//!
//! The rule: a reported hook status that is not one of the two results a validation
//! function returns is refused 400 `InvalidLifecycleEventHookExecutionStatusException`
//! with CodeDeploy's own sentence — fixed text plus the status the request carried —
//! whether the value is a member of the model's enum or outside it altogether. A hook
//! implementation branches on that sentence to decide whether to retry or to abort, so
//! a value the model's value set does not list earns the same wording rather than the
//! constraint walk's clause about a member path and a value set.
//!
//! The wire plumbing is the lifecycle suite's shared harness
//! (`tests/all/codedeploy_lifecycle.rs`), so this service's awsJson envelope and its
//! error codes are exercised rather than bypassed.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    deployment_id_on_free_group, error_code, s3_revision, seeded_group, Emulator,
};

/// The sentence CodeDeploy refuses a status that is no validation result with: fixed
/// text, then the status value the request carried and nothing else.
fn unsupported_status(status: &str) -> String {
    format!("Unsupported Container lifecycle event hook execution status {status}")
}

/// Report `status` for hook execution `execution_id` of `deployment_id`.
async fn report(
    emulator: &Emulator,
    deployment_id: &str,
    execution_id: &str,
    status: &str,
) -> (u16, Value) {
    emulator
        .call(
            "PutLifecycleEventHookExecutionStatus",
            json!({
                "deploymentId": deployment_id,
                "lifecycleEventHookExecutionId": execution_id,
                "status": status,
            }),
        )
        .await
}

/// Create an application, a deployment group on `platform` and one deployment of it,
/// answering the minted deployment id.
async fn given_deployment(emulator: &Emulator, application: &str, platform: &str) -> String {
    let group = seeded_group(emulator, application, platform).await;
    deployment_id_on_free_group(
        emulator,
        json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": s3_revision("my-bucket", "app.zip"),
        }),
    )
    .await
}

/// RULE: a reported hook status that is no validation result is refused
/// `InvalidLifecycleEventHookExecutionStatusException` (HTTP 400) with CodeDeploy's own
/// sentence stating the status the request carried — for a value the model's
/// `LifecycleEventStatus` set does not list just as for one it does.
#[tokio::test]
async fn a_status_outside_the_enum_states_codedeploys_own_sentence() {
    let emulator = Emulator::new();
    let deployment_id = given_deployment(&emulator, "hook-status-outside", "Lambda").await;

    // Rows differ along the FORM of the value: a result name the service does not
    // have at all, one of the two it does have spelled in another case, a member of
    // the model's set that is no validation result
    // (`smithy_query(query="shape",shape="LifecycleEventStatus")`: Pending, InProgress,
    // Succeeded, Failed, Skipped, Unknown), a value carrying separators, and a long
    // one. Each row's expectation is BUILT from that row's own value.
    let cases: &[(&str, &str)] = &[
        ("a result name the service does not have", "Passed"),
        ("the same, in another spelling", "PASSED"),
        ("a reportable result in the wrong case", "succeeded"),
        ("the other reportable result in the wrong case", "failed"),
        ("a member of the set that is no result", "InProgress"),
        ("another member of the set that is no result", "Skipped"),
        ("a value carrying separators", "Hook-Passed_OK"),
        (
            "a long value",
            "PassedPassedPassedPassedPassedPassedPassedPassedPassedPassed",
        ),
    ];

    for (index, (case, status)) in cases.iter().enumerate() {
        // Each row reports against its own hook execution, so no row is refused for
        // being a second report of one hook execution.
        let (code, body) = report(
            &emulator,
            &deployment_id,
            &format!("hook-{index}"),
            status,
        )
        .await;
        assert_eq!(
            (code, error_code(&body).as_str()),
            (400, "InvalidLifecycleEventHookExecutionStatusException"),
            "case {case:?}: expected the status to be refused, got {code} {body:?}"
        );
        let expected = unsupported_status(status);
        let actual = body["message"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains("constraint") && !actual.contains("'status'"),
            "case {case:?}: expected the error's own sentence rather than the constraint \
             walk's clause, got {actual:?}"
        );
    }
}

/// RULE, read along the other axis: the refusal is about the VALUE the request
/// reported, so a status that is no validation result is refused the same way
/// whichever hook execution of the deployment it was reported against — one the
/// deployment issued an id for, and one it never issued.
#[tokio::test]
async fn the_value_is_judged_wherever_it_is_reported() {
    let emulator = Emulator::new();
    let held = given_deployment(&emulator, "hook-status-anywhere", "Lambda").await;

    // Rows differ along the hook execution the report was addressed to: the first one
    // the deployment dispatched, and an id it never issued.
    let cases: &[(&str, &str)] = &[
        ("a hook execution the deployment dispatched", "hook-0"),
        (
            "an execution id that deployment never issued",
            "hook-never-issued",
        ),
    ];

    for (case, execution_id) in cases {
        let (code, body) = report(&emulator, &held, execution_id, "Passed").await;
        assert_eq!(
            (code, error_code(&body).as_str()),
            (400, "InvalidLifecycleEventHookExecutionStatusException"),
            "case {case:?}: expected the status to be refused, got {code} {body:?}"
        );
        let expected = unsupported_status("Passed");
        let actual = body["message"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
