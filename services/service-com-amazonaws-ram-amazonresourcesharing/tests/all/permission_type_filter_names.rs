// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the names the `permissionType` filter of a permission
//! listing admits, and the overlay model that declares them.
//!
//! The rule the rows below pin: the filter admits every name its own documentation gives
//! the two managed-permission populations — "`AWS` – returns only Amazon Web Services
//! managed permissions", "`LOCAL` – returns only customer managed permissions", "`ALL` –
//! returns both" (`ListPermissions$permissionType`) — beside the names the filter's own
//! type declares (`ALL`, `AWS_MANAGED`, `CUSTOMER_MANAGED`), each selecting the population
//! it names; a value outside that set is refused with the modelled input error stating the
//! whole set.
//!
//! So the rows vary along what the rule generalises over: every admitted name, and no name
//! at all, against both populations the store holds; and the refused values span a name
//! that is one of the admitted ones in the wrong case, one that is neither spelling, and
//! the empty string.
//!
//! The set the request walk is held to comes from the overlay model
//! `smithy-model/local-additions.json` (see `smithy-model/LOCAL-ADDITIONS.md`), which
//! restates one published structure. The first test below pins that restatement against
//! the snapshot, declaration for declaration, so an overlay that drops a member, a bound
//! or a value fails here rather than silently changing the wire; the last two pin that the
//! constraints it restated are still enforced.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_ram_amazonresourcesharing::state::{
    aws_managed_permission_arn, invalid_permission_type_filter_message, AWS_MANAGED_PERMISSIONS,
    PERMISSION_TYPE_AWS_MANAGED, PERMISSION_TYPE_CUSTOMER_MANAGED, PERMISSION_TYPE_FILTER_ALL,
    PERMISSION_TYPE_FILTER_AWS, PERMISSION_TYPE_FILTER_LOCAL, PERMISSION_TYPE_FILTER_NAMES,
};
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// This service's model snapshot, as it ships beside this crate.
const SNAPSHOT_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-ram-amazonresourcesharing.json"
);

/// The overlay model the permission listing's input is declared from.
const OVERLAY_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
);

/// The member the overlay declares differently from the snapshot, and the shape the
/// snapshot has it target.
const FILTER_MEMBER: &str = "permissionType";
const FILTER_SHAPE: &str = "com.amazonaws.ram#PermissionTypeFilter";
/// The shape the overlay has it target instead, so the value check is the service's.
const UNCONSTRAINED_SHAPE: &str = "com.amazonaws.ram#String";

/// The names the filter admits that the snapshot's own type does not declare: the two
/// the member's documentation gives the populations.
const DOCUMENTED_NAMES: [&str; 2] = [PERMISSION_TYPE_FILTER_AWS, PERMISSION_TYPE_FILTER_LOCAL];

/// One model file, parsed.
fn model(path: &str) -> Value {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|why| panic!("case {path:?}: the model ships beside this crate: {why}"));
    serde_json::from_str(&text).unwrap_or_else(|why| panic!("case {path:?}: the model is JSON: {why}"))
}

/// `value` with every documentation trait removed, at any depth — and with a trait set
/// left empty by that removal removed too: the published prose stays in the snapshot, so
/// the overlay is compared on what the walk reads.
fn without_docs(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| key.as_str() != "smithy.api#documentation")
                .map(|(key, nested)| (key.clone(), without_docs(nested)))
                .filter(|(key, nested)| {
                    key.as_str() != "traits" || nested.as_object().is_none_or(|set| !set.is_empty())
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_docs).collect()),
        other => other.clone(),
    }
}

/// The `enumValue` of every member of an enum shape, sorted.
fn enum_values(case: &str, shape: &Value) -> Vec<String> {
    let mut values: Vec<String> = shape["members"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected an enum with members, got {shape:?}"))
        .values()
        .map(|member| {
            member["traits"]["smithy.api#enumValue"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an enum member carries no enumValue"))
                .to_string()
        })
        .collect();
    values.sort();
    values
}

#[tokio::test]
async fn the_overlay_restates_the_snapshot_and_leaves_only_the_filter_to_the_service() {
    let snapshot = model(SNAPSHOT_PATH);
    let overlay = model(OVERLAY_PATH);

    let shapes = overlay["shapes"]
        .as_object()
        .expect("the overlay declares shapes");
    assert!(
        !shapes.is_empty(),
        "case overlay: expected the overlay to declare the shapes the input reaches"
    );

    // Every shape the overlay carries is the snapshot's own declaration, member for
    // member and constraint for constraint — the restated request included, bar the one
    // member whose check is the service's.
    for (id, declared) in shapes {
        let published = &snapshot["shapes"][id];
        assert!(
            !published.is_null(),
            "case {id:?}: the overlay restates a shape the snapshot declares, and this one is \
             absent from the snapshot"
        );
        let mut expected = without_docs(published);
        if let Some(member) = expected
            .get_mut("members")
            .and_then(Value::as_object_mut)
            .and_then(|members| members.get_mut(FILTER_MEMBER))
        {
            assert_eq!(
                member["target"],
                Value::String(FILTER_SHAPE.to_string()),
                "case {id:?}: the snapshot has {FILTER_MEMBER} target the filter's own type"
            );
            member["target"] = Value::String(UNCONSTRAINED_SHAPE.to_string());
        }
        assert_eq!(
            without_docs(declared),
            expected,
            "case {id:?}: the overlay must restate the snapshot's declaration exactly, bar the \
             one member the service checks itself"
        );
    }

    // The names the handler admits are the ones the snapshot's filter type declares plus
    // the ones that member's documentation names, and nothing else.
    let mut expected: BTreeSet<String> = enum_values(FILTER_SHAPE, &snapshot["shapes"][FILTER_SHAPE])
        .into_iter()
        .collect();
    expected.extend(DOCUMENTED_NAMES.iter().map(|name| (*name).to_string()));
    let admitted: BTreeSet<String> = PERMISSION_TYPE_FILTER_NAMES
        .iter()
        .map(|name| (*name).to_string())
        .collect();
    assert_eq!(
        admitted, expected,
        "case {FILTER_SHAPE:?}: the catalogue this crate filters against is the published value \
         set plus the documented names"
    );
}

async fn list_permissions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listpermissions", Some(body)).await
}

/// Mint a customer managed permission in the calling account and answer its ARN.
async fn mint(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, minted) = call(
        router,
        "POST",
        "/createpermission",
        Some(&json!({
            "name": name,
            "resourceType": "codebuild:Project",
            "policyTemplate": json!({"Effect": "ALLOW", "Action": ["codebuild:BatchGetProjects"]})
                .to_string(),
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: minting the permission expected 200, got {status} with {minted:?}"
    );
    format!("arn:aws:ram:{REGION}:{ACCOUNT}:permission/{name}")
}

/// The `(arn, permissionType)` pairs a listing reported.
fn listed(case: &str, body: &Value) -> Vec<(String, String)> {
    body.get("permissions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: response carried no permissions, got {body:?}"))
        .iter()
        .map(|permission| {
            let member = |name: &str| {
                permission
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a {name} member, got {permission:?}")
                    })
                    .to_string()
            };
            (member("arn"), member("permissionType"))
        })
        .collect()
}

/// The values a refusal states its enum value set over.
fn stated_set(case: &str, message: &str) -> Vec<String> {
    let (_, tail) = message
        .split_once("enum value set: [")
        .unwrap_or_else(|| panic!("case {case:?}: the refusal states no enum value set: {message}"));
    let (set, _) = tail
        .split_once(']')
        .unwrap_or_else(|| panic!("case {case:?}: the stated set is unterminated: {message}"));
    let mut values: Vec<String> = set.split(", ").map(str::to_string).collect();
    values.sort();
    values
}

#[tokio::test]
async fn every_admitted_filter_name_selects_the_population_it_names() {
    let router = emulator();
    let own = mint(&router, "the filter names", "FilterNameProbe").await;
    let published = aws_managed_permission_arn(AWS_MANAGED_PERMISSIONS[0].name);

    // One row per name the filter admits, plus the read that names none: the three the
    // filter's type declares and the two more its documentation gives, each selecting the
    // population it names.
    for (case, filter, keeps_library, keeps_own) in [
        ("no filter at all", None, true, true),
        ("ALL", Some(PERMISSION_TYPE_FILTER_ALL), true, true),
        ("AWS_MANAGED", Some(PERMISSION_TYPE_AWS_MANAGED), true, false),
        ("AWS, the documented name", Some(PERMISSION_TYPE_FILTER_AWS), true, false),
        (
            "CUSTOMER_MANAGED",
            Some(PERMISSION_TYPE_CUSTOMER_MANAGED),
            false,
            true,
        ),
        (
            "LOCAL, the documented name",
            Some(PERMISSION_TYPE_FILTER_LOCAL),
            false,
            true,
        ),
    ] {
        let mut request = json!({"maxResults": 500});
        if let Some(value) = filter {
            request["permissionType"] = json!(value);
        }
        let (status, body) = list_permissions(&router, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body:?}"
        );
        let reported = listed(case, &body);
        for (probe, expected) in [(&own, keeps_own), (&published, keeps_library)] {
            let carried = reported.iter().any(|(arn, _)| arn == probe);
            assert_eq!(
                carried, expected,
                "case {case:?}: expected {probe} to be reported: {expected}, got {carried}"
            );
        }
        // And the rule holds over the whole page: a filter naming one population reports
        // nothing of the other.
        if let Some(wanted) = filter.filter(|value| *value != PERMISSION_TYPE_FILTER_ALL) {
            let expected_type = match wanted {
                PERMISSION_TYPE_FILTER_AWS => PERMISSION_TYPE_AWS_MANAGED,
                PERMISSION_TYPE_FILTER_LOCAL => PERMISSION_TYPE_CUSTOMER_MANAGED,
                declared => declared,
            };
            for (arn, permission_type) in &reported {
                assert_eq!(
                    permission_type, expected_type,
                    "case {case:?}: {arn} is of the wrong population for this filter"
                );
            }
        }
    }

    // A value outside the set is refused in the service's own words, naming the value and
    // the values the filter's own type declares: the names are matched as written, so one
    // of them in another case is not one of them.
    for value in ["local", "Aws", "AWS-MANAGED", "CUSTOMER", ""] {
        let case = format!("permissionType {value:?}");
        let (status, refused) =
            list_permissions(&router, &json!({"permissionType": value})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "InvalidParameterException",
            "case {case:?}: expected the modelled input error, got {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            invalid_permission_type_filter_message(value),
            "case {case:?}: the refusal names the value and the declared values, got {refused:?}"
        );
        // The sentence is the service's own, not the request walk's constraint clause.
        assert!(
            !error_message(&refused).contains("enum value set"),
            "case {case:?}: expected the service's own sentence, got {refused:?}"
        );
    }
}

#[tokio::test]
async fn the_requests_other_published_constraints_are_still_enforced() {
    let router = emulator();

    // The overlay restates the rest of the request from the snapshot, so every other
    // constraint the published shape carries is still the one in force: the page-size
    // range, and the owner and status value sets. The rows take each published bound and
    // one past it, and each value set's own values beside one outside it.
    for (case, request, expected_status, expected_set) in [
        (
            "maxResults at its published minimum",
            json!({"maxResults": 1}),
            200,
            None,
        ),
        (
            "maxResults at its published maximum",
            json!({"maxResults": 500}),
            200,
            None,
        ),
        ("maxResults below it", json!({"maxResults": 0}), 400, None),
        ("maxResults past it", json!({"maxResults": 501}), 400, None),
        (
            "a modelled resourceOwner",
            json!({"resourceOwner": "SELF"}),
            200,
            None,
        ),
        (
            "a resourceOwner outside the set",
            json!({"resourceOwner": "self"}),
            400,
            Some("com.amazonaws.ram#ResourceOwner"),
        ),
        (
            "a modelled permissionStatus",
            json!({"permissionStatus": "ATTACHABLE"}),
            200,
            None,
        ),
        (
            "a permissionStatus outside the set",
            json!({"permissionStatus": "attachable"}),
            400,
            Some("com.amazonaws.ram#PermissionStatus"),
        ),
    ] {
        let (status, body) = list_permissions(&router, &request).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {body:?}"
        );
        if let Some(shape) = expected_set {
            // The set the refusal must state is the one the SNAPSHOT declares for that
            // member's type: the overlay restated it unchanged.
            let expected = enum_values(shape, &model(SNAPSHOT_PATH)["shapes"][shape]);
            assert_eq!(
                stated_set(case, &error_message(&body)),
                expected,
                "case {case:?}: the refusal states the published value set, got {body:?}"
            );
        }
    }
}
