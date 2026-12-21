// SPDX-License-Identifier: CC0-1.0

//! What makes two audit frameworks the SAME framework: a create whose controls
//! duplicate those of a framework the account already holds is refused, under
//! whatever name it asked for.
//!
//! The rules under test:
//!
//! * a framework is what it EVALUATES — the controls it holds and the scope each
//!   control is evaluated over — so a create stating the controls of a stored
//!   framework is refused 400 `AlreadyExistsException`, whatever NAME it carries,
//!   and nothing is stored under that name;
//! * the comparison is over what the controls mean rather than the bytes they
//!   arrived in: the ORDER of the list does not change which framework it states,
//!   while any difference in the controls themselves — one more control, another
//!   control, another scope, another input parameter — states a framework of its
//!   own, which is accepted and reads back;
//! * the refusal attributes the conflict to the controls and configuration and
//!   names the account and the framework the create asked for, so the name it
//!   refused is still free: the same name, created again with a different control
//!   scope, is accepted.
//!
//! The rows span what the rule generalises over — the number of controls, their
//! order, each optional part of a control (its input parameters and each selector
//! of its scope) — rather than the name of the framework. Every case drives real
//! HTTP through the router; the harness is the shared one in
//! `vault_and_backup_job.rs` and the framework helpers the ones in `framework.rs`.

use serde_json::{json, Value};

use crate::framework::{create_framework, describe_framework, text};
use crate::vault_and_backup_job::{error_code, router, ACCOUNT};

/// How AWS words "this account already holds a framework the one being created
/// would duplicate": fixed text attributing the conflict to the controls and the
/// configuration, over the account and the name the create asked for.
fn already_exists_message(name: &str) -> String {
    format!(
        "A framework with these controls and configurations already exists in this account \
         {ACCOUNT}. To create new framework {name}, change the number or scope of the controls."
    )
}

/// How AWS words "the framework asked about is not one this account holds".
fn not_found_message(name: &str) -> String {
    format!("Framework {name} not found in account {ACCOUNT}.")
}

/// One `FrameworkControls` entry naming `control` and nothing else.
fn control(control_name: &str) -> Value {
    json!({"ControlName": control_name})
}

/// The rows of the uniqueness table: (case, the controls the account already
/// holds, the controls the second create states, whether the second is refused).
///
/// Every control name is a published Backup Audit Manager control identifier,
/// including ones this issue never cited.
fn uniqueness_cases() -> Vec<(&'static str, Value, Value, bool)> {
    let scoped = json!([{
        "ControlName": "BACKUP_RECOVERY_POINT_MINIMUM_RETENTION_CHECK",
        "ControlInputParameters": [
            {"ParameterName": "requiredRetentionDays", "ParameterValue": "35"},
        ],
        "ControlScope": {"ComplianceResourceTypes": ["EBS", "RDS"]},
    }]);
    vec![
        (
            "one control, stated again",
            json!([control("BACKUP_RECOVERY_POINT_ENCRYPTED")]),
            json!([control("BACKUP_RECOVERY_POINT_ENCRYPTED")]),
            true,
        ),
        (
            "three controls, stated again",
            json!([
                control("BACKUP_RECOVERY_POINT_MANUAL_DELETION_DISABLED"),
                control("BACKUP_RESOURCES_PROTECTED_BY_BACKUP_VAULT_LOCK"),
                control("BACKUP_LAST_RECOVERY_POINT_CREATED"),
            ]),
            json!([
                control("BACKUP_RECOVERY_POINT_MANUAL_DELETION_DISABLED"),
                control("BACKUP_RESOURCES_PROTECTED_BY_BACKUP_VAULT_LOCK"),
                control("BACKUP_LAST_RECOVERY_POINT_CREATED"),
            ]),
            true,
        ),
        (
            "the same three controls in another order",
            json!([
                control("BACKUP_RECOVERY_POINT_MANUAL_DELETION_DISABLED"),
                control("BACKUP_RESOURCES_PROTECTED_BY_BACKUP_VAULT_LOCK"),
                control("BACKUP_LAST_RECOVERY_POINT_CREATED"),
            ]),
            json!([
                control("BACKUP_LAST_RECOVERY_POINT_CREATED"),
                control("BACKUP_RECOVERY_POINT_MANUAL_DELETION_DISABLED"),
                control("BACKUP_RESOURCES_PROTECTED_BY_BACKUP_VAULT_LOCK"),
            ]),
            true,
        ),
        (
            "the same control under the same scope and parameters",
            scoped.clone(),
            scoped.clone(),
            true,
        ),
        (
            "the same control with the scope's types in another order",
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED",
                "ControlScope": {"ComplianceResourceTypes": ["EBS", "RDS", "DynamoDB"]},
            }]),
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED",
                "ControlScope": {"ComplianceResourceTypes": ["DynamoDB", "EBS", "RDS"]},
            }]),
            true,
        ),
        (
            "an absent scope against an empty one",
            json!([control("BACKUP_RESOURCES_PROTECTED_BY_CROSS_REGION_COPY")]),
            json!([{
                "ControlName": "BACKUP_RESOURCES_PROTECTED_BY_CROSS_REGION_COPY",
                "ControlScope": {},
            }]),
            true,
        ),
        (
            "a different control of the same count",
            json!([control("BACKUP_RECOVERY_POINT_ENCRYPTED")]),
            json!([control("RESTORE_TIME_FOR_RESOURCES_MEET_TARGET")]),
            false,
        ),
        (
            "one more control than the stored framework",
            json!([control("BACKUP_RECOVERY_POINT_ENCRYPTED")]),
            json!([
                control("BACKUP_RECOVERY_POINT_ENCRYPTED"),
                control("BACKUP_RESOURCES_PROTECTED_BY_CROSS_ACCOUNT_COPY"),
            ]),
            false,
        ),
        (
            "the same control under a narrower scope",
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED",
                "ControlScope": {"ComplianceResourceTypes": ["EBS", "RDS"]},
            }]),
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED",
                "ControlScope": {"ComplianceResourceTypes": ["EBS"]},
            }]),
            false,
        ),
        (
            "the same control scoped by resource id instead",
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED",
                "ControlScope": {"ComplianceResourceTypes": ["EBS"]},
            }]),
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED",
                "ControlScope": {"ComplianceResourceIds": ["vol-1"]},
            }]),
            false,
        ),
        (
            "the same control scoped by another tag",
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED",
                "ControlScope": {"Tags": {"tier": "gold"}},
            }]),
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_ENCRYPTED",
                "ControlScope": {"Tags": {"tier": "silver"}},
            }]),
            false,
        ),
        (
            "the same control with a different input parameter",
            scoped,
            json!([{
                "ControlName": "BACKUP_RECOVERY_POINT_MINIMUM_RETENTION_CHECK",
                "ControlInputParameters": [
                    {"ParameterName": "requiredRetentionDays", "ParameterValue": "36"},
                ],
                "ControlScope": {"ComplianceResourceTypes": ["EBS", "RDS"]},
            }]),
            false,
        ),
    ]
}

/// A create duplicating a stored framework's controls is refused under a NEW
/// name and stores nothing; a create whose controls differ in any way is a
/// framework of its own and reads back.
#[tokio::test]
async fn a_create_duplicating_the_stored_controls_is_refused_under_any_name() {
    for (case, held, requested, refused) in uniqueness_cases() {
        // One router per row: the row's account holds only what the row stored.
        let router = router();
        let (status, created) = create_framework(
            &router,
            &json!({"FrameworkName": "HeldFramework", "FrameworkControls": held}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first CreateFramework 200, got {status} {created:?}"
        );

        let second = "SecondFramework";
        let (status, answer) = create_framework(
            &router,
            &json!({"FrameworkName": second, "FrameworkControls": requested.clone()}),
        )
        .await;

        if refused {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "AlreadyExistsException"),
                "case {case:?}: expected 400 AlreadyExistsException, got {status} {answer:?}"
            );
            assert_eq!(
                text(&answer, "Message"),
                already_exists_message(second),
                "case {case:?}: expected AWS's conflict sentences, got {answer:?}"
            );
            // Nothing was stored under the name the refused create asked for.
            let (status, missing) = describe_framework(&router, second).await;
            assert_eq!(
                (
                    status,
                    error_code(&missing).as_str(),
                    text(&missing, "Message").as_str()
                ),
                (
                    400,
                    "ResourceNotFoundException",
                    not_found_message(second).as_str()
                ),
                "case {case:?}: a refused create must store nothing, got {status} {missing:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected a differing control set to be accepted, got {status} \
                 {answer:?}"
            );
            let (status, read) = describe_framework(&router, second).await;
            assert_eq!(
                (status, read.get("FrameworkControls")),
                (200, Some(&requested)),
                "case {case:?}: expected the stored controls back, got {status} {read:?}"
            );
        }
    }
}

/// The name a duplicate create was refused under is still free: the same name,
/// created again with a control scope that differs, is accepted and reads back.
#[tokio::test]
async fn the_refused_name_is_free_for_a_create_whose_scope_differs() {
    let router = router();
    let held = json!([{
        "ControlName": "BACKUP_RESOURCES_PROTECTED_BY_BACKUP_PLAN",
        "ControlScope": {"ComplianceResourceTypes": ["EBS"]},
    }]);
    let (status, created) = create_framework(
        &router,
        &json!({"FrameworkName": "HeldFramework", "FrameworkControls": held.clone()}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateFramework 200, got {status} {created:?}"
    );

    let name = "RetriedFramework";
    let (status, refused) =
        create_framework(&router, &json!({"FrameworkName": name, "FrameworkControls": held})).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "AlreadyExistsException"),
        "case \"the duplicate create\": expected 400 AlreadyExistsException, got {status} \
         {refused:?}"
    );

    let widened = json!([{
        "ControlName": "BACKUP_RESOURCES_PROTECTED_BY_BACKUP_PLAN",
        "ControlScope": {"ComplianceResourceTypes": ["EBS", "RDS"]},
    }]);
    let (status, accepted) = create_framework(
        &router,
        &json!({"FrameworkName": name, "FrameworkControls": widened.clone()}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the same name with a wider scope\": expected 200, got {status} {accepted:?}"
    );
    let (status, read) = describe_framework(&router, name).await;
    assert_eq!(
        (status, read.get("FrameworkControls")),
        (200, Some(&widened)),
        "case \"the same name with a wider scope\": expected the stored controls back, got \
         {status} {read:?}"
    );
}
