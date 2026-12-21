// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the TEMPLATE PARAMETERS of a customer managed permission:
//! what a permission declares, what a resource share binds, and what a preview renders.
//!
//! The rule the rows below pin, in one sentence: a template parameter declared on a
//! version of a managed permission is part of that version — every read of it reports the
//! declaration — the VALUES for it belong to the association between the permission and a
//! resource share, so every read of that association reports them, and a value set
//! supplied for a permission is judged against its declarations (the names must be exactly
//! the declared ones, no value may be empty, and a parameter declared `STRING` takes
//! exactly one value) before anything is stored or rendered.
//!
//! So the rows vary along what the rule generalises over:
//!
//! * WHICH type a parameter is declared as — every value
//!   `PermissionTemplateParameterType` admits — and whether the declaration carries a
//!   description; and WHICH version of a permission declares it, so a version's
//!   declarations are its own;
//! * WHERE a placeholder stands in the policy template and HOW MANY values are bound to
//!   it: a whole condition value, an element of a list, part of a longer string, and a
//!   condition KEY, each with one value and with several;
//! * WHICH rule a refused value set breaks — a declared name left out, a name never
//!   declared, an empty value, and a count other than one for a `STRING` — and WHICH
//!   operation it was supplied to: the preview, the share create and the attach;
//! * WHETHER a value set was supplied at all, across permissions declaring one, two and
//!   three parameters: a permission that declares parameters cannot be attached without
//!   one — by the share create, the attach or the replace — while one that declares none
//!   needs none;
//! * WHICH read reports the bound values — the share's own permission listing and the
//!   permission's association listing — and whether a replace changes what both report.

use serde_json::{json, Value};
use service_com_amazonaws_ram_amazonresourcesharing::ops::types::PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES;
use smithy_server_runtime::MultiServiceRouter;

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// A resource type a customer managed permission can be created for, used by every row
/// that is about something other than the resource type itself.
const RESOURCE_TYPE: &str = "codebuild:Project";

/// An action that resource type's service supports, so a template below is a policy the
/// permission may carry.
const ACTION: &str = "codebuild:BatchGetProjects";

/// A resource of [`RESOURCE_TYPE`], so a share that needs one shares one.
const PROJECT: &str = "arn:aws:codebuild:us-west-2:000000000000:project/shared";

async fn create_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermission", Some(body)).await
}

async fn create_permission_version(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/createpermissionversion", Some(body)).await
}

async fn get_permission(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/getpermission", Some(body)).await
}

async fn list_permission_versions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listpermissionversions", Some(body)).await
}

async fn list_share_permissions(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listresourcesharepermissions", Some(body)).await
}

async fn list_permission_associations(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/listpermissionassociations", Some(body)).await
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

/// A policy template allowing [`ACTION`] under `condition`.
fn template(condition: Value) -> Value {
    json!({"Effect": "ALLOW", "Action": [ACTION], "Condition": condition})
}

/// One declaration, as a request writes one.
fn declaration(name: &str, parameter_type: &str, description: Option<&str>) -> Value {
    match description {
        Some(description) => json!({
            "name": name, "type": parameter_type, "description": description,
        }),
        None => json!({"name": name, "type": parameter_type}),
    }
}

/// Mint a permission that must be created, and answer its ARN.
async fn mint(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    policy_template: &Value,
    declarations: &[Value],
) -> String {
    let mut body = json!({
        "name": name,
        "resourceType": RESOURCE_TYPE,
        "policyTemplate": policy_template.to_string(),
    });
    if !declarations.is_empty() {
        body["permissionTemplateParameters"] = Value::Array(declarations.to_vec());
    }
    let (status, created) = create_permission(router, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the permission to be created, got {status} with {created:?}"
    );
    created
        .get("permission")
        .and_then(|permission| permission.get("arn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the create reported no permission ARN: {created:?}"))
        .to_string()
}

/// The `(name, type, description)` triples a reported permission declares; an absent
/// member reads as the empty string, so "declared nothing there" is still a value a row
/// can state.
fn declared(permission: &Value) -> Vec<(String, String, String)> {
    permission
        .get("permissionTemplateParameters")
        .and_then(Value::as_array)
        .map(|parameters| {
            parameters
                .iter()
                .map(|parameter| {
                    (
                        member(parameter, "name"),
                        member(parameter, "type"),
                        member(parameter, "description"),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The values a reported permission's parameters are bound to, keyed by parameter name.
fn bound(permission: &Value) -> Vec<(String, Vec<String>)> {
    permission
        .get("permissionTemplateParameters")
        .and_then(Value::as_array)
        .map(|parameters| {
            parameters
                .iter()
                .filter_map(|parameter| {
                    let values = parameter.get("values")?.as_array()?;
                    Some((
                        member(parameter, "name"),
                        values
                            .iter()
                            .map(|value| value.as_str().unwrap_or_default().to_string())
                            .collect(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One string member of a reported structure, or the empty string when it carries none.
fn member(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The policy document a `GetPermission` answer reported, parsed.
fn reported_policy(case: &str, body: &Value) -> Value {
    let text = body
        .get("permission")
        .and_then(|permission| permission.get("permission"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the read reported no policy: {body:?}"));
    serde_json::from_str(text)
        .unwrap_or_else(|_| panic!("case {case:?}: the reported policy is not JSON: {text:?}"))
}

#[tokio::test]
async fn every_version_reports_the_template_parameters_it_was_declared_with() {
    let router = emulator();

    // One row per value `PermissionTemplateParameterType` admits
    // (`PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES`, the model's own value set), plus a
    // declaration that carries no description, so the round trip is pinned for each.
    let mut declarations: Vec<Value> = PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
        .iter()
        .enumerate()
        .map(|(position, parameter_type)| {
            declaration(
                &format!("p{position}"),
                parameter_type,
                Some(&format!("the {parameter_type} parameter")),
            )
        })
        .collect();
    declarations.push(declaration(
        "undescribed",
        PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES[0],
        None,
    ));
    let expected: Vec<(String, String, String)> = PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
        .iter()
        .enumerate()
        .map(|(position, parameter_type)| {
            (
                format!("p{position}"),
                (*parameter_type).to_string(),
                format!("the {parameter_type} parameter"),
            )
        })
        .chain([(
            "undescribed".to_string(),
            PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES[0].to_string(),
            String::new(),
        )])
        .collect();

    let case = "every declared type reads back";
    let arn = mint(
        &router,
        case,
        "EveryDeclaredType",
        &template(json!({"StringEquals": {"aws:PrincipalTag/p0": "@{p0}"}})),
        &declarations,
    )
    .await;

    let (status, read) = get_permission(&router, &json!({"permissionArn": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the read, got {status} with {read:?}"
    );
    let permission = read.get("permission").cloned().unwrap_or(Value::Null);
    assert_eq!(
        declared(&permission),
        expected,
        "case {case:?}: expected the declarations the create wrote, got {permission:?}"
    );

    // The per-version summaries report the same declarations: a version's declarations
    // are part of that version.
    let (status, versions) = list_permission_versions(&router, &json!({"permissionArn": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the version listing, got {status} with {versions:?}"
    );
    let listed = versions
        .get("permissions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected exactly one version, got {versions:?}"
    );
    assert_eq!(
        declared(&listed[0]),
        expected,
        "case {case:?}: the version summary must declare what the version declares, got {:?}",
        listed[0]
    );

    // A SECOND version declares its own set, and the first keeps the set it was written
    // with — the declarations belong to the version, not to the permission.
    let case = "a second version declares its own set";
    let second = vec![declaration("onlyhere", "STRING", Some("the second version's"))];
    let (status, written) = create_permission_version(
        &router,
        &json!({
            "permissionArn": arn,
            "policyTemplate": template(json!({"StringEquals": {"aws:PrincipalTag/only": "@{onlyhere}"}}))
                .to_string(),
            "permissionTemplateParameters": second,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the version to be written, got {status} with {written:?}"
    );
    let (_, read_second) = get_permission(
        &router,
        &json!({"permissionArn": arn, "permissionVersion": 2}),
    )
    .await;
    assert_eq!(
        declared(&read_second.get("permission").cloned().unwrap_or(Value::Null)),
        vec![(
            "onlyhere".to_string(),
            "STRING".to_string(),
            "the second version's".to_string()
        )],
        "case {case:?}: expected the second version's own declarations, got {read_second:?}"
    );
    let (_, read_first) = get_permission(
        &router,
        &json!({"permissionArn": arn, "permissionVersion": 1}),
    )
    .await;
    assert_eq!(
        declared(&read_first.get("permission").cloned().unwrap_or(Value::Null)),
        expected,
        "case {case:?}: the first version keeps its own declarations, got {read_first:?}"
    );

    // A permission that declares nothing is not a template: the member is absent rather
    // than an empty list.
    let case = "a permission that declares nothing";
    let plain = mint(
        &router,
        case,
        "DeclaresNothing",
        &json!({"Effect": "ALLOW", "Action": [ACTION]}),
        &[],
    )
    .await;
    let (_, read_plain) = get_permission(&router, &json!({"permissionArn": plain})).await;
    assert!(
        read_plain
            .get("permission")
            .and_then(|permission| permission.get("permissionTemplateParameters"))
            .is_none(),
        "case {case:?}: a permission declaring nothing reports no parameters, got {read_plain:?}"
    );
}

/// One rendering row: where a placeholder stands and what is bound to it.
struct RenderCase {
    case: &'static str,
    /// The parameters the permission declares, as `(name, type)`.
    declared: &'static [(&'static str, &'static str)],
    /// The condition the stored template carries.
    condition: fn() -> Value,
    /// The value set the preview supplies, as `(name, values)`.
    supplied: &'static [(&'static str, &'static [&'static str])],
    /// The condition the preview must report.
    expected: fn() -> Value,
}

#[tokio::test]
async fn a_preview_renders_the_placeholders_and_leaves_the_stored_template_alone() {
    let router = emulator();
    let cases: &[RenderCase] = &[
        RenderCase {
            case: "a whole condition value bound to one value renders that value",
            declared: &[("tier", "STRING")],
            condition: || json!({"StringEquals": {"aws:PrincipalTag/tier": "@{tier}"}}),
            supplied: &[("tier", &["gold"])],
            expected: || json!({"StringEquals": {"aws:PrincipalTag/tier": "gold"}}),
        },
        RenderCase {
            case: "a whole condition value bound to several renders the list",
            declared: &[("teams", "STRING_LIST")],
            condition: || json!({"StringEquals": {"aws:PrincipalTag/team": "@{teams}"}}),
            supplied: &[("teams", &["amber", "birch"])],
            expected: || json!({"StringEquals": {"aws:PrincipalTag/team": ["amber", "birch"]}}),
        },
        RenderCase {
            case: "a list element expands into the list it stands in",
            declared: &[("teams", "STRING_LIST")],
            condition: || json!({"StringEquals": {"aws:PrincipalTag/team": ["@{teams}"]}}),
            supplied: &[("teams", &["amber", "birch"])],
            expected: || json!({"StringEquals": {"aws:PrincipalTag/team": ["amber", "birch"]}}),
        },
        RenderCase {
            case: "a placeholder in the condition KEY is substituted",
            declared: &[("tagkey", "STRING"), ("teams", "STRING_LIST")],
            condition: || json!({"StringEquals": {"aws:PrincipalTag/@{tagkey}": ["@{teams}"]}}),
            supplied: &[("tagkey", &["unit"]), ("teams", &["amber", "birch"])],
            expected: || json!({"StringEquals": {"aws:PrincipalTag/unit": ["amber", "birch"]}}),
        },
        RenderCase {
            case: "a placeholder inside a longer value is substituted in place",
            declared: &[("suffix", "STRING")],
            condition: || json!({"StringLike": {"aws:PrincipalTag/scope": "team-@{suffix}-ro"}}),
            supplied: &[("suffix", &["platform"])],
            expected: || json!({"StringLike": {"aws:PrincipalTag/scope": "team-platform-ro"}}),
        },
        RenderCase {
            case: "two parameters of different types in one condition",
            declared: &[("squads", "STRING_LIST"), ("tier", "STRING")],
            condition: || {
                json!({"StringEquals": {
                    "aws:PrincipalTag/squad": "@{squads}",
                    "aws:PrincipalTag/tier": "@{tier}",
                }})
            },
            supplied: &[("squads", &["blue"]), ("tier", &["gold"])],
            expected: || {
                json!({"StringEquals": {
                    "aws:PrincipalTag/squad": "blue",
                    "aws:PrincipalTag/tier": "gold",
                }})
            },
        },
    ];

    for (position, row) in cases.iter().enumerate() {
        let case = row.case;
        let stored = template((row.condition)());
        let arn = mint(
            &router,
            case,
            &format!("Rendered{position}"),
            &stored,
            &row.declared
                .iter()
                .map(|(name, parameter_type)| declaration(name, parameter_type, None))
                .collect::<Vec<_>>(),
        )
        .await;

        let supplied: Vec<Value> = row
            .supplied
            .iter()
            .map(|(name, values)| json!({"name": name, "values": values}))
            .collect();
        let (status, previewed) = get_permission(
            &router,
            &json!({"permissionArn": arn, "permissionTemplateParameters": supplied}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the preview, got {status} with {previewed:?}"
        );
        let rendered = reported_policy(case, &previewed);
        assert_eq!(
            rendered.get("Condition").cloned().unwrap_or(Value::Null),
            (row.expected)(),
            "case {case:?}: expected the rendered condition, got {rendered:?}"
        );

        // The STORED template keeps its placeholders: the preview reported, it did not
        // write.
        let (_, read) = get_permission(&router, &json!({"permissionArn": arn})).await;
        assert_eq!(
            reported_policy(case, &read)
                .get("Condition")
                .cloned()
                .unwrap_or(Value::Null),
            (row.condition)(),
            "case {case:?}: the stored template must keep its placeholders, got {read:?}"
        );
    }
}

/// One refused value set: which rule it breaks and what the refusal must say.
struct RefusalCase {
    case: &'static str,
    /// The value set supplied, as `(name, values)`.
    supplied: &'static [(&'static str, &'static [&'static str])],
    /// The message every operation must word the refusal with; `{arn}` stands for the
    /// permission the value set was supplied for.
    expected: &'static str,
}

#[tokio::test]
async fn a_value_set_that_breaks_a_declaration_is_refused_by_every_operation_that_takes_one() {
    let router = emulator();
    // A permission declaring one of each type, so every rule below has something to
    // break.
    let arn = mint(
        &router,
        "the declaring permission",
        "ValueSetRules",
        &template(json!({"StringEquals": {
            "aws:PrincipalTag/owner": "@{owner}",
            "aws:PrincipalTag/team": ["@{teams}"],
        }})),
        &[
            declaration("owner", "STRING", Some("the owning principal tag")),
            declaration("teams", "STRING_LIST", Some("the team tag values")),
        ],
    )
    .await;

    let cases: &[RefusalCase] = &[
        RefusalCase {
            case: "a declared name left out",
            supplied: &[("owner", &["ada"])],
            expected: "The specified managed permission template parameter names do not match for \
                       {arn}",
        },
        RefusalCase {
            case: "a name the permission never declared",
            supplied: &[("owner", &["ada"]), ("teams", &["blue"]), ("extra", &["x"])],
            expected: "The specified managed permission template parameter names do not match for \
                       {arn}",
        },
        RefusalCase {
            case: "an empty value",
            supplied: &[("owner", &[""]), ("teams", &["blue"])],
            expected: "Empty or null value is not allowed for template parameter: owner. All \
                       values must be non-empty strings.",
        },
        RefusalCase {
            case: "an empty value for the STRING_LIST parameter",
            supplied: &[("owner", &["ada"]), ("teams", &["blue", ""])],
            expected: "Empty or null value is not allowed for template parameter: teams. All \
                       values must be non-empty strings.",
        },
        RefusalCase {
            case: "two values for a parameter declared STRING",
            supplied: &[("owner", &["ada", "grace"]), ("teams", &["blue"])],
            expected: "Parameter 'owner' is declared as STRING and must contain exactly one \
                       value, but 2 values were provided.",
        },
        RefusalCase {
            case: "no value at all for a parameter declared STRING",
            supplied: &[("owner", &[]), ("teams", &["blue"])],
            expected: "Parameter 'owner' is declared as STRING and must contain exactly one \
                       value, but 0 values were provided.",
        },
    ];

    for (position, row) in cases.iter().enumerate() {
        let case = row.case;
        let expected = row.expected.replace("{arn}", &arn);
        let supplied: Vec<Value> = row
            .supplied
            .iter()
            .map(|(name, values)| json!({"name": name, "values": values}))
            .collect();

        // The preview.
        let (status, refused) = get_permission(
            &router,
            &json!({"permissionArn": arn, "permissionTemplateParameters": supplied}),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (
                400,
                "InvalidParameterException".to_string(),
                expected.clone()
            ),
            "case {case:?}: the preview must refuse it, got {status} with {refused:?}"
        );

        // The share create — and no share is left behind under the name it asked for.
        let name = format!("refused-share-{position}");
        let (status, refused) = create(
            &router,
            &json!({
                "name": name,
                "permissionArns": [arn],
                "permissionTemplateParameters": [
                    {"permissionArn": arn, "permissionTemplateParameters": supplied},
                ],
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (
                400,
                "InvalidParameterException".to_string(),
                expected.clone()
            ),
            "case {case:?}: the share create must refuse it, got {status} with {refused:?}"
        );
        let (_, listed) = get_shares(
            &router,
            &json!({"resourceOwner": "SELF", "name": name.clone()}),
        )
        .await;
        assert!(
            shares_of(case, &listed).is_empty(),
            "case {case:?}: a refused create leaves no share, got {listed:?}"
        );

        // The attach.
        let share = create_ok(
            &router,
            case,
            &json!({"name": format!("attach-target-{position}")}),
        )
        .await;
        let share_arn = arn_of(case, &share);
        let (status, refused) = attach_permission(
            &router,
            &json!({
                "resourceShareArn": share_arn,
                "permissionArn": arn,
                "permissionTemplateParameters": supplied,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (400, "InvalidParameterException".to_string(), expected),
            "case {case:?}: the attach must refuse it, got {status} with {refused:?}"
        );
    }
}

#[tokio::test]
async fn a_share_reports_the_template_values_it_bound_and_a_replace_changes_them() {
    let router = emulator();
    let case = "a share binds the values the create supplied";
    let arn = mint(
        &router,
        case,
        "BoundByAShare",
        &template(json!({"StringEquals": {"aws:PrincipalTag/division": "@{division}"}})),
        &[declaration("division", "STRING", Some("the division tag"))],
    )
    .await;

    let share = create_ok(
        &router,
        case,
        &json!({
            "name": "share-with-values",
            "resourceArns": [PROJECT],
            "permissionArns": [arn],
            "permissionTemplateParameters": [{
                "permissionArn": arn,
                "permissionTemplateParameters": [{"name": "division", "values": ["north"]}],
            }],
        }),
    )
    .await;
    let share_arn = arn_of(case, &share);

    // Both share-scoped reads report the values the share bound, beside the version it
    // attached.
    let (status, listed) = list_share_permissions(
        &router,
        &json!({"resourceShareArn": share_arn, "permissionArn": arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the share's permissions, got {status} with {listed:?}"
    );
    let attached: Vec<Value> = listed
        .get("permissions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|permission| member(permission, "arn") == arn)
        .collect();
    assert_eq!(
        attached.len(),
        1,
        "case {case:?}: expected the permission on the share, got {listed:?}"
    );
    assert_eq!(
        (
            member(&attached[0], "version"),
            attached[0].get("defaultVersion").and_then(Value::as_bool),
            bound(&attached[0]),
        ),
        (
            "1".to_string(),
            Some(true),
            vec![("division".to_string(), vec!["north".to_string()])],
        ),
        "case {case:?}: expected version 1 as default with the bound values, got {:?}",
        attached[0]
    );

    let (status, associations) =
        list_permission_associations(&router, &json!({"permissionArn": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the associations, got {status} with {associations:?}"
    );
    let associated: Vec<Value> = associations
        .get("permissions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        associated.len(),
        1,
        "case {case:?}: expected one association, got {associations:?}"
    );
    assert_eq!(
        bound(&associated[0]),
        vec![("division".to_string(), vec!["north".to_string()])],
        "case {case:?}: both reads of one association report the same values, got {:?}",
        associated[0]
    );

    // A replace binds another value set, and both reads report the new one.
    let case = "a replace changes what both listings report";
    let (status, replaced) = attach_permission(
        &router,
        &json!({
            "resourceShareArn": share_arn,
            "permissionArn": arn,
            "replace": true,
            "permissionTemplateParameters": [{"name": "division", "values": ["south"]}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the replace to be accepted, got {status} with {replaced:?}"
    );

    let (_, listed) = list_share_permissions(
        &router,
        &json!({"resourceShareArn": share_arn, "permissionArn": arn}),
    )
    .await;
    let attached: Vec<Value> = listed
        .get("permissions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|permission| member(permission, "arn") == arn)
        .collect();
    assert_eq!(
        bound(&attached[0]),
        vec![("division".to_string(), vec!["south".to_string()])],
        "case {case:?}: the share's permissions must report the replaced values, got {:?}",
        attached[0]
    );
    let (_, associations) =
        list_permission_associations(&router, &json!({"permissionArn": arn})).await;
    let associated: Vec<Value> = associations
        .get("permissions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        bound(&associated[0]),
        vec![("division".to_string(), vec!["south".to_string()])],
        "case {case:?}: the associations must report the replaced values, got {:?}",
        associated[0]
    );
}

#[tokio::test]
async fn a_template_parameter_type_outside_the_value_set_is_refused_as_an_invalid_parameter() {
    let router = emulator();
    // This service's model declares no `ValidationException`, so a value outside a
    // modelled constraint is reported as the invalid parameter every one of its
    // operations declares. The rows are values outside
    // `PermissionTemplateParameterType`, beside the member bound by a different
    // constraint class.
    let cases: &[(&str, Value)] = &[
        (
            "a type outside the declared value set",
            json!({
                "name": "BadType",
                "resourceType": RESOURCE_TYPE,
                "policyTemplate": json!({"Effect": "ALLOW", "Action": [ACTION]}).to_string(),
                "permissionTemplateParameters": [{"name": "team", "type": "NUMBER"}],
            }),
        ),
        (
            "a type that is the right word in the wrong case",
            json!({
                "name": "BadTypeCase",
                "resourceType": RESOURCE_TYPE,
                "policyTemplate": json!({"Effect": "ALLOW", "Action": [ACTION]}).to_string(),
                "permissionTemplateParameters": [{"name": "team", "type": "string"}],
            }),
        ),
        (
            "a name past the length the permission name admits",
            json!({
                "name": "x".repeat(64),
                "resourceType": RESOURCE_TYPE,
                "policyTemplate": json!({"Effect": "ALLOW", "Action": [ACTION]}).to_string(),
            }),
        ),
    ];

    for (case, body) in cases {
        let (status, refused) = create_permission(&router, body).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "InvalidParameterException".to_string()),
            "case {case:?}: expected a 400 InvalidParameterException, got {status} with {refused:?}"
        );
    }

    // Every value the set DOES admit is accepted, so the refusal is about the value and
    // not about the member.
    for parameter_type in PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES {
        let case = format!("the declared type {parameter_type}");
        let arn = mint(
            &router,
            &case,
            &format!("Accepts{parameter_type}"),
            &json!({"Effect": "ALLOW", "Action": [ACTION]}),
            &[declaration("team", parameter_type, None)],
        )
        .await;
        let (_, read) = get_permission(&router, &json!({"permissionArn": arn})).await;
        assert_eq!(
            declared(&read.get("permission").cloned().unwrap_or(Value::Null)),
            vec![(
                "team".to_string(),
                (*parameter_type).to_string(),
                String::new()
            )],
            "case {case:?}: the accepted type reads back, got {read:?}"
        );
    }
}

async fn replace_permission_associations(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/replacepermissionassociations", Some(body)).await
}

/// One row of "a value set is required exactly when the permission declares parameters":
/// how many parameters the permission being attached declares.
struct RequiredCase {
    case: &'static str,
    /// The parameters the permission declares, as `(name, type)`.
    declared: &'static [(&'static str, &'static str)],
}

/// The complete value set for `declared`: one value for a parameter declared `STRING` and
/// two for one declared `STRING_LIST`, as `PermissionTemplateParameterInput$values` admits.
fn complete_values(declared: &[(&str, &str)]) -> Vec<Value> {
    declared
        .iter()
        .map(|(name, parameter_type)| {
            let values = if *parameter_type == "STRING" {
                vec![format!("{name}-only")]
            } else {
                vec![format!("{name}-one"), format!("{name}-two")]
            };
            json!({"name": name, "values": values})
        })
        .collect()
}

/// The policy template a permission declaring `declared` carries: one `@{placeholder}`
/// condition per declared parameter, and no condition at all when it declares none.
fn template_for(declared: &[(&str, &str)]) -> Value {
    if declared.is_empty() {
        return json!({"Effect": "ALLOW", "Action": [ACTION]});
    }
    let condition: serde_json::Map<String, Value> = declared
        .iter()
        .map(|(name, _)| {
            (
                format!("aws:PrincipalTag/{name}"),
                Value::String(format!("@{{{name}}}")),
            )
        })
        .collect();
    template(json!({"StringEquals": condition}))
}

#[tokio::test]
async fn attaching_a_declaring_permission_without_a_value_set_is_refused() {
    let router = emulator();

    // The rows vary along how many parameters the permission declares and of which
    // types, including the row that declares none — where nothing is required, so the
    // refusal is about the declarations and not about the member being absent.
    let cases: &[RequiredCase] = &[
        RequiredCase {
            case: "a permission that declares nothing",
            declared: &[],
        },
        RequiredCase {
            case: "one declared parameter",
            declared: &[("unit", "STRING")],
        },
        RequiredCase {
            case: "two declared parameters, one of each type",
            declared: &[("unit", "STRING"), ("tier", "STRING_LIST")],
        },
        RequiredCase {
            case: "three declared parameters",
            declared: &[
                ("unit", "STRING"),
                ("tier", "STRING_LIST"),
                ("stage", "STRING"),
            ],
        },
    ];

    for (position, row) in cases.iter().enumerate() {
        let case = row.case;
        let required = !row.declared.is_empty();
        let declarations: Vec<Value> = row
            .declared
            .iter()
            .map(|(name, parameter_type)| declaration(name, parameter_type, None))
            .collect();
        let arn = mint(
            &router,
            case,
            &format!("ValuesRequired{position}"),
            &template_for(row.declared),
            &declarations,
        )
        .await;
        let expected = template_parameter_names_mismatch(&arn);

        // The share create, with the permission named and no value set supplied for it.
        let name = format!("no-values-share-{position}");
        let (status, answered) = create(
            &router,
            &json!({"name": name, "permissionArns": [arn]}),
        )
        .await;
        if required {
            assert_eq!(
                (status, error_code(&answered), error_message(&answered)),
                (
                    400,
                    "InvalidParameterException".to_string(),
                    expected.clone()
                ),
                "case {case:?}: the share create must refuse a missing value set, got {status} \
                 with {answered:?}"
            );
            let (_, listed) = get_shares(
                &router,
                &json!({"resourceOwner": "SELF", "name": name.clone()}),
            )
            .await;
            assert!(
                shares_of(case, &listed).is_empty(),
                "case {case:?}: a refused create leaves no share, got {listed:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a permission declaring nothing needs no value set, got {status} \
                 with {answered:?}"
            );
        }

        // The same create with every declared value supplied is accepted, so the refusal
        // is about the values that were missing and nothing else.
        if required {
            let share = create_ok(
                &router,
                case,
                &json!({
                    "name": format!("all-values-share-{position}"),
                    "resourceArns": [PROJECT],
                    "permissionArns": [arn],
                    "permissionTemplateParameters": [{
                        "permissionArn": arn,
                        "permissionTemplateParameters": complete_values(row.declared),
                    }],
                }),
            )
            .await;
            let share_arn = arn_of(case, &share);
            let (_, listed) = list_share_permissions(
                &router,
                &json!({"resourceShareArn": share_arn, "permissionArn": arn}),
            )
            .await;
            let names: Vec<String> = listed
                .get("permissions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter(|permission| member(permission, "arn") == arn)
                .flat_map(|permission| {
                    bound(permission)
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect::<Vec<_>>()
                })
                .collect();
            assert_eq!(
                names,
                row.declared
                    .iter()
                    .map(|(name, _)| (*name).to_string())
                    .collect::<Vec<_>>(),
                "case {case:?}: the created share must bind every declared parameter, got \
                 {listed:?}"
            );
        }

        // The attach, onto a share holding no permission of this resource type.
        let target = create_ok(
            &router,
            case,
            &json!({"name": format!("attach-no-values-{position}")}),
        )
        .await;
        let target_arn = arn_of(case, &target);
        let (status, answered) = attach_permission(
            &router,
            &json!({"resourceShareArn": target_arn, "permissionArn": arn}),
        )
        .await;
        if required {
            assert_eq!(
                (status, error_code(&answered), error_message(&answered)),
                (
                    400,
                    "InvalidParameterException".to_string(),
                    expected.clone()
                ),
                "case {case:?}: the attach must refuse a missing value set, got {status} with \
                 {answered:?}"
            );
            // And the same attach with every declared value is accepted.
            let (status, accepted) = attach_permission(
                &router,
                &json!({
                    "resourceShareArn": target_arn,
                    "permissionArn": arn,
                    "permissionTemplateParameters": complete_values(row.declared),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the attach with every declared value must be accepted, got \
                 {status} with {accepted:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a permission declaring nothing attaches without a value set, got \
                 {status} with {answered:?}"
            );
        }
    }
}

#[tokio::test]
async fn replacing_onto_a_declaring_permission_without_a_value_set_is_refused() {
    let router = emulator();
    let case = "a replacement onto a permission that declares parameters";
    let from = mint(
        &router,
        case,
        "ReplaceFrom",
        &json!({"Effect": "ALLOW", "Action": [ACTION]}),
        &[],
    )
    .await;
    let to = mint(
        &router,
        case,
        "ReplaceTo",
        &template(json!({"StringEquals": {"aws:PrincipalTag/unit": "@{unit}"}})),
        &[declaration("unit", "STRING", None)],
    )
    .await;

    let (status, refused) = replace_permission_associations(
        &router,
        &json!({"fromPermissionArn": from, "toPermissionArn": to}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused), error_message(&refused)),
        (
            400,
            "InvalidParameterException".to_string(),
            template_parameter_names_mismatch(&to)
        ),
        "case {case:?}: the replace must refuse a missing value set, got {status} with {refused:?}"
    );

    let (status, accepted) = replace_permission_associations(
        &router,
        &json!({
            "fromPermissionArn": from,
            "toPermissionArn": to,
            "permissionTemplateParameters": [{"name": "unit", "values": ["billing"]}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the replace with the declared value must be accepted, got {status} with \
         {accepted:?}"
    );

    // The other direction needs nothing: the target declares no parameters.
    let (status, accepted) = replace_permission_associations(
        &router,
        &json!({"fromPermissionArn": to, "toPermissionArn": from}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: replacing onto a permission declaring nothing needs no value set, got \
         {status} with {accepted:?}"
    );
}

/// The sentence RAM words the refusal of a value set that does not name exactly the
/// parameters `permission_arn` declares with.
fn template_parameter_names_mismatch(permission_arn: &str) -> String {
    format!(
        "The specified managed permission template parameter names do not match for \
         {permission_arn}"
    )
}
