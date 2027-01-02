// SPDX-License-Identifier: CC0-1.0

//! Which class this service answers a REFUSED create or delete with, and what it says.
//!
//! Eight rules, each asserted over a table that spans what it generalises over rather
//! than the one request that exposed it:
//!
//! * a cluster name is a LABEL, not an identity — nothing resolves a cluster by name, so
//!   a second create under a live cluster's name mints a second, independent cluster;
//! * a create that only REFERENCES a resource (the parent it attaches to) is refused on
//!   its input with `ValidationException` (400) naming that resource, while
//!   `ResourceNotFoundException` (404) stays with the request that ADDRESSES a resource
//!   of its own (pinned in `tests/all/not_found_message.rs`);
//! * a name already taken inside the parent that scopes it, and a delete of a resource
//!   that still owns dependents, are refusals of the request's input too — 400, not a
//!   transient 409 a retry could win;
//! * a value that breaks the `@pattern` or `@length` declared on a BODY member never
//!   reaches the operation: the request-body validator refuses it with
//!   `BadRequestException` (400), stating the regex it measures that member against or the
//!   declared bound, and the value that failed it. Which regex it states for which member
//!   is the rule `tests/all/reported_regex.rs` spans; the same layer's clause for a value
//!   outside an enumerated SET is pinned by `tests/all/body_enum_refusals.rs`;
//! * a caller-supplied resource ARN is read for its SYNTAX before anything resolves it: a
//!   value that is not a well-formed ARN is malformed input — `ValidationException` (400),
//!   `ARN format is invalid: <value>.` — and the not-found class is reserved for a
//!   WELL-FORMED ARN that addresses nothing;
//! * a well-formed ARN's resource path is a run of `<type>/<id>` pairs, and every reading
//!   this service makes of that path — the kind gate, the ids a routing control's own
//!   refusal names, the noun the tagging surface's not-found sentence states — reads the
//!   same pairs; a path that is not such a run is refused on the ARN's FORM, under the form
//!   clause `invalid arn format <arn>`;
//! * that kind gate applies to every ARN member of this service that names one kind of
//!   resource, the parent and the dependency a create REFERENCES included: an ARN naming
//!   another kind is malformed input (`Malformed Arn <arn>`), and the create's
//!   absent-resource sentence is reserved for an ARN of the kind the member admits;
//! * a create refused because the per-kind store that would hold the new resource is at its
//!   ceiling is refused for what the account already HOLDS rather than for anything the
//!   request says, so every create of this service answers it in the service's quota class —
//!   `ServiceQuotaExceededException` (402) — and not as invalid input.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_route53recoverycontrolconfig_route53recoverycontrolconfig::ops::types::RuleConfig;
use service_com_amazonaws_route53recoverycontrolconfig_route53recoverycontrolconfig::state::{
    self, ClusterRecord, ControlPanelRecord, RoutingControlRecord, SafetyRuleControls,
    SafetyRuleRecord, Store,
};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call, create_cluster, create_control_panel, create_routing_control, enc, error_code, router,
    router_with_engine, REGION,
};
use super::recovery_control_lifecycle::ACCOUNT;

/// The count that opens the list above is one of this crate's module-header censuses, and
/// the rule those censuses keep is held in its own module: it is about every header of the
/// crate rather than about a refused create or delete. The `#[path]` is what points the
/// declaration at it, because this file is itself reached through one.
#[path = "rejection_error_classes/module_header_census.rs"]
mod module_header_census;

/// The ARN prefix this service mints under:
/// `arn:aws:route53-recovery-control::<account>:...`.
const ARN_PREFIX: &str = "arn:aws:route53-recovery-control::000000000000:";

/// Longer than the span the service gives a `PENDING` -> `DEPLOYED` transition, so a
/// request made after it works on a fully deployed tree.
const PAST_DEPLOYMENT: Duration = Duration::from_millis(900);

/// The regex the request-body validator reports for a string member of this service's
/// general-purpose string type — every name, client token and tag value a request body
/// carries (`__stringMin1Max64PatternS` / `__stringMin0Max256PatternS`,
/// `smithy_query(query="operation",operation="CreateCluster")`, published as `^\S+$`):
/// the printable-ASCII class that published expression generalises. Restated here
/// independently of the service's own code; `tests/all/reported_regex.rs` spans the rule
/// that picks it.
const VALIDATED_STRING_CLASS: &str = r#"^((?![;'\s<>&"])[\u0021-\u007E])+$"#;

/// The regex the model declares for the ARN members a request body carries:
/// `__stringMin1Max256PatternAZaZ09`
/// (`smithy_query(query="operation",operation="UpdateCluster")`) — already a concrete
/// character class, which the validator reports as published.
const ARN_PATTERN: &str = r"^[A-Za-z0-9:\/_-]*$";

/// The sentence the request-body validator refuses a value outside a declared regex
/// with, restated here independently of the service's own code.
fn regex_clause(pattern: &str, value: &str) -> String {
    format!(
        "Invalid request body : [ECMA 262 regex \"{pattern}\" does not match input string \
         \"{value}\"]"
    )
}

/// The sentence it refuses a string longer than the declared `@length` maximum with.
fn too_long_clause(value: &str, maximum: usize) -> String {
    format!(
        "Invalid request body : [string \"{value}\" is too long (length: {}, maximum allowed: \
         {maximum})]",
        value.chars().count()
    )
}

/// The sentence it refuses a string shorter than the declared `@length` minimum with.
fn too_short_clause(value: &str, minimum: usize) -> String {
    format!(
        "Invalid request body : [string \"{value}\" is too short (length: {}, required minimum: \
         {minimum})]",
        value.chars().count()
    )
}

/// The sentence a create refuses a parent it cannot attach to with: the kind of resource
/// the request referenced and the ARN it sent.
fn does_not_exist(resource: &str, arn: &str) -> String {
    format!("{resource} {arn} does not exist.")
}

/// The sentence a delete is refused with while the addressed resource still owns
/// dependents.
fn cannot_delete(resource: &str, dependents: &str) -> String {
    format!("Cannot delete a {resource} with {dependents}.")
}

/// The sentence a create or a rename is refused with when the name it asks for is already
/// taken inside the parent that scopes it: the kind of resource, the colliding resource's
/// own id, then the name the request asked for.
fn already_exists(resource: &str, existing_arn: &str, name: &str) -> String {
    let existing_id = existing_arn
        .rsplit_once('/')
        .map_or(existing_arn, |(_, id)| id);
    format!("A {resource} with the specified name already exists: {existing_id}, {name}")
}

/// The sentence a delete of the resource a parent is created with is refused with.
fn cannot_delete_default(resource: &str) -> String {
    format!("Cannot delete a default {resource}.")
}

/// The `message` of an error body, under the `message` jsonName the model gives every
/// error shape in this service (`smithy_query(query="shape",shape="ValidationException")`).
fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

/// Every `ClusterArn` `ListClusters` currently serves.
async fn listed_cluster_arns(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "GET", "/cluster?MaxResults=1000", None).await;
    assert_eq!(status, 200, "case list clusters: expected 200, got {status} {body:?}");
    body["Clusters"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|cluster| {
            cluster["ClusterArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// A `ClusterName` is a label: creating a cluster under a name a live cluster already
/// carries yields a SECOND cluster with its own ARN, separately describable, and both are
/// listed under the shared name.
///
/// Rows differ along the name itself — a plain token, the length maximum, a
/// punctuation-heavy name, one differing from another only in case — and along the rest
/// of the request, so the acceptance does not depend on the two calls being identical:
/// one row re-creates with a different `NetworkType`, another with different `Tags`.
#[tokio::test]
async fn a_cluster_name_is_a_label_and_not_an_identity() {
    let router = router();

    // (case, the name, the second request's NetworkType, the second request's Tags)
    let cases: &[(&str, String, Option<&str>, Option<Value>)] = &[
        ("a plain name", "shared".to_string(), None, None),
        (
            "the length maximum",
            "n".repeat(64),
            Some("DUALSTACK"),
            None,
        ),
        (
            "a punctuation-heavy name",
            "stack-2/blue_green:v1".to_string(),
            None,
            Some(json!({ "stack": "blue" })),
        ),
        (
            "a name differing only in case",
            "SHARED".to_string(),
            Some("IPV4"),
            Some(json!({ "team": "arc" })),
        ),
    ];

    for (case, name, network_type, tags) in cases {
        let first = create_cluster(&router, json!({ "ClusterName": name })).await;
        let mut body = json!({ "ClusterName": name });
        if let Some(network_type) = network_type {
            body["NetworkType"] = json!(network_type);
        }
        if let Some(tags) = tags {
            body["Tags"] = tags.clone();
        }
        let second = create_cluster(&router, body).await;

        let first_arn = first["ClusterArn"].as_str().unwrap_or_default().to_string();
        let second_arn = second["ClusterArn"].as_str().unwrap_or_default().to_string();
        assert_ne!(
            first_arn, second_arn,
            "case {case}: the second cluster must have its own ARN, got {second_arn:?}"
        );
        assert_eq!(
            second["Name"], json!(name),
            "case {case}: expected the requested name, got {:?}",
            second["Name"]
        );

        // Both are independently describable, each answering its own ARN under the one
        // shared name.
        for (which, arn) in [("first", &first_arn), ("second", &second_arn)] {
            let (status, read) = call(&router, "GET", &format!("/cluster/{}", enc(arn)), None).await;
            assert_eq!(
                status, 200,
                "case {case} ({which}): expected DescribeCluster 200, got {status} {read:?}"
            );
            assert_eq!(
                read["Cluster"]["ClusterArn"], json!(arn),
                "case {case} ({which}): expected the requested ARN back, got {:?}",
                read["Cluster"]["ClusterArn"]
            );
            assert_eq!(
                read["Cluster"]["Name"], json!(name),
                "case {case} ({which}): expected the shared name, got {:?}",
                read["Cluster"]["Name"]
            );
        }

        let listed = listed_cluster_arns(&router).await;
        for (which, arn) in [("first", &first_arn), ("second", &second_arn)] {
            assert!(
                listed.contains(arn),
                "case {case} ({which}): expected {arn} among the listed clusters, got {listed:?}"
            );
        }
    }

    // A third create under one of the names is a third cluster: nothing about the count
    // is special.
    let third = create_cluster(&router, json!({ "ClusterName": "shared" })).await;
    let third_arn = third["ClusterArn"].as_str().unwrap_or_default().to_string();
    let listed = listed_cluster_arns(&router).await;
    assert!(
        listed.contains(&third_arn),
        "case a third cluster under one name: expected {third_arn} listed, got {listed:?}"
    );
    assert_eq!(
        listed.len(),
        cases.len() * 2 + 1,
        "case every create accepted: expected {} clusters, got {}",
        cases.len() * 2 + 1,
        listed.len()
    );
}

/// A create that names a parent this service does not hold is refused on its INPUT:
/// `ValidationException` (400), naming the kind of resource the request referenced and
/// the ARN it sent, and nothing is created.
///
/// Rows span the two creates that take a parent, both parent kinds (a cluster and a
/// control panel), and four fillings of the ARN's resource id — the all-zero UUID, a
/// lowercase UUID, an upper-case-hex UUID and a non-UUID tail — all of which satisfy the
/// pattern the model puts on those members, so the refusal is about the store and not
/// about the ARN's text.
#[tokio::test]
async fn a_create_naming_a_parent_that_is_not_stored_is_a_validation_error() {
    let router = router();

    // A real cluster exists throughout, so a refusal is about the ARN the request names
    // and not about an empty store.
    let present = create_cluster(&router, json!({ "ClusterName": "present" })).await;
    let present_arn = present["ClusterArn"].as_str().unwrap_or_default().to_string();

    let resource_ids = [
        "00000000-0000-0000-0000-000000000000",
        "7f9ac0b2-4bd5-4e1d-9c3a-11b0e8a5d6f4",
        "ABCDEF01-2345-6789-ABCD-EF0123456789",
        "named_cluster-1",
    ];

    // (case, path, body, the resource the refusal names, the ARN it echoes)
    let mut cases: Vec<(String, &str, Value, &str, String)> = Vec::new();
    for id in resource_ids {
        let cluster_arn = format!("{ARN_PREFIX}cluster/{id}");
        let panel_arn = format!("{ARN_PREFIX}controlpanel/{id}");
        cases.push((
            format!("CreateControlPanel under cluster/{id}"),
            "/controlpanel",
            json!({ "ClusterArn": cluster_arn, "ControlPanelName": "orphan-panel" }),
            "Cluster",
            cluster_arn.clone(),
        ));
        cases.push((
            format!("CreateRoutingControl under cluster/{id}"),
            "/routingcontrol",
            json!({ "ClusterArn": cluster_arn, "RoutingControlName": "orphan-rc" }),
            "Cluster",
            cluster_arn.clone(),
        ));
        cases.push((
            format!("CreateRoutingControl under controlpanel/{id} of a stored cluster"),
            "/routingcontrol",
            json!({
                "ClusterArn": present_arn,
                "ControlPanelArn": panel_arn,
                "RoutingControlName": "orphan-rc",
            }),
            "Control Panel",
            panel_arn.clone(),
        ));
    }

    for (case, path, body, resource, arn) in &cases {
        let (status, answer) = call(&router, "POST", path, Some(body.clone())).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {answer:?}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case}: expected ValidationException, got {answer:?}"
        );
        let actual = message(&answer);
        assert_eq!(
            actual,
            does_not_exist(resource, arn),
            "case {case}: expected the does-not-exist sentence, got {actual:?}"
        );
    }

    // Nothing was created: the stored cluster still holds only the default control panel
    // it was created with, and no routing control.
    let (status, panels) = call(
        &router,
        "GET",
        &format!("/controlpanels?ClusterArn={}", enc(&present_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case list the stored cluster's panels: expected 200, got {status} {panels:?}"
    );
    let panels = panels["ControlPanels"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        panels.len(),
        1,
        "case after {} refused creates: expected only the default control panel, got {panels:?}",
        cases.len()
    );
    assert_eq!(
        panels[0]["RoutingControlCount"], json!(0),
        "case after the refused creates: expected no routing control, got {:?}",
        panels[0]["RoutingControlCount"]
    );
}

/// A name already taken inside the parent that scopes it is refused with
/// `ValidationException` (400), and exactly one resource of that name exists afterwards —
/// including when several creates race for it.
#[tokio::test]
async fn a_name_taken_inside_its_parent_is_a_validation_error_and_one_create_wins() {
    let router = router();

    let cluster = create_cluster(&router, json!({ "ClusterName": "racing" })).await;
    let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();
    let panel = create_control_panel(
        &router,
        json!({ "ClusterArn": cluster_arn, "ControlPanelName": "racing-panel" }),
    )
    .await;
    let panel_arn = panel["ControlPanelArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // A routing control created without a `ControlPanelArn` lands in the cluster's
    // default panel, which scopes names exactly as a named panel does.
    let implicit = create_routing_control(
        &router,
        json!({ "ClusterArn": cluster_arn, "RoutingControlName": "implicit" }),
    )
    .await;

    // Rows: one per level this service scopes a name to, including the default panel
    // reached by omitting `ControlPanelArn`; each with the sentence it is refused by.
    let implicit_arn = implicit["RoutingControlArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // The middle row needs the name to exist first; the others already do.
    let first = create_routing_control(
        &router,
        json!({
            "ClusterArn": cluster_arn,
            "ControlPanelArn": panel_arn,
            "RoutingControlName": "first",
        }),
    )
    .await;
    let first_arn = first["RoutingControlArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let taken: &[(&str, &str, Value, String)] = &[
        (
            "a control panel name inside its cluster",
            "/controlpanel",
            json!({ "ClusterArn": cluster_arn, "ControlPanelName": "racing-panel" }),
            already_exists("control panel", &panel_arn, "racing-panel"),
        ),
        (
            "a routing control name inside its control panel",
            "/routingcontrol",
            json!({
                "ClusterArn": cluster_arn,
                "ControlPanelArn": panel_arn,
                "RoutingControlName": "first",
            }),
            already_exists("routing control", &first_arn, "first"),
        ),
        (
            "a routing control name inside the default control panel",
            "/routingcontrol",
            json!({ "ClusterArn": cluster_arn, "RoutingControlName": "implicit" }),
            already_exists("routing control", &implicit_arn, "implicit"),
        ),
    ];

    for (case, path, body, expected) in taken {
        let (status, answer) = call(&router, "POST", path, Some(body.clone())).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {answer:?}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case}: expected ValidationException, got {answer:?}"
        );
        let actual = message(&answer);
        assert_eq!(
            actual, *expected,
            "case {case}: expected the already-exists sentence, got {actual:?}"
        );
    }

    // Five creates racing for one name: one wins, every loser is refused with the same
    // class, and the panel holds exactly one routing control of that name.
    let contested = json!({
        "ClusterArn": cluster_arn,
        "ControlPanelArn": panel_arn,
        "RoutingControlName": "contested",
    });
    let (a, b, c, d, e) = tokio::join!(
        call(&router, "POST", "/routingcontrol", Some(contested.clone())),
        call(&router, "POST", "/routingcontrol", Some(contested.clone())),
        call(&router, "POST", "/routingcontrol", Some(contested.clone())),
        call(&router, "POST", "/routingcontrol", Some(contested.clone())),
        call(&router, "POST", "/routingcontrol", Some(contested.clone())),
    );
    let outcomes = [a, b, c, d, e];
    let winners = outcomes
        .iter()
        .filter(|(status, _)| *status == 200)
        .count();
    assert_eq!(
        winners, 1,
        "case five creates racing for one name: expected exactly one winner, got {outcomes:?}"
    );
    for (status, answer) in outcomes.iter().filter(|(status, _)| *status != 200) {
        assert_eq!(
            *status, 400,
            "case a loser of the race: expected 400, got {status} {answer:?}"
        );
        assert_eq!(
            error_code(answer),
            "ValidationException",
            "case a loser of the race: expected ValidationException, got {answer:?}"
        );
    }

    let (status, listed) = call(
        &router,
        "GET",
        &format!("/controlpanel/{}/routingcontrols", enc(&panel_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case list the contested panel: expected 200, got {status} {listed:?}"
    );
    let names: Vec<String> = listed["RoutingControls"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|rc| rc["Name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        names.iter().filter(|name| *name == "contested").count(),
        1,
        "case after the race: expected one routing control named contested, got {names:?}"
    );
    // The same name under a DIFFERENT parent is a different resource.
    let elsewhere = create_routing_control(
        &router,
        json!({ "ClusterArn": cluster_arn, "RoutingControlName": "contested" }),
    )
    .await;
    assert_ne!(
        elsewhere["ControlPanelArn"], json!(panel_arn),
        "case the same name in the default panel: expected the other panel, got {:?}",
        elsewhere["ControlPanelArn"]
    );
    assert_ne!(
        elsewhere["RoutingControlArn"], implicit["RoutingControlArn"],
        "case the same name in the default panel: expected a new routing control, got {:?}",
        elsewhere["RoutingControlArn"]
    );
}

/// A delete is refused with `ValidationException` (400) while the addressed resource
/// still owns dependents, naming the kind of resource and the kind of dependent — and
/// everything survives, so deleting the dependents first lets it succeed.
///
/// Rows span the dependent kinds (a caller-created control panel, routing controls under
/// a named panel, routing controls under the cluster's default panel) and both deploy
/// states: the refusal is asserted on a `PENDING` tree and again once the whole tree has
/// reached `DEPLOYED`.
#[tokio::test]
async fn a_delete_is_refused_while_dependents_remain() {
    let router = router();

    let cluster = create_cluster(&router, json!({ "ClusterName": "dependents" })).await;
    let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();
    let panel = create_control_panel(
        &router,
        json!({ "ClusterArn": cluster_arn, "ControlPanelName": "dependents-panel" }),
    )
    .await;
    let panel_arn = panel["ControlPanelArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let control = create_routing_control(
        &router,
        json!({
            "ClusterArn": cluster_arn,
            "ControlPanelArn": panel_arn,
            "RoutingControlName": "dependent-rc",
        }),
    )
    .await;
    let control_arn = control["RoutingControlArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let implicit = create_routing_control(
        &router,
        json!({ "ClusterArn": cluster_arn, "RoutingControlName": "implicit-rc" }),
    )
    .await;
    let implicit_arn = implicit["RoutingControlArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let default_panel_arn = implicit["ControlPanelArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // (case, path, the expected sentence)
    let refused: Vec<(&str, String, String)> = vec![
        (
            "a cluster that still owns a caller-created control panel",
            format!("/cluster/{}", enc(&cluster_arn)),
            cannot_delete("Cluster", "non-default Control Panels"),
        ),
        (
            "a control panel that still owns a routing control",
            format!("/controlpanel/{}", enc(&panel_arn)),
            cannot_delete("Control Panel", "Routing Controls"),
        ),
    ];

    // Once on the freshly created (PENDING) tree, and once after it has deployed: the
    // refusal is about the dependents, not about a transient status.
    for stage in ["pending", "deployed"] {
        if stage == "deployed" {
            tokio::time::sleep(PAST_DEPLOYMENT).await;
        }
        for (case, path, expected) in &refused {
            let (status, answer) = call(&router, "DELETE", path, None).await;
            assert_eq!(
                status, 400,
                "case {case} ({stage}): expected 400, got {status} {answer:?}"
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case} ({stage}): expected ValidationException, got {answer:?}"
            );
            let actual = message(&answer);
            assert_eq!(
                actual, *expected,
                "case {case} ({stage}): expected the cannot-delete sentence, got {actual:?}"
            );
        }
        // Every resource survived a refused delete.
        for (which, path) in [
            ("cluster", format!("/cluster/{}", enc(&cluster_arn))),
            ("control panel", format!("/controlpanel/{}", enc(&panel_arn))),
            (
                "routing control",
                format!("/routingcontrol/{}", enc(&control_arn)),
            ),
        ] {
            let (status, read) = call(&router, "GET", &path, None).await;
            assert_eq!(
                status, 200,
                "case {which} after a refused delete ({stage}): expected 200, got {status} \
                 {read:?}"
            );
        }
    }

    // Tear down from the leaves up. With the caller-created panel gone, the cluster is
    // still held by the routing control left in its DEFAULT panel — the same rule, a
    // different dependent kind.
    for (case, path) in [
        (
            "the routing control",
            format!("/routingcontrol/{}", enc(&control_arn)),
        ),
        (
            "the caller-created control panel",
            format!("/controlpanel/{}", enc(&panel_arn)),
        ),
    ] {
        let (status, answer) = call(&router, "DELETE", &path, None).await;
        assert_eq!(
            status, 200,
            "case delete {case}: expected 200, got {status} {answer:?}"
        );
    }

    let (status, answer) = call(
        &router,
        "DELETE",
        &format!("/cluster/{}", enc(&cluster_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 400,
        "case a cluster that still owns a routing control: expected 400, got {status} {answer:?}"
    );
    assert_eq!(
        error_code(&answer),
        "ValidationException",
        "case a cluster that still owns a routing control: expected ValidationException, got \
         {answer:?}"
    );
    let actual = message(&answer);
    assert_eq!(
        actual,
        cannot_delete("Cluster", "Routing Controls"),
        "case a cluster that still owns a routing control: expected the cannot-delete sentence, \
         got {actual:?}"
    );

    // The default control panel is part of its cluster, so it is not deletable on its
    // own either — also a refusal of the request, not a conflict.
    let (status, answer) = call(
        &router,
        "DELETE",
        &format!("/controlpanel/{}", enc(&default_panel_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 400,
        "case the default control panel: expected 400, got {status} {answer:?}"
    );
    assert_eq!(
        error_code(&answer),
        "ValidationException",
        "case the default control panel: expected ValidationException, got {answer:?}"
    );
    let actual = message(&answer);
    assert_eq!(
        actual,
        cannot_delete_default("Control Panel"),
        "case the default control panel: expected the cannot-delete-a-default sentence, got \
         {actual:?}"
    );

    // With the last dependent gone the cluster deletes, and its default panel goes with
    // it.
    for (case, path) in [
        (
            "the implicit routing control",
            format!("/routingcontrol/{}", enc(&implicit_arn)),
        ),
        ("the cluster", format!("/cluster/{}", enc(&cluster_arn))),
    ] {
        let (status, answer) = call(&router, "DELETE", &path, None).await;
        assert_eq!(
            status, 200,
            "case delete {case}: expected 200, got {status} {answer:?}"
        );
    }
    let (status, gone) = call(
        &router,
        "GET",
        &format!("/controlpanel/{}", enc(&default_panel_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 404,
        "case the default panel after its cluster: expected 404, got {status} {gone:?}"
    );
}

/// A body value outside the `@pattern` or `@length` the model declares for its member is
/// refused by the request-body validator: `BadRequestException` (400), stating the regex
/// it measured the value against or the declared bound, and the value that failed it, with
/// nothing created.
///
/// Rows span the two string types a body carries (the name/token one and the ARN one),
/// both `@length` bounds, the member kinds a body carries (a plain member, a map value, a
/// member on a create and on an update) and several forms of offending whitespace.
#[tokio::test]
async fn a_body_value_outside_a_declared_string_constraint_is_a_bad_request() {
    let router = router();

    let cluster = create_cluster(&router, json!({ "ClusterName": "constrained" })).await;
    let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();

    let sixty_five = "a".repeat(65);
    let panel_sixty_five = "p".repeat(65);
    // `Tags`' values are `__stringMin0Max256PatternS` (length 0..256, pattern `^\S+$`),
    // a different `@length` maximum from the name members' 64.
    let two_hundred_fifty_seven = "t".repeat(257);

    // (case, method, path, body, the expected sentence)
    let cases: Vec<(&str, &str, &str, Value, String)> = vec![
        (
            "ClusterName with a space",
            "POST",
            "/cluster",
            json!({ "ClusterName": "has a space" }),
            regex_clause(VALIDATED_STRING_CLASS, "has a space"),
        ),
        (
            "ClusterName with a tab",
            "POST",
            "/cluster",
            json!({ "ClusterName": "has\ta tab" }),
            regex_clause(VALIDATED_STRING_CLASS, "has\ta tab"),
        ),
        (
            "an empty ClusterName",
            "POST",
            "/cluster",
            json!({ "ClusterName": "" }),
            regex_clause(VALIDATED_STRING_CLASS, ""),
        ),
        (
            "ClusterName one past the length maximum",
            "POST",
            "/cluster",
            json!({ "ClusterName": sixty_five }),
            too_long_clause(&sixty_five, 64),
        ),
        (
            "ClientToken with a space",
            "POST",
            "/cluster",
            json!({ "ClusterName": "tokened", "ClientToken": "two words" }),
            regex_clause(VALIDATED_STRING_CLASS, "two words"),
        ),
        (
            "a Tags value with a space",
            "POST",
            "/cluster",
            json!({ "ClusterName": "tagged", "Tags": { "team": "two words" } }),
            regex_clause(VALIDATED_STRING_CLASS, "two words"),
        ),
        (
            "ControlPanelName one past the length maximum",
            "POST",
            "/controlpanel",
            json!({ "ClusterArn": cluster_arn, "ControlPanelName": panel_sixty_five }),
            too_long_clause(&panel_sixty_five, 64),
        ),
        (
            "ControlPanelName with a newline",
            "POST",
            "/controlpanel",
            json!({ "ClusterArn": cluster_arn, "ControlPanelName": "two\nlines" }),
            regex_clause(VALIDATED_STRING_CLASS, "two\nlines"),
        ),
        (
            "RoutingControlName with a space",
            "POST",
            "/routingcontrol",
            json!({ "ClusterArn": cluster_arn, "RoutingControlName": "has a space" }),
            regex_clause(VALIDATED_STRING_CLASS, "has a space"),
        ),
        (
            "a ClusterArn outside the ARN pattern, on an update",
            "PUT",
            "/cluster",
            json!({ "ClusterArn": "not an arn!", "NetworkType": "IPV4" }),
            regex_clause(ARN_PATTERN, "not an arn!"),
        ),
        (
            "a Tags value one past its own length maximum",
            "POST",
            "/cluster",
            json!({ "ClusterName": "tagged", "Tags": { "team": two_hundred_fifty_seven } }),
            too_long_clause(&two_hundred_fifty_seven, 256),
        ),
        (
            // The ARN pattern admits the empty string (`*`), so an empty ARN member is
            // the one body value this service refuses on a length MINIMUM alone.
            "an empty ClusterArn, on an update",
            "PUT",
            "/cluster",
            json!({ "ClusterArn": "", "NetworkType": "IPV4" }),
            too_short_clause("", 1),
        ),
    ];

    for (case, method, path, body, expected) in &cases {
        let (status, answer) = call(&router, method, path, Some(body.clone())).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {answer:?}"
        );
        assert_eq!(
            error_code(&answer),
            "BadRequestException",
            "case {case}: expected BadRequestException, got {answer:?}"
        );
        let actual = message(&answer);
        assert_eq!(
            actual, *expected,
            "case {case}: expected the body-validation sentence, got {actual:?}"
        );
    }

    // None of the refused creates stored anything: the one cluster created above is
    // still the only one, and it still holds only its default control panel.
    let listed = listed_cluster_arns(&router).await;
    assert_eq!(
        listed,
        vec![cluster_arn.clone()],
        "case after {} refused requests: expected only the cluster created up front, got \
         {listed:?}",
        cases.len()
    );

    // On the bounds and inside the pattern, the same members are accepted.
    for (case, name) in [
        ("one character", "a".to_string()),
        ("the length maximum", "b".repeat(64)),
        ("every non-space character class", "A-9_:/.~!".to_string()),
    ] {
        let created = create_cluster(&router, json!({ "ClusterName": name })).await;
        assert_eq!(
            created["Name"], json!(name),
            "case ClusterName of {case}: expected it stored, got {:?}",
            created["Name"]
        );
    }
}

/// A BODY value the front door has no clause for keeps the modelled
/// `ValidationException` (400): the door states the classes its validator reports and
/// nothing else, so a request it cannot word whole is left to the service's own refusal
/// rather than reported half in one voice and half in another.
///
/// Rows span the body class with no clause — an absent `@required` member — and the MIXED
/// request, where a member outside its pattern (which the door does state) arrives
/// together with one of them.
#[tokio::test]
async fn a_body_class_the_front_door_has_no_clause_for_keeps_the_modelled_error() {
    let router = router();

    let cluster = create_cluster(&router, json!({ "ClusterName": "modelled" })).await;
    let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();

    let cases: Vec<(&str, &str, &str, Value)> = vec![
        (
            "an absent required body member",
            "POST",
            "/cluster",
            json!({ "Tags": { "team": "arc" } }),
        ),
        (
            "a pattern violation together with an absent required member",
            "POST",
            "/controlpanel",
            json!({ "ControlPanelName": "has a space" }),
        ),
    ];

    for (case, method, path, body) in &cases {
        let (status, answer) = call(&router, method, path, Some(body.clone())).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} {answer:?}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case}: expected the modelled ValidationException, got {answer:?}"
        );
    }

    // And nothing was stored by any of them.
    let listed = listed_cluster_arns(&router).await;
    assert_eq!(
        listed,
        vec![cluster_arn.clone()],
        "case after {} refused requests: expected only the cluster created up front, got \
         {listed:?}",
        cases.len()
    );
}

/// The sentence a caller-supplied value that is not a well-formed ARN is refused with:
/// fixed text and the submitted value, closed by a full stop. Restated here independently
/// of the service's own code.
fn invalid_arn_format(value: &str) -> String {
    format!("ARN format is invalid: {value}.")
}

/// Every operation of this service whose input carries a caller-supplied resource ARN,
/// addressed or referenced (`smithy_query(query="digest")`): the whole surface the ARN
/// gate applies to.
const ARN_TAKING_OPERATIONS: &[&str] = &[
    "DescribeCluster",
    "DeleteCluster",
    "UpdateCluster",
    "DescribeControlPanel",
    "DeleteControlPanel",
    "UpdateControlPanel",
    "DescribeRoutingControl",
    "DeleteRoutingControl",
    "UpdateRoutingControl",
    "DescribeSafetyRule",
    "DeleteSafetyRule",
    "UpdateSafetyRule",
    "ListControlPanels",
    "ListRoutingControls",
    "ListSafetyRules",
    "ListAssociatedRoute53HealthChecks",
    "ListTagsForResource",
    "TagResource",
    "UntagResource",
    "GetResourcePolicy",
    "CreateControlPanel",
    "CreateRoutingControl",
    "CreateSafetyRule",
];

/// Send `operation` with `arn` as the resource ARN its input carries, over the route and
/// the method the model binds it to (`smithy_query(query="digest")`), with every other
/// member filled by a value the model accepts.
async fn with_arn(router: &MultiServiceRouter, operation: &str, arn: &str) -> (u16, Value) {
    let label = enc(arn);
    let rule_config = json!({ "Inverted": false, "Threshold": 1, "Type": "ATLEAST" });
    match operation {
        "DescribeCluster" => call(router, "GET", &format!("/cluster/{label}"), None).await,
        "DeleteCluster" => call(router, "DELETE", &format!("/cluster/{label}"), None).await,
        "UpdateCluster" => {
            let body = json!({ "ClusterArn": arn, "NetworkType": "IPV4" });
            call(router, "PUT", "/cluster", Some(body)).await
        }
        "DescribeControlPanel" => call(router, "GET", &format!("/controlpanel/{label}"), None).await,
        "DeleteControlPanel" => {
            call(router, "DELETE", &format!("/controlpanel/{label}"), None).await
        }
        "UpdateControlPanel" => {
            let body = json!({ "ControlPanelArn": arn, "ControlPanelName": "renamed" });
            call(router, "PUT", "/controlpanel", Some(body)).await
        }
        "DescribeRoutingControl" => {
            call(router, "GET", &format!("/routingcontrol/{label}"), None).await
        }
        "DeleteRoutingControl" => {
            call(router, "DELETE", &format!("/routingcontrol/{label}"), None).await
        }
        "UpdateRoutingControl" => {
            let body = json!({ "RoutingControlArn": arn, "RoutingControlName": "renamed" });
            call(router, "PUT", "/routingcontrol", Some(body)).await
        }
        "DescribeSafetyRule" => call(router, "GET", &format!("/safetyrule/{label}"), None).await,
        "DeleteSafetyRule" => call(router, "DELETE", &format!("/safetyrule/{label}"), None).await,
        "UpdateSafetyRule" => {
            let body = json!({
                "AssertionRuleUpdate": {
                    "Name": "renamed",
                    "SafetyRuleArn": arn,
                    "WaitPeriodMs": 5000
                }
            });
            call(router, "PUT", "/safetyrule", Some(body)).await
        }
        "ListControlPanels" => {
            call(router, "GET", &format!("/controlpanels?ClusterArn={label}"), None).await
        }
        "ListRoutingControls" => {
            call(
                router,
                "GET",
                &format!("/controlpanel/{label}/routingcontrols"),
                None,
            )
            .await
        }
        "ListSafetyRules" => {
            call(
                router,
                "GET",
                &format!("/controlpanel/{label}/safetyrules"),
                None,
            )
            .await
        }
        "ListAssociatedRoute53HealthChecks" => {
            call(
                router,
                "GET",
                &format!("/routingcontrol/{label}/associatedRoute53HealthChecks"),
                None,
            )
            .await
        }
        "ListTagsForResource" => call(router, "GET", &format!("/tags/{label}"), None).await,
        "TagResource" => {
            let body = json!({ "Tags": { "suite": "arn-format" } });
            call(router, "POST", &format!("/tags/{label}"), Some(body)).await
        }
        "UntagResource" => {
            call(
                router,
                "DELETE",
                &format!("/tags/{label}?TagKeys=suite"),
                None,
            )
            .await
        }
        "GetResourcePolicy" => call(router, "GET", &format!("/resourcePolicy/{label}"), None).await,
        "CreateControlPanel" => {
            let body = json!({ "ClusterArn": arn, "ControlPanelName": "arn-format-panel" });
            call(router, "POST", "/controlpanel", Some(body)).await
        }
        "CreateRoutingControl" => {
            let body = json!({ "ClusterArn": arn, "RoutingControlName": "arn-format-control" });
            call(router, "POST", "/routingcontrol", Some(body)).await
        }
        "CreateSafetyRule" => {
            let body = json!({
                "AssertionRule": {
                    "AssertedControls": [format!("{arn}/routingcontrol/abc")],
                    "ControlPanelArn": arn,
                    "Name": "arn-format-rule",
                    "RuleConfig": rule_config,
                    "WaitPeriodMs": 5000
                }
            });
            call(router, "POST", "/safetyrule", Some(body)).await
        }
        other => panic!("case {other}: this suite builds no request for that operation"),
    }
}

/// RULE: an operation that takes a caller-supplied resource ARN reads that value's ARN
/// SYNTAX before it resolves it — a value that is not a well-formed ARN is refused as
/// malformed input, `ValidationException` (400) stating
/// `ARN format is invalid: <value>.`, and never as an absent resource.
///
/// The rows span both dimensions the rule generalises over: every operation of the service
/// that takes such an ARN, addressed (a path label) or referenced (a body member), against
/// every way a value can fail to be an ARN — no fields at all, a missing field, an empty
/// partition, vendor or resource, and a leading field that is not `arn`. Each value also
/// satisfies the `@pattern` the model puts on this service's body ARN members, so it is
/// this gate that answers and not the request-body validator.
#[tokio::test]
async fn every_operation_taking_an_arn_refuses_a_malformed_one_as_input() {
    let router = router();
    // A real tree exists throughout, so a refusal is about the value the request carried
    // and not about an empty store.
    let cluster = create_cluster(&router, json!({ "ClusterName": "arn-format" })).await;
    let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();

    // (case, the value under test)
    let values: Vec<(&str, &str)> = vec![
        ("no ARN fields at all", "not-an-arn"),
        (
            "five fields: no resource field",
            "arn:aws:route53-recovery-control::000000000000",
        ),
        (
            "an empty partition",
            "arn::route53-recovery-control::000000000000:cluster/abc",
        ),
        ("an empty vendor", "arn:aws:::000000000000:cluster/abc"),
        (
            "an empty resource",
            "arn:aws:route53-recovery-control::000000000000:",
        ),
        (
            "a leading field that is not arn",
            "AWS:aws:route53-recovery-control::000000000000:cluster/abc",
        ),
    ];

    for operation in ARN_TAKING_OPERATIONS {
        for (case, value) in &values {
            let (status, answer) = with_arn(&router, operation, value).await;
            let expected = invalid_arn_format(value);
            let actual = message(&answer);
            assert_eq!(
                (status, error_code(&answer).as_str(), actual.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {operation} with {case} ({value:?}): expected 400 ValidationException \
                 {expected:?}, got {status} {answer:?}"
            );
        }
    }

    // Nothing the refused requests named was created, and the cluster they ran against is
    // untouched.
    let listed = listed_cluster_arns(&router).await;
    assert_eq!(
        listed,
        vec![cluster_arn],
        "case after the whole table: expected only the cluster created up front, got {listed:?}"
    );
}

/// RULE, at its boundary: the not-found class is reserved for a WELL-FORMED ARN that
/// addresses no stored resource, so the same requests that are refused 400 above are
/// answered 404 for a well-formed ARN of the right kind that was never minted — while a
/// create, which only REFERENCES its parent, keeps its own 400 sentence for it.
///
/// The rows span the three addressed resource kinds and the kind-agnostic tagging and
/// policy surface, and the ARN carries a path of the shape each operation addresses.
#[tokio::test]
async fn a_well_formed_arn_that_is_not_stored_stays_a_not_found() {
    let router = router();
    let unstored = "00000000-0000-0000-0000-000000000000";
    let cluster = format!("{ARN_PREFIX}cluster/{unstored}");
    let panel = format!("{ARN_PREFIX}controlpanel/{unstored}");
    let control = format!("{panel}/routingcontrol/{unstored}");
    let rule = format!("{panel}/safetyrule/{unstored}");

    // (operation, the well-formed ARN it addresses)
    let addressed: Vec<(&str, &str)> = vec![
        ("DescribeCluster", &cluster),
        ("DeleteCluster", &cluster),
        ("UpdateCluster", &cluster),
        ("DescribeControlPanel", &panel),
        ("DeleteControlPanel", &panel),
        ("UpdateControlPanel", &panel),
        ("DescribeRoutingControl", &control),
        ("DeleteRoutingControl", &control),
        ("UpdateRoutingControl", &control),
        ("DescribeSafetyRule", &rule),
        ("DeleteSafetyRule", &rule),
        ("UpdateSafetyRule", &rule),
        ("ListRoutingControls", &panel),
        ("ListSafetyRules", &panel),
        ("ListAssociatedRoute53HealthChecks", &control),
        ("ListTagsForResource", &cluster),
        ("TagResource", &cluster),
        ("UntagResource", &cluster),
        ("GetResourcePolicy", &cluster),
    ];

    for (operation, arn) in &addressed {
        let (status, answer) = with_arn(&router, operation, arn).await;
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (404, "ResourceNotFoundException"),
            "case {operation} with an unstored {arn}: expected 404 ResourceNotFoundException, \
             got {status} {answer:?}"
        );
    }

    // A create only REFERENCES the parent it attaches to, so an unstored parent is still
    // the input refusal that names the kind of resource and the ARN the request sent.
    for (operation, resource) in [
        ("CreateControlPanel", "Cluster"),
        ("CreateRoutingControl", "Cluster"),
    ] {
        let (status, answer) = with_arn(&router, operation, &cluster).await;
        let expected = does_not_exist(resource, &cluster);
        let actual = message(&answer);
        assert_eq!(
            (status, error_code(&answer).as_str(), actual.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {operation} with an unstored {cluster}: expected 400 ValidationException \
             {expected:?}, got {status} {answer:?}"
        );
    }
}

/// RULE, on the value the sentence echoes: it is the ARN the REQUEST carried, decoded as
/// the route binds it — so a path label that percent-encodes characters no ARN carries is
/// echoed as the caller wrote it, not as the wire spelled it.
#[tokio::test]
async fn the_sentence_echoes_the_submitted_value_decoded() {
    let router = router();

    // (case, the path label as sent, the value it decodes to)
    let rows: Vec<(&str, &str, &str)> = vec![
        ("spaces and punctuation, percent-encoded", "not%20a%20valid%20arn%21%21", "not a valid arn!!"),
        ("a colon-free value", "cluster%2Fabc", "cluster/abc"),
        ("an encoded ARN separator run", "arn%3Aaws", "arn:aws"),
    ];

    for (case, label, decoded) in &rows {
        let (status, answer) = call(
            &router,
            "GET",
            &format!("/safetyrule/{label}"),
            None,
        )
        .await;
        let expected = invalid_arn_format(decoded);
        let actual = message(&answer);
        assert_eq!(
            (status, error_code(&answer).as_str(), actual.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case} ({label}): expected 400 ValidationException {expected:?}, got {status} \
             {answer:?}"
        );
    }
}

/// The sentence an operation that ADDRESSES one kind of resource refuses an ARN naming
/// another kind with, restated here independently of the service's own code.
fn malformed_arn(arn: &str) -> String {
    format!("Malformed Arn {arn}")
}

/// The sentence an ARN whose RESOURCE PATH is not a run of whole `<type>/<id>` pairs is
/// refused with, restated the same way: the fixed clause and the ARN echoed from the
/// request, with nothing closing the sentence.
fn invalid_arn_path(arn: &str) -> String {
    format!("invalid arn format {arn}")
}

/// The marker a row of the tables below carries where its resource path names no kind
/// because it is not a run of whole `<type>/<id>` pairs at all — the ARN's FORM is wrong, so
/// it is refused under the form clause ([`invalid_arn_path`]) rather than the kind one.
const NOT_A_RESOURCE_PATH: &str = "!not-a-resource-path";

/// The shared not-found sentence, restated the same way: the noun of the kind that was
/// looked up and the ARN the request carried.
fn no_record(noun: &str, arn: &str) -> String {
    format!("No record corresponding to {noun} Arn({arn})")
}

/// The sentence `DescribeRoutingControl` refuses an ARN addressing no stored routing
/// control with, restated the same way: the id path the ARN nests names the control, and
/// its control panel's id names the panel.
fn describe_routing_control_not_found(panel_id: &str, control_id: &str) -> String {
    format!("Routing control {panel_id}{control_id} does not exist in control panel {panel_id}")
}

/// The sentence `UpdateRoutingControl` refuses such an ARN with, restated the same way: the
/// control's own id, the fixed text, then its control panel's id.
fn update_routing_control_not_found(panel_id: &str, control_id: &str) -> String {
    format!("{control_id}not found in {panel_id}")
}

/// One resource path this table drives: the ARN under test, the answers the two operations
/// that ADDRESS a routing control give it, and the noun the kind-agnostic tagging surface
/// names it by in its not-found sentence.
struct PathCase {
    case: &'static str,
    arn: String,
    refusal_status: u16,
    refusal_code: &'static str,
    describe_message: String,
    update_message: String,
    noun: &'static str,
}

/// A row whose path addresses no routing control: the kind gate of each operation that
/// addresses one refuses it as malformed input ahead of any lookup, so both state the same
/// sentence.
fn malformed_row(case: &'static str, arn: String, noun: &'static str) -> PathCase {
    PathCase {
        case,
        refusal_status: 400,
        refusal_code: "ValidationException",
        describe_message: malformed_arn(&arn),
        update_message: malformed_arn(&arn),
        arn,
        noun,
    }
}

/// A row whose path is not a run of whole `<type>/<id>` pairs at all: the ARN's FORM is
/// read before the kind it names, so both operations refuse it under the form clause.
fn bad_path_row(case: &'static str, arn: String, noun: &'static str) -> PathCase {
    PathCase {
        case,
        refusal_status: 400,
        refusal_code: "ValidationException",
        describe_message: invalid_arn_path(&arn),
        update_message: invalid_arn_path(&arn),
        arn,
        noun,
    }
}

/// RULE: a nested resource is appended to its parent's resource field, so a resource ARN's
/// path is a run of `<type>/<id>` pairs — and every reading this service makes of that path
/// reads the same pairs: the KIND gate an operation addressing one kind of resource applies
/// ahead of any lookup, the ids `DescribeRoutingControl` names a missing control and its
/// control panel by, and the resource noun the kind-agnostic tagging surface states in its
/// not-found sentence.
///
/// The rows span what the pairing generalises over: how many pairs the path carries (one,
/// two, three), which type each names (the four this service mints and one it does not), a
/// path with an odd number of segments (a type no id follows), a path with an empty segment,
/// and another vendor's ARN carrying one of this service's paths. Each row drives
/// `DescribeRoutingControl` and `UpdateRoutingControl` — each of which reads the path twice
/// in one request, once for its kind gate and once for its own refusal sentence, and the two
/// sentences differ — and `ListTagsForResource`, which reads it for the noun alone, so a
/// reading that drifted from the others shows up as a changed answer.
#[tokio::test]
async fn a_resource_path_is_read_as_type_id_pairs_by_every_reader_of_it() {
    let router = router();

    // A real tree exists throughout, so an answer is about the ARN the request carried and
    // not about an empty store.
    let cluster = create_cluster(&router, json!({ "ClusterName": "path-pairs" })).await;
    let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();
    let panel = create_control_panel(
        &router,
        json!({ "ClusterArn": cluster_arn, "ControlPanelName": "path-pairs-panel" }),
    )
    .await;
    let panel_arn = panel["ControlPanelArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let control = create_routing_control(
        &router,
        json!({
            "ClusterArn": cluster_arn,
            "ControlPanelArn": panel_arn,
            "RoutingControlName": "path-pairs-control"
        }),
    )
    .await;
    let control_arn = control["RoutingControlArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // Two ids that are never minted, filling the pairs of the unstored paths below.
    let panel_id = "7f9ac0b2-4bd5-4e1d-9c3a-11b0e8a5d6f4";
    let control_id = "ABCDEF01-2345-6789-ABCD-EF0123456789";
    let unstored_panel = format!("{ARN_PREFIX}controlpanel/{panel_id}");

    let rows: Vec<PathCase> = vec![
        malformed_row(
            "one pair naming a cluster",
            format!("{ARN_PREFIX}cluster/{control_id}"),
            "cluster",
        ),
        malformed_row(
            "one pair naming a control panel",
            unstored_panel.clone(),
            "control panel",
        ),
        PathCase {
            case: "two pairs naming a routing control",
            arn: format!("{unstored_panel}/routingcontrol/{control_id}"),
            refusal_status: 404,
            refusal_code: "ResourceNotFoundException",
            describe_message: describe_routing_control_not_found(panel_id, control_id),
            update_message: update_routing_control_not_found(panel_id, control_id),
            noun: "routing control",
        },
        malformed_row(
            "three pairs: a routing control's path with a further pair appended",
            format!("{unstored_panel}/routingcontrol/{control_id}/somethingelse/{control_id}"),
            "resource",
        ),
        malformed_row(
            "two pairs naming a safety rule",
            format!("{unstored_panel}/safetyrule/{control_id}"),
            "safety rule",
        ),
        malformed_row(
            "one pair naming a type this service does not mint",
            format!("{ARN_PREFIX}somethingelse/{control_id}"),
            "resource",
        ),
        bad_path_row(
            "an odd number of segments: a type no id follows",
            format!("{unstored_panel}/routingcontrol"),
            "routing control",
        ),
        bad_path_row(
            "an empty id segment",
            format!("{ARN_PREFIX}controlpanel//routingcontrol/{control_id}"),
            "routing control",
        ),
        bad_path_row(
            "a routing control's path with a further trailing segment",
            format!("{unstored_panel}/routingcontrol/{control_id}/extra"),
            "resource",
        ),
        malformed_row(
            "another vendor's ARN carrying this service's path",
            format!("arn:aws:s3::000000000000:cluster/{control_id}"),
            "cluster",
        ),
    ];

    for row in &rows {
        let PathCase {
            case,
            arn,
            refusal_status,
            refusal_code,
            describe_message,
            update_message,
            noun,
        } = row;
        for (operation, expected) in [
            ("DescribeRoutingControl", describe_message),
            ("UpdateRoutingControl", update_message),
        ] {
            let (status, answer) = with_arn(&router, operation, arn).await;
            let actual = message(&answer);
            assert_eq!(
                (status, error_code(&answer).as_str(), actual.as_str()),
                (*refusal_status, *refusal_code, expected.as_str()),
                "case {operation} with {case} ({arn}): expected {refusal_status} \
                 {refusal_code} {expected:?}, got {status} {answer:?}"
            );
        }

        let (status, answer) = with_arn(&router, "ListTagsForResource", arn).await;
        let actual = message(&answer);
        let expected = no_record(noun, arn);
        assert_eq!(
            (status, error_code(&answer).as_str(), actual.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case ListTagsForResource with {case} ({arn}): expected 404 \
             ResourceNotFoundException {expected:?}, got {status} {answer:?}"
        );
    }

    // The same readings still SERVE a stored resource: the minted path passes the kind gate
    // and resolves, through the read and the tagging surface alike.
    let (status, answer) = with_arn(&router, "DescribeRoutingControl", &control_arn).await;
    assert_eq!(
        (status, answer["RoutingControl"]["RoutingControlArn"].as_str()),
        (200, Some(control_arn.as_str())),
        "case a stored routing control ({control_arn}): expected DescribeRoutingControl 200 \
         answering it, got {status} {answer:?}"
    );
    let (status, answer) = with_arn(&router, "ListTagsForResource", &control_arn).await;
    assert_eq!(
        status, 200,
        "case a stored routing control ({control_arn}): expected ListTagsForResource 200, got \
         {status} {answer:?}"
    );
}

/// RULE: an ARN whose resource path is not a run of whole `<type>/<id>` pairs is refused on
/// the ARN's FORM — `ValidationException` (400) stating the form clause, the ARN echoed
/// from the request and nothing closing the sentence — ahead of the KIND of resource the
/// path would otherwise name, and ahead of any lookup.
///
/// The rows span how a path can fail to be that run — a trailing segment past a nested
/// resource's own pairs, a trailing segment past a top-level resource's, a type no id
/// follows at either depth, and an empty segment — over every operation of this service that
/// addresses or references such an ARN by a member naming ONE kind of resource
/// ([`ARN_TAKING_OPERATIONS`] less the kind-agnostic tagging and policy surface, which
/// resolves an ARN of any path it is handed). The two neighbouring classes close the
/// boundary on either side: a value that is no ARN at all keeps the syntax clause, and a
/// path that IS whole pairs but names another kind keeps the kind clause.
#[tokio::test]
async fn an_arn_whose_resource_path_is_not_whole_pairs_is_refused_on_its_form() {
    let router = router();
    // A real tree exists throughout, so a refusal is about the value the request carried
    // and not about an empty store.
    let cluster = create_cluster(&router, json!({ "ClusterName": "arn-path-form" })).await;
    let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();

    let id = "7f9ac0b2-4bd5-4e1d-9c3a-11b0e8a5d6f4";
    let other_id = "ABCDEF01-2345-6789-ABCD-EF0123456789";
    let panel = format!("{ARN_PREFIX}controlpanel/{id}");

    // (case, the value under test)
    let paths: Vec<(&str, String)> = vec![
        (
            "a trailing segment past a routing control's pairs",
            format!("{panel}/routingcontrol/{other_id}/extra"),
        ),
        (
            "a trailing segment past a safety rule's pairs",
            format!("{panel}/safetyrule/{other_id}/extra"),
        ),
        (
            "a trailing segment past a top-level resource's pair",
            format!("{ARN_PREFIX}cluster/{id}/extra"),
        ),
        ("a nested type no id follows", format!("{panel}/routingcontrol")),
        ("a top-level type no id follows", format!("{ARN_PREFIX}cluster")),
        (
            "an empty id segment",
            format!("{ARN_PREFIX}controlpanel//routingcontrol/{other_id}"),
        ),
        (
            "an empty type segment",
            format!("{panel}//{other_id}"),
        ),
    ];

    // The operations whose ARN member names ONE kind of resource: every ARN-taking
    // operation bar the kind-agnostic tagging and policy surface, which the crate documents
    // as resolving an ARN whatever path it carries.
    let kind_naming: Vec<&&str> = ARN_TAKING_OPERATIONS
        .iter()
        .filter(|operation| {
            !matches!(
                **operation,
                "ListTagsForResource" | "TagResource" | "UntagResource" | "GetResourcePolicy"
            )
        })
        .collect();

    for operation in &kind_naming {
        for (case, value) in &paths {
            let (status, answer) = with_arn(&router, operation, value).await;
            let expected = invalid_arn_path(value);
            let actual = message(&answer);
            assert_eq!(
                (status, error_code(&answer).as_str(), actual.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {operation} with {case} ({value}): expected 400 ValidationException \
                 {expected:?}, got {status} {answer:?}"
            );
        }
    }

    // The boundary on either side of the form clause, on one operation that addresses a
    // routing control: a value that is no ARN keeps the syntax clause, and a well-formed
    // path of whole pairs naming another kind keeps the kind clause.
    let neighbours: Vec<(&str, String, String)> = vec![
        (
            "a value that is not an ARN at all",
            "not-an-arn".to_string(),
            invalid_arn_format("not-an-arn"),
        ),
        (
            "whole pairs naming a control panel",
            panel.clone(),
            malformed_arn(&panel),
        ),
    ];
    for (case, value, expected) in &neighbours {
        let (status, answer) = with_arn(&router, "DescribeRoutingControl", value).await;
        let actual = message(&answer);
        assert_eq!(
            (status, error_code(&answer).as_str(), actual.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case} ({value}): expected 400 ValidationException {expected:?}, got {status} \
             {answer:?}"
        );
    }

    // Nothing the refused requests named was created, and the cluster they ran against is
    // untouched.
    let listed = listed_cluster_arns(&router).await;
    assert_eq!(
        listed,
        vec![cluster_arn],
        "case after the whole table: expected only the cluster created up front, got {listed:?}"
    );
}

/// The resources a create REFERENCES, every one of them stored, so a refusal in the table
/// below is about the ONE member under test and not about the rest of the request.
struct StoredTree {
    cluster: String,
    panel: String,
    control: String,
}

/// One ARN member a create carries for a resource it REFERENCES: which operation and member
/// it is, the resource path its kind gate admits, and the noun that create's own
/// absent-resource sentence names the kind by.
struct ReferencedMember {
    member: &'static str,
    kind: &'static str,
    noun: &'static str,
}

/// Send the create that `member` belongs to, with `arn` in that member and every OTHER
/// resource it references a stored one of `tree`.
///
/// The routes and the methods are the ones the model binds these creates to
/// (`smithy_query(query="digest")`).
async fn create_referencing(
    router: &MultiServiceRouter,
    member: &str,
    arn: &str,
    tree: &StoredTree,
    name: &str,
) -> (u16, Value) {
    let assertion_config = json!({ "Inverted": false, "Threshold": 1, "Type": "ATLEAST" });
    let gating_config = json!({ "Inverted": false, "Threshold": 1, "Type": "AND" });
    match member {
        "CreateControlPanel.ClusterArn" => {
            let body = json!({ "ClusterArn": arn, "ControlPanelName": name });
            call(router, "POST", "/controlpanel", Some(body)).await
        }
        "CreateRoutingControl.ClusterArn" => {
            let body = json!({
                "ClusterArn": arn,
                "ControlPanelArn": tree.panel,
                "RoutingControlName": name
            });
            call(router, "POST", "/routingcontrol", Some(body)).await
        }
        "CreateRoutingControl.ControlPanelArn" => {
            let body = json!({
                "ClusterArn": tree.cluster,
                "ControlPanelArn": arn,
                "RoutingControlName": name
            });
            call(router, "POST", "/routingcontrol", Some(body)).await
        }
        "CreateSafetyRule.AssertionRule.ControlPanelArn" => {
            let body = json!({
                "AssertionRule": {
                    "AssertedControls": [tree.control],
                    "ControlPanelArn": arn,
                    "Name": name,
                    "RuleConfig": assertion_config,
                    "WaitPeriodMs": 5000
                }
            });
            call(router, "POST", "/safetyrule", Some(body)).await
        }
        "CreateSafetyRule.AssertionRule.AssertedControls" => {
            let body = json!({
                "AssertionRule": {
                    "AssertedControls": [arn],
                    "ControlPanelArn": tree.panel,
                    "Name": name,
                    "RuleConfig": assertion_config,
                    "WaitPeriodMs": 5000
                }
            });
            call(router, "POST", "/safetyrule", Some(body)).await
        }
        "CreateSafetyRule.GatingRule.GatingControls" => {
            let body = json!({
                "GatingRule": {
                    "ControlPanelArn": tree.panel,
                    "GatingControls": [arn],
                    "Name": name,
                    "RuleConfig": gating_config,
                    "TargetControls": [tree.control],
                    "WaitPeriodMs": 5000
                }
            });
            call(router, "POST", "/safetyrule", Some(body)).await
        }
        "CreateSafetyRule.GatingRule.TargetControls" => {
            let body = json!({
                "GatingRule": {
                    "ControlPanelArn": tree.panel,
                    "GatingControls": [tree.control],
                    "Name": name,
                    "RuleConfig": gating_config,
                    "TargetControls": [arn],
                    "WaitPeriodMs": 5000
                }
            });
            call(router, "POST", "/safetyrule", Some(body)).await
        }
        other => panic!("case {other}: this suite builds no request for that member"),
    }
}

/// RULE: every caller-supplied ARN member of this service names a resource of a particular
/// KIND — the one an operation addresses, the resource a list is scoped by, and the parent
/// or the dependency a create references alike — so an ARN whose resource path names
/// another kind of resource is refused as malformed INPUT (`ValidationException` (400),
/// `Malformed Arn <arn>`), ahead of any lookup; the absent-resource sentence a create
/// states for a parent it cannot attach to is reserved for an ARN of the kind that member
/// admits.
///
/// The rows span both dimensions the rule generalises over: every referencing ARN member
/// the three creates carry — the two kinds of parent and the routing controls of both kinds
/// of safety rule — against every way a resource path can fail to name the kind that member
/// admits: each of the other three kinds this service mints, a type it mints none of, a
/// type no id follows, an empty id segment, a path with a further pair appended, and
/// another vendor's ARN carrying one of this service's paths. The row whose path IS the
/// member's kind is the boundary: it stays the create's own absent-resource sentence.
#[tokio::test]
async fn a_create_refuses_a_referenced_arn_of_the_wrong_kind_as_input() {
    let router = router();

    // A whole stored tree, so a refusal is about the member under test and not about an
    // empty store.
    let cluster = create_cluster(&router, json!({ "ClusterName": "kind-gate" })).await;
    let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();
    let panel = create_control_panel(
        &router,
        json!({ "ClusterArn": cluster_arn, "ControlPanelName": "kind-gate-panel" }),
    )
    .await;
    let panel_arn = panel["ControlPanelArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let control = create_routing_control(
        &router,
        json!({
            "ClusterArn": cluster_arn,
            "ControlPanelArn": panel_arn,
            "RoutingControlName": "kind-gate-control"
        }),
    )
    .await;
    let control_arn = control["RoutingControlArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let tree = StoredTree {
        cluster: cluster_arn.clone(),
        panel: panel_arn.clone(),
        control: control_arn.clone(),
    };

    // Ids that are never minted, so no row's ARN resolves to anything whatever its path.
    let id = "00000000-0000-0000-0000-000000000000";
    let other_id = "7f9ac0b2-4bd5-4e1d-9c3a-11b0e8a5d6f4";
    let unstored_panel = format!("{ARN_PREFIX}controlpanel/{id}");

    // (case, the value under test, the resource path's kind — empty for a path that names
    // no kind any of these members admits)
    let values: Vec<(&str, String, &str)> = vec![
        ("a cluster path", format!("{ARN_PREFIX}cluster/{id}"), "cluster"),
        ("a control panel path", unstored_panel.clone(), "controlpanel"),
        (
            "a routing control path",
            format!("{unstored_panel}/routingcontrol/{other_id}"),
            "routingcontrol",
        ),
        (
            "a safety rule path",
            format!("{unstored_panel}/safetyrule/{other_id}"),
            "",
        ),
        (
            "a type this service mints none of",
            format!("{ARN_PREFIX}somethingelse/{id}"),
            "",
        ),
        (
            "a type no id follows",
            format!("{unstored_panel}/routingcontrol"),
            NOT_A_RESOURCE_PATH,
        ),
        (
            "an empty id segment",
            format!("{ARN_PREFIX}controlpanel//routingcontrol/{other_id}"),
            NOT_A_RESOURCE_PATH,
        ),
        (
            "a routing control path with a further trailing segment",
            format!("{unstored_panel}/routingcontrol/{other_id}/extra"),
            NOT_A_RESOURCE_PATH,
        ),
        (
            "a routing control path with a further pair appended",
            format!("{unstored_panel}/routingcontrol/{other_id}/somethingelse/{id}"),
            "",
        ),
        (
            "another vendor's ARN carrying this service's cluster path",
            format!("arn:aws:s3::000000000000:cluster/{id}"),
            "",
        ),
    ];

    // Every ARN member the creates carry for a resource they reference
    // (`smithy_query(query="operation",operation="CreateControlPanel,CreateRoutingControl,
    // CreateSafetyRule")`), with the kind of path each admits.
    let members: &[ReferencedMember] = &[
        ReferencedMember {
            member: "CreateControlPanel.ClusterArn",
            kind: "cluster",
            noun: "Cluster",
        },
        ReferencedMember {
            member: "CreateRoutingControl.ClusterArn",
            kind: "cluster",
            noun: "Cluster",
        },
        ReferencedMember {
            member: "CreateRoutingControl.ControlPanelArn",
            kind: "controlpanel",
            noun: "Control Panel",
        },
        ReferencedMember {
            member: "CreateSafetyRule.AssertionRule.ControlPanelArn",
            kind: "controlpanel",
            noun: "Control Panel",
        },
        ReferencedMember {
            member: "CreateSafetyRule.AssertionRule.AssertedControls",
            kind: "routingcontrol",
            noun: "Routing Control",
        },
        ReferencedMember {
            member: "CreateSafetyRule.GatingRule.GatingControls",
            kind: "routingcontrol",
            noun: "Routing Control",
        },
        ReferencedMember {
            member: "CreateSafetyRule.GatingRule.TargetControls",
            kind: "routingcontrol",
            noun: "Routing Control",
        },
    ];

    for member in members {
        for (case, arn, kind) in &values {
            // The one row whose path names the kind this member admits passes the kind gate
            // and is answered by the lookup: the create's own absent-resource sentence. A
            // path that is not a run of whole `<type>/<id>` pairs at all never reaches the
            // kind gate: it is refused on the ARN's FORM, under the form clause.
            let expected = if *kind == member.kind {
                does_not_exist(member.noun, arn)
            } else if *kind == NOT_A_RESOURCE_PATH {
                invalid_arn_path(arn)
            } else {
                malformed_arn(arn)
            };
            let (status, answer) =
                create_referencing(&router, member.member, arn, &tree, "kind-gate-created").await;
            let actual = message(&answer);
            assert_eq!(
                (status, error_code(&answer).as_str(), actual.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {} with {case} ({arn}): expected 400 ValidationException {expected:?}, got \
                 {status} {answer:?}",
                member.member
            );
        }
    }

    // None of the refused requests stored anything, and the tree they ran against still
    // serves every create whose references are stored resources of the kind each member
    // admits.
    let listed = listed_cluster_arns(&router).await;
    assert_eq!(
        listed,
        vec![cluster_arn.clone()],
        "case after the whole table: expected only the cluster created up front, got {listed:?}"
    );
    let second_panel = create_control_panel(
        &router,
        json!({ "ClusterArn": cluster_arn, "ControlPanelName": "kind-gate-panel-2" }),
    )
    .await;
    assert_eq!(
        second_panel["ClusterArn"],
        json!(cluster_arn),
        "case a create whose parent is a stored cluster: expected it attached to {cluster_arn}, \
         got {second_panel:?}"
    );
    let (status, created) = create_referencing(
        &router,
        "CreateSafetyRule.AssertionRule.AssertedControls",
        &control_arn,
        &tree,
        "kind-gate-rule",
    )
    .await;
    assert_eq!(
        (status, created["AssertionRule"]["ControlPanelArn"].as_str()),
        (200, Some(panel_arn.as_str())),
        "case a rule over a stored routing control ({control_arn}): expected CreateSafetyRule \
         200 in {panel_arn}, got {status} {created:?}"
    );
}

/// The marker every record a ceiling row fills a store with carries in its ARN and name, so
/// a row can tell its own filler from the tree it created through the API.
const FILLER: &str = "ceiling-filler";

/// The error code this service answers a create it has no room for with: the shape the
/// SERVICE models for that condition (`smithy_query(query="shape",
/// shape="ServiceQuotaExceededException")`), whatever one operation's own error list
/// happens to declare.
const QUOTA_CODE: &str = "ServiceQuotaExceededException";

/// The HTTP status that shape's own `smithy.api#httpError` declares, restated here so a
/// change to the class a create states this condition in fails this suite.
const QUOTA_STATUS: u16 = 402;

/// The smallest real tree a ceiling row makes its create against: one cluster, one control
/// panel under it, one routing control under that.
struct Tree {
    cluster_arn: String,
    panel_arn: String,
    control_arn: String,
}

/// One per-kind ceiling of this service: the store it bounds, the create that is refused
/// past it, and the sentence that refusal states.
struct Ceiling {
    label: &'static str,
    /// Fill the store this ceiling bounds up to it, with records that are nobody's
    /// dependents.
    fill: fn(&mut Store),
    /// Give one record back, making room for exactly one more create.
    free: fn(&mut Store),
    /// Whether the store is at its ceiling — the condition the create reads.
    full: fn(&Store) -> bool,
    sentence: String,
    path: &'static str,
    /// The create's body, over the tree the row's own router holds.
    body: fn(&Tree) -> Value,
}

/// A stored record's ARN and name for filler number `n` under `kind`.
fn filler_arn(kind: &str, n: usize) -> String {
    format!("{ARN_PREFIX}{kind}/{FILLER}-{n}")
}

/// A filler control panel's ARN — the parent the routing-control and safety-rule fillers
/// hang under, which no request of this suite names.
fn filler_panel_arn() -> String {
    filler_arn("controlpanel", 0)
}

fn fill_clusters(guard: &mut Store) {
    while !guard.clusters_full() {
        let n = guard.clusters.len();
        let arn = filler_arn("cluster", n);
        let seq = guard.next_seq();
        guard.clusters.insert(
            arn.clone(),
            ClusterRecord {
                seq,
                arn,
                name: format!("{FILLER}-{n}"),
                owner: ACCOUNT.to_string(),
                network_type: "IPV4".to_string(),
                home_region: REGION.to_string(),
                tags: BTreeMap::new(),
                default_control_panel_arn: filler_panel_arn(),
                deploy_due: state::deploy_due(),
            },
        );
    }
}

fn fill_control_panels(guard: &mut Store) {
    while !guard.control_panels_full() {
        let n = guard.control_panels.len();
        let arn = filler_arn("controlpanel", n + 1);
        let seq = guard.next_seq();
        guard.control_panels.insert(
            arn.clone(),
            ControlPanelRecord {
                seq,
                arn,
                cluster_arn: filler_arn("cluster", 0),
                name: format!("{FILLER}-{n}"),
                owner: ACCOUNT.to_string(),
                default_control_panel: false,
                tags: BTreeMap::new(),
                deploy_due: state::deploy_due(),
            },
        );
    }
}

fn fill_routing_controls(guard: &mut Store) {
    while !guard.routing_controls_full() {
        let n = guard.routing_controls.len();
        let arn = format!("{}/routingcontrol/{FILLER}-{n}", filler_panel_arn());
        let seq = guard.next_seq();
        guard.routing_controls.insert(
            arn.clone(),
            RoutingControlRecord {
                seq,
                arn,
                control_panel_arn: filler_panel_arn(),
                cluster_arn: filler_arn("cluster", 0),
                name: format!("{FILLER}-{n}"),
                owner: ACCOUNT.to_string(),
                tags: BTreeMap::new(),
                deploy_due: state::deploy_due(),
                health_check_sequence_number: state::FIRST_HEALTH_CHECK_SEQUENCE_NUMBER,
            },
        );
    }
}

fn fill_safety_rules(guard: &mut Store) {
    while !guard.safety_rules_full() {
        let n = guard.safety_rules.len();
        let arn = format!("{}/safetyrule/{FILLER}-{n}", filler_panel_arn());
        let seq = guard.next_seq();
        guard.safety_rules.insert(
            arn.clone(),
            SafetyRuleRecord {
                seq,
                arn,
                control_panel_arn: filler_panel_arn(),
                name: format!("{FILLER}-{n}"),
                owner: ACCOUNT.to_string(),
                wait_period_ms: 5_000,
                rule_config: RuleConfig {
                    inverted: false,
                    threshold: 1,
                    r#type: "ATLEAST".to_string(),
                },
                controls: SafetyRuleControls::Assertion {
                    asserted_controls: Vec::new(),
                },
                tags: BTreeMap::new(),
                deploy_due: state::deploy_due(),
            },
        );
    }
}

/// Remove one filler record from `keys`-selected store, by the marker every filler carries.
macro_rules! free_filler {
    ($guard:expr, $map:ident) => {{
        let key = $guard
            .$map
            .keys()
            .find(|key| key.contains(FILLER))
            .cloned()
            .expect("a filler record to give back");
        $guard.$map.remove(&key);
    }};
}

fn free_cluster(guard: &mut Store) {
    free_filler!(guard, clusters);
}

fn free_control_panel(guard: &mut Store) {
    free_filler!(guard, control_panels);
}

fn free_routing_control(guard: &mut Store) {
    free_filler!(guard, routing_controls);
}

fn free_safety_rule(guard: &mut Store) {
    free_filler!(guard, safety_rules);
}

/// What a create answers once the per-kind store that would hold the new resource is at its
/// ceiling.
///
/// A ceiling bounds how many resources the account already HOLDS, not anything the request
/// says, so every create of this service refuses it in the service's quota class —
/// `ServiceQuotaExceededException` (402) — where a refusal about the request's own values
/// stays `ValidationException` (400).
///
/// The table spans every create this service declares, and so every per-kind ceiling it
/// enforces, each row stating the sentence its create answers with — restated here from the
/// public ceiling constants rather than read off the handler. Each row fills its store
/// through this service's own state (the seam `tests/all/resource_policy.rs` writes
/// through), so a ceiling of ten thousand costs no API calls, then makes ONE real create
/// through the router, gives one record back and watches the same create succeed: the bound
/// is a ceiling, not a dead end.
#[tokio::test]
async fn a_create_past_a_store_ceiling_is_refused_in_the_quota_class() {
    let rows: Vec<Ceiling> = vec![
        Ceiling {
            label: "CreateCluster past MAX_CLUSTERS",
            fill: fill_clusters,
            free: free_cluster,
            full: Store::clusters_full,
            // This create stores a cluster AND the default control panel it comes with, so
            // its sentence names both ceilings.
            sentence: format!(
                "this account may hold at most {} clusters and {} control panels",
                state::MAX_CLUSTERS,
                state::MAX_CONTROL_PANELS
            ),
            path: "/cluster",
            body: |_tree| json!({ "ClusterName": "one-past-the-ceiling" }),
        },
        Ceiling {
            label: "CreateControlPanel past MAX_CONTROL_PANELS",
            fill: fill_control_panels,
            free: free_control_panel,
            full: Store::control_panels_full,
            sentence: format!(
                "this account may hold at most {} control panels",
                state::MAX_CONTROL_PANELS
            ),
            path: "/controlpanel",
            body: |tree| {
                json!({
                    "ClusterArn": tree.cluster_arn,
                    "ControlPanelName": "one-past-the-ceiling"
                })
            },
        },
        Ceiling {
            label: "CreateRoutingControl past MAX_ROUTING_CONTROLS",
            fill: fill_routing_controls,
            free: free_routing_control,
            full: Store::routing_controls_full,
            sentence: format!(
                "this account may hold at most {} routing controls",
                state::MAX_ROUTING_CONTROLS
            ),
            path: "/routingcontrol",
            body: |tree| {
                json!({
                    "ClusterArn": tree.cluster_arn,
                    "ControlPanelArn": tree.panel_arn,
                    "RoutingControlName": "one-past-the-ceiling"
                })
            },
        },
        Ceiling {
            label: "CreateSafetyRule past MAX_SAFETY_RULES",
            fill: fill_safety_rules,
            free: free_safety_rule,
            full: Store::safety_rules_full,
            sentence: format!(
                "this account may hold at most {} safety rules",
                state::MAX_SAFETY_RULES
            ),
            path: "/safetyrule",
            body: |tree| {
                json!({
                    "AssertionRule": {
                        "AssertedControls": [tree.control_arn],
                        "ControlPanelArn": tree.panel_arn,
                        "Name": "one-past-the-ceiling",
                        "RuleConfig": { "Inverted": false, "Threshold": 1, "Type": "ATLEAST" },
                        "WaitPeriodMs": 5000
                    }
                })
            },
        },
    ];

    for row in rows {
        // Each row gets its own engine: the stores it fills are what the NEXT row's create
        // would otherwise be refused for.
        let (router, engine) = router_with_engine();
        let cluster = create_cluster(&router, json!({ "ClusterName": "ceiling-cluster" })).await;
        let cluster_arn = cluster["ClusterArn"].as_str().unwrap_or_default().to_string();
        let panel = create_control_panel(
            &router,
            json!({ "ClusterArn": cluster_arn, "ControlPanelName": "ceiling-panel" }),
        )
        .await;
        let panel_arn = panel["ControlPanelArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let control = create_routing_control(
            &router,
            json!({
                "ClusterArn": cluster_arn,
                "ControlPanelArn": panel_arn,
                "RoutingControlName": "ceiling-control"
            }),
        )
        .await;
        let tree = Tree {
            cluster_arn,
            panel_arn,
            control_arn: control["RoutingControlArn"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        };

        let store =
            state::service_state(&*engine).expect("the test engine carries this service's state");
        {
            let mut guard = store.lock();
            (row.fill)(&mut guard);
            assert!(
                (row.full)(&guard),
                "case {}: the store must be at its ceiling before the create",
                row.label
            );
        }

        let (status, answer) = call(&router, "POST", row.path, Some((row.body)(&tree))).await;
        let actual = (status, error_code(&answer), message(&answer));
        let expected = (
            QUOTA_STATUS,
            QUOTA_CODE.to_string(),
            row.sentence.clone(),
        );
        assert_eq!(
            actual, expected,
            "case {}: expected {expected:?}, got {actual:?}",
            row.label
        );

        {
            let mut guard = store.lock();
            (row.free)(&mut guard);
            assert!(
                !(row.full)(&guard),
                "case {}: giving one record back must leave room",
                row.label
            );
        }
        let (status, served) = call(&router, "POST", row.path, Some((row.body)(&tree))).await;
        assert_eq!(
            status, 200,
            "case {} after making room: expected the same create served, got {status} {served:?}",
            row.label
        );
    }
}
