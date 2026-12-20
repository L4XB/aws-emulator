// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the owner every managed-permission projection reports.
//!
//! The rule the rows below pin: every projection of a managed permission reports
//! `resourceOwner`, valued `SELF` when the account that owns the permission is the
//! calling account and `OTHER-ACCOUNTS` when another account owns it and shares it in
//! (`ResourceSharePermissionSummary$resourceOwner` and
//! `ResourceSharePermissionDetail$resourceOwner`, from
//! `smithy_query(query="shape",shape="ResourceSharePermissionSummary")`). The owner of
//! a permission is the account its ARN names, which is the same source the
//! `resourceOwner` FILTER of a permission read selects on, so a filtered read never
//! reports a permission under an owner it was not asked for.
//!
//! So the rows vary along what the rule generalises over: the OPERATION — every one
//! that projects a permission summary (`CreatePermission`, `ListPermissions`,
//! `ListPermissionVersions`, `ListResourceSharePermissions`) and every one that
//! projects a permission detail (`GetPermission`, `CreatePermissionVersion`) — crossed
//! with the OWNING ACCOUNT: a customer managed permission this account created, the
//! library Amazon Web Services publishes (whose ARN names no account of a caller's) and
//! a customer managed permission another account owns.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_ram_amazonresourcesharing::state::{
    aws_managed_permission_arn, PermissionRecord, PermissionVersionRecord, AWS_MANAGED_PERMISSIONS,
    FIRST_PERMISSION_VERSION, PERMISSION_FEATURE_SET_STANDARD, PERMISSION_STATUS_ATTACHABLE,
    PERMISSION_TYPE_CUSTOMER_MANAGED, RESOURCE_OWNER_OTHER_ACCOUNTS, RESOURCE_OWNER_SELF,
};
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// An account other than the one every request below is signed for, so a row can carry
/// a permission owned elsewhere.
const FOREIGN_ACCOUNT: &str = "111122223333";

/// The resource type the share-scoped row attaches a permission of, and a resource of
/// it: `ListResourceTypes` publishes the type, so a share of one is governed by the
/// permission the AWS managed catalog publishes as its default until a permission
/// attached by name stands in for it.
const COMPONENT_TYPE: &str = "imagebuilder:Component";
const COMPONENT_ACTION: &str = "imagebuilder:GetComponent";

/// The member under test.
const OWNER_MEMBER: &str = "resourceOwner";

async fn create_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermission", Some(body)).await
}

async fn create_permission_version(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermissionversion", Some(body)).await
}

async fn list_permissions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listpermissions", Some(body)).await
}

async fn list_permission_versions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listpermissionversions", Some(body)).await
}

async fn list_share_permissions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listresourcesharepermissions", Some(body)).await
}

async fn get_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/getpermission", Some(body)).await
}

async fn attach_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(
        router,
        "POST",
        "/associateresourcesharepermission",
        Some(body),
    )
    .await
}

/// A call that must answer 200, with the body it answered.
fn ok(case: &str, (status, body): (u16, Value)) -> Value {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {body:?}"
    );
    body
}

/// A policy template allowing `action`, as every permission write takes one.
fn policy_template(action: &str) -> String {
    json!({"Effect": "ALLOW", "Action": [action]}).to_string()
}

/// The permissions a response projected: the `permissions` list of a read, or the
/// single `permission` a create or a detail read reported.
fn projected(case: &str, body: &Value) -> Vec<Value> {
    if let Some(list) = body.get("permissions").and_then(Value::as_array) {
        return list.clone();
    }
    body.get("permission")
        .cloned()
        .map(|permission| vec![permission])
        .unwrap_or_else(|| panic!("case {case:?}: response projected no permission, got {body:?}"))
}

/// The ARN of a projected permission.
fn arn_of_permission(case: &str, permission: &Value) -> String {
    permission
        .get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: a projection carried no arn, got {permission:?}"))
        .to_string()
}

/// The account field of an ARN: the fifth colon-separated field.
fn account_of(case: &str, arn: &str) -> String {
    arn.split(':')
        .nth(4)
        .unwrap_or_else(|| panic!("case {case:?}: {arn:?} is not an ARN"))
        .to_string()
}

/// The owner a projection of the permission `arn` names must report, worked out from
/// the ARN rather than from the handler: the calling account owns it, or somebody else
/// does.
fn expected_owner(case: &str, arn: &str) -> &'static str {
    if account_of(case, arn) == ACCOUNT {
        RESOURCE_OWNER_SELF
    } else {
        RESOURCE_OWNER_OTHER_ACCOUNTS
    }
}

/// Assert every permission `body` projects reports the owner of the account its ARN
/// names, and answer the `(arn, owner)` pairs it reported.
fn assert_owners(case: &str, body: &Value) -> Vec<(String, String)> {
    let projections = projected(case, body);
    assert!(
        !projections.is_empty(),
        "case {case:?}: expected at least one projected permission, got {body:?}"
    );
    projections
        .iter()
        .map(|permission| {
            let arn = arn_of_permission(case, permission);
            let reported = permission
                .get(OWNER_MEMBER)
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: {arn} was projected with no {OWNER_MEMBER} member, got \
                         {permission:?}"
                    )
                });
            assert_eq!(
                reported,
                expected_owner(case, &arn),
                "case {case:?}: expected {OWNER_MEMBER} {:?} for {arn}, got {reported:?}",
                expected_owner(case, &arn)
            );
            (arn, reported.to_string())
        })
        .collect()
}

/// Mint a customer managed permission in the calling account and answer its ARN.
async fn mint(router: &MultiServiceRouter, case: &str, name: &str, resource_type: &str) -> String {
    let minted = ok(
        case,
        create_permission(
            router,
            &json!({
                "name": name,
                "resourceType": resource_type,
                "policyTemplate": policy_template(COMPONENT_ACTION),
            }),
        )
        .await,
    );
    arn_of_permission(case, &projected(case, &minted)[0])
}

/// A customer managed permission another account owns and shares in, written straight
/// into the store: no operation of this service mints one, because every create mints a
/// permission in the calling account, and the second value the owner enum admits is
/// exactly the permission a read of this store must report under it.
fn store_foreign_permission(engine: &engine::InMemoryEngine, name: &str) -> String {
    // The ARN form a customer managed permission carries, with another account in its
    // account field (`arn:<partition>:ram:<region>:<account>:permission/<name>`).
    let arn = format!("arn:aws:ram:{REGION}:{FOREIGN_ACCOUNT}:permission/{name}");
    let state = store(engine);
    let mut locked = state.lock();
    locked.permissions.insert(
        arn.clone(),
        PermissionRecord {
            arn: arn.clone(),
            name: name.to_string(),
            resource_type: COMPONENT_TYPE.to_string(),
            permission_type: PERMISSION_TYPE_CUSTOMER_MANAGED.to_string(),
            feature_set: PERMISSION_FEATURE_SET_STANDARD.to_string(),
            default_version: FIRST_PERMISSION_VERSION,
            versions: BTreeMap::from([(
                FIRST_PERMISSION_VERSION,
                PermissionVersionRecord {
                    version: FIRST_PERMISSION_VERSION,
                    policy_template: policy_template(COMPONENT_ACTION),
                    status: PERMISSION_STATUS_ATTACHABLE.to_string(),
                    ..PermissionVersionRecord::default()
                },
            )]),
            ..PermissionRecord::default()
        },
    );
    arn
}

#[tokio::test]
async fn every_permission_projection_reports_the_account_that_owns_the_permission() {
    let (router, engine) = emulator_with_engine();

    // The three populations the rows span: one permission this account created, one the
    // library Amazon Web Services publishes, and one another account owns.
    let own = mint(&router, "CreatePermission", "OwnershipProbe", COMPONENT_TYPE).await;
    let published = aws_managed_permission_arn(AWS_MANAGED_PERMISSIONS[0].name);
    let foreign = store_foreign_permission(&engine, "SharedInProbe");

    // A share of a subnet, so the share-scoped read projects the permission the catalog
    // publishes as that type's default, with the created permission attached beside it:
    // one read over permissions of both owners.
    let share = create_ok(
        &router,
        "a share to read the permissions of",
        &json!({"name": "ownership-probe-share", "resourceArns": [LOCAL_RESOURCE]}),
    )
    .await;
    let share_arn = arn_of("a share to read the permissions of", &share);
    ok(
        "attach the created permission to the share",
        attach_permission(
            &router,
            &json!({"resourceShareArn": share_arn, "permissionArn": own.clone()}),
        )
        .await,
    );

    // One row per operation that projects a permission, each covering the owners it can
    // reach: a create reports what it minted, the unfiltered list reports all three
    // populations, each filtered list reports one of them, a version list and a detail
    // read report the permission they name.
    let rows: Vec<(&str, Value)> = vec![
        (
            "CreatePermission reports the permission it minted",
            ok(
                "CreatePermission reports the permission it minted",
                create_permission(
                    &router,
                    &json!({
                        "name": "OwnershipProbeTwo",
                        "resourceType": COMPONENT_TYPE,
                        "policyTemplate": policy_template(COMPONENT_ACTION),
                    }),
                )
                .await,
            ),
        ),
        (
            "ListPermissions over the whole store",
            ok(
                "ListPermissions over the whole store",
                list_permissions(&router, &json!({"maxResults": 500})).await,
            ),
        ),
        (
            "ListPermissions filtered to the customer managed permissions",
            ok(
                "ListPermissions filtered to the customer managed permissions",
                list_permissions(&router, &json!({"permissionType": "CUSTOMER_MANAGED"})).await,
            ),
        ),
        (
            "ListPermissions filtered to the AWS managed library",
            ok(
                "ListPermissions filtered to the AWS managed library",
                list_permissions(&router, &json!({"permissionType": "AWS_MANAGED"})).await,
            ),
        ),
        (
            "ListPermissionVersions of the created permission",
            ok(
                "ListPermissionVersions of the created permission",
                list_permission_versions(&router, &json!({"permissionArn": own.clone()})).await,
            ),
        ),
        (
            "ListPermissionVersions of a published permission",
            ok(
                "ListPermissionVersions of a published permission",
                list_permission_versions(&router, &json!({"permissionArn": published.clone()}))
                    .await,
            ),
        ),
        (
            "ListPermissionVersions of a permission owned elsewhere",
            ok(
                "ListPermissionVersions of a permission owned elsewhere",
                list_permission_versions(&router, &json!({"permissionArn": foreign.clone()})).await,
            ),
        ),
        (
            "ListResourceSharePermissions of a share",
            ok(
                "ListResourceSharePermissions of a share",
                list_share_permissions(&router, &json!({"resourceShareArn": share_arn})).await,
            ),
        ),
        (
            "GetPermission of the created permission",
            ok(
                "GetPermission of the created permission",
                get_permission(&router, &json!({"permissionArn": own.clone()})).await,
            ),
        ),
        (
            "GetPermission of a published permission",
            ok(
                "GetPermission of a published permission",
                get_permission(&router, &json!({"permissionArn": published.clone()})).await,
            ),
        ),
        (
            "GetPermission of a permission owned elsewhere",
            ok(
                "GetPermission of a permission owned elsewhere",
                get_permission(&router, &json!({"permissionArn": foreign.clone()})).await,
            ),
        ),
        (
            "CreatePermissionVersion of the created permission",
            ok(
                "CreatePermissionVersion of the created permission",
                create_permission_version(
                    &router,
                    &json!({
                        "permissionArn": own.clone(),
                        "policyTemplate": policy_template("imagebuilder:ListComponents"),
                    }),
                )
                .await,
            ),
        ),
    ];

    // Every row's projections carry the owner of the account their ARN names, and the
    // three populations are all covered by the rows taken together.
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for (case, body) in rows {
        for (arn, owner) in assert_owners(case, &body) {
            seen.insert(arn, owner);
        }
    }
    for (probe, expected) in [
        (&own, RESOURCE_OWNER_SELF),
        (&published, RESOURCE_OWNER_OTHER_ACCOUNTS),
        (&foreign, RESOURCE_OWNER_OTHER_ACCOUNTS),
    ] {
        assert_eq!(
            seen.get(probe).map(String::as_str),
            Some(expected),
            "case {probe:?}: expected the rows to report {OWNER_MEMBER} {expected}, got {:?}",
            seen.get(probe)
        );
    }
}

#[tokio::test]
async fn a_filtered_read_reports_every_permission_under_the_owner_it_asked_for() {
    let (router, engine) = emulator_with_engine();

    let own = mint(&router, "the owner filter", "FilterProbe", COMPONENT_TYPE).await;
    let foreign = store_foreign_permission(&engine, "FilterSharedInProbe");
    let published = aws_managed_permission_arn(AWS_MANAGED_PERMISSIONS[0].name);

    // One row per value the owner enum admits, plus the read that names none: the value
    // a summary REPORTS and the value the filter SELECTS on are the one ownership, so a
    // filtered page carries only permissions reporting the owner it asked for.
    for (case, request, expected) in [
        (
            "resourceOwner SELF keeps the permissions this account owns",
            json!({"resourceOwner": RESOURCE_OWNER_SELF, "maxResults": 500}),
            Some(RESOURCE_OWNER_SELF),
        ),
        (
            "resourceOwner OTHER-ACCOUNTS keeps the permissions shared in",
            json!({"resourceOwner": RESOURCE_OWNER_OTHER_ACCOUNTS, "maxResults": 500}),
            Some(RESOURCE_OWNER_OTHER_ACCOUNTS),
        ),
        (
            "no owner named keeps both populations",
            json!({"maxResults": 500}),
            None,
        ),
    ] {
        let listed = assert_owners(case, &ok(case, list_permissions(&router, &request).await));
        if let Some(expected) = expected {
            for (arn, owner) in &listed {
                assert_eq!(
                    owner, expected,
                    "case {case:?}: {arn} was reported under {owner}, not the {expected} the \
                     filter asked for"
                );
            }
        }
        // And the probes land on the side of the filter their ARNs put them on.
        for probe in [&own, &foreign, &published] {
            let reported = listed.iter().any(|(arn, _)| arn == probe);
            let wanted = expected.is_none_or(|owner| owner == expected_owner(case, probe));
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected {probe} to be reported: {wanted}, got {reported}"
            );
        }
    }
}
