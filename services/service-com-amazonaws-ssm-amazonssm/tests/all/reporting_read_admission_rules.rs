// SPDX-License-Identifier: CC0-1.0

//! What the REPORTING reads of this service admit, and what they refuse.
//!
//! The rules under test:
//!
//! 1. **A filter that states no key narrows nothing.** A maintenance-window filter's `Key` is
//!    an optional member, so a filter stating none names no property to narrow by — which is no
//!    constraint on the result rather than a key outside the documented set, while a key the
//!    read does not narrow by is still refused.
//! 2. **A sub-type schema read names a parent type.** A sub-type schema hangs under a type
//!    Systems Manager publishes, so a name of the caller's own namespace is the parent of no
//!    schema that could ever exist.
//! 3. **A deregister names a baseline this endpoint holds.** The call acts ON a baseline, so a
//!    reference no baseline stands behind names no pairing to take away.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — so every read follows the writes that seeded it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// `CreateMaintenanceWindow`, answering the `WindowId` it minted.
async fn window(router: &MultiServiceRouter, name: &str) -> String {
    let (status, response) = call(
        router,
        "CreateMaintenanceWindow",
        &json!({
            "Name": name,
            "Schedule": "cron(0 16 ? * TUE *)",
            "Duration": 2,
            "Cutoff": 1,
            "AllowUnassociatedTargets": false,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the window every row reads must be created, got {status} {response}"
    );
    response["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create reports a WindowId, got {response}"))
        .to_string()
}

/// RULE 1: a filter that states no key places no constraint on the result, at a describe of the
/// account's windows and at a describe of one window's targets alike — while a key the read
/// does not narrow by is refused, naming it.
///
/// The rows differ along the form the keyless filter takes (a filter stating nothing at all, and
/// one stating values under no key), how many of them the request carries, and the read they are
/// carried to.
#[tokio::test]
async fn a_filter_that_states_no_key_narrows_nothing() {
    let router = router();
    let window_id = window(&router, "keyless-filter-window").await;
    let (status, registered) = call(
        &router,
        "RegisterTargetWithMaintenanceWindow",
        &json!({
            "WindowId": window_id,
            "ResourceType": "INSTANCE",
            "OwnerInformation": "platform",
            "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the target the rows read must be registered, got {status} {registered}"
    );
    let target_id = registered["WindowTargetId"]
        .as_str()
        .unwrap_or_else(|| panic!("a register reports a WindowTargetId, got {registered}"))
        .to_string();

    // (case, the filters the request carries)
    let rows: Vec<(&str, Value)> = vec![
        ("no filters at all", json!([])),
        ("one filter stating nothing", json!([{}])),
        (
            "one filter stating values under no key",
            json!([{ "Values": ["anything"] }]),
        ),
        (
            "the most filters the member admits, none of them stating a key",
            json!([{}, {}, {}, {}, {}]),
        ),
    ];

    for (case, filters) in rows {
        let (status, listed) = call(
            &router,
            "DescribeMaintenanceWindows",
            &json!({ "Filters": filters }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the window listing is served, got {status} {listed}"
        );
        let reported: Vec<String> = listed["WindowIdentities"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .filter_map(|identity| identity["WindowId"].as_str().map(str::to_string))
            .collect();
        assert!(
            reported.contains(&window_id),
            "case {case:?}: a filter stating no key narrows nothing, so the window is \
             reported, got {reported:?}"
        );

        let (status, targets) = call(
            &router,
            "DescribeMaintenanceWindowTargets",
            &json!({ "WindowId": window_id, "Filters": filters }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the target describe is served, got {status} {targets}"
        );
        let reported: Vec<String> = targets["Targets"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .filter_map(|target| target["WindowTargetId"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            reported,
            vec![target_id.clone()],
            "case {case:?}: the window's target is reported, got {reported:?}"
        );
    }

    // The other side of the rule: a key the read does not narrow by names no property of a
    // window, and is refused naming it.
    let (status, response) = call(
        &router,
        "DescribeMaintenanceWindows",
        &json!({ "Filters": [{ "Key": "NotAKey", "Values": ["anything"] }] }),
    )
    .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, "ValidationException"),
        "a key the listing does not narrow by is refused, got {status} {response}"
    );
    assert!(
        error_message(&response).contains("NotAKey"),
        "the refusal names the key the request submitted, got {response}"
    );
}

/// RULE 2: a sub-type schema read names a PARENT type — one Systems Manager publishes — so a
/// name of the caller's own namespace is refused, whatever its spelling, while the same name
/// without `SubType` is served.
///
/// The rows differ along the namespace the type name is in, its length, and whether the read
/// asks for the sub-type schema at all.
#[tokio::test]
async fn a_sub_type_schema_read_names_a_parent_type() {
    let router = router();
    let longest_custom = format!("Custom:{}", "Q".repeat(93));

    // (case, the type name, whether the read asks for the sub-type schema, whether it is
    // served)
    let rows: Vec<(&str, String, bool, bool)> = vec![
        (
            "a custom name at the upper bound, as a sub-type read",
            longest_custom.clone(),
            true,
            false,
        ),
        (
            "a custom name at the lower bound, as a sub-type read",
            "Custom:abc".to_string(),
            true,
            false,
        ),
        (
            "a published parent type, as a sub-type read",
            "AWS:ComplianceItem".to_string(),
            true,
            true,
        ),
        (
            "another published type, as a sub-type read",
            "AWS:Application".to_string(),
            true,
            true,
        ),
        (
            "the same custom name, with no sub-type asked for",
            longest_custom,
            false,
            true,
        ),
    ];

    for (case, type_name, sub_type, served) in rows {
        let (status, response) = call(
            &router,
            "GetInventorySchema",
            &json!({ "TypeName": type_name, "SubType": sub_type }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the read is served, got {status} {response}"
            );
        } else {
            let expected = format!(
                "Invalid typeName specified: {type_name}. In order to get sub inventory type \
                 schema, the specified typeName has to be a valid parent type, for example, \
                 AWS:ComplianceItem."
            );
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (
                    400,
                    "InvalidTypeNameException".to_string(),
                    expected.clone()
                ),
                "case {case:?}: expected 400 {expected:?}, got {status} {response}"
            );
            assert!(
                response["Schemas"].is_null(),
                "case {case:?}: a refusal reports no schema, got {response}"
            );
        }
    }
}

/// RULE 3: a deregister acts ON a baseline, so a `BaselineId` this endpoint holds no baseline
/// under is refused — the pairing it named is not one that could be taken away — while a
/// baseline it does hold is served, whether or not the group was registered with it.
///
/// The rows differ along the form the reference takes and whether a baseline stands behind it.
#[tokio::test]
async fn a_deregister_names_a_baseline_this_endpoint_holds() {
    let router = router();
    let (status, created) = call(
        &router,
        "CreatePatchBaseline",
        &json!({
            "Name": "Deregister.Held",
            "OperatingSystem": "WINDOWS",
            "ApprovedPatches": ["KB2042456"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the baseline the rows name must be created, got {status} {created}"
    );
    let held = created["BaselineId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create reports a BaselineId, got {created}"))
        .to_string();

    // (case, the reference the deregister names, whether it is served)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "an id of the published form nothing is held under",
            "pb-0123456789abcdef0".to_string(),
            false,
        ),
        (
            "the ARN of an id nothing is held under",
            format!(
                "arn:aws:ssm:us-west-2:{}:patchbaseline/pb-0123456789abcdef0",
                engine::emulator_account_id()
            ),
            false,
        ),
        ("the id of a baseline this endpoint holds", held.clone(), true),
        (
            "the ARN of that baseline",
            format!(
                "arn:aws:ssm:us-west-2:{}:patchbaseline/{held}",
                engine::emulator_account_id()
            ),
            true,
        ),
    ];

    for (case, reference, served) in rows {
        let (status, response) = call(
            &router,
            "DeregisterPatchBaselineForPatchGroup",
            &json!({ "BaselineId": reference, "PatchGroup": "a group" }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the deregister is served, got {status} {response}"
            );
            assert_eq!(
                response["PatchGroup"],
                json!("a group"),
                "case {case:?}: the deregister reports the group it was asked about, got \
                 {response}"
            );
        } else {
            let expected = "One or more request parameters are invalid. Invalid ARN.";
            assert_eq!(
                (status, error_code(&response), error_message(&response)),
                (
                    400,
                    "AccessDeniedException".to_string(),
                    expected.to_string()
                ),
                "case {case:?}: expected 400 {expected:?}, got {status} {response}"
            );
            assert!(
                response["BaselineId"].is_null(),
                "case {case:?}: a refusal reports no pairing, got {response}"
            );
        }
    }
}
