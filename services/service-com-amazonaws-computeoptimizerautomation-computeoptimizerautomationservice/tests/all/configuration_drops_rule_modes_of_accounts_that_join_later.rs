// SPDX-License-Identifier: CC0-1.0

//! An organization enrollment configuration takes precedence over an earlier
//! association for as long as it is stored, over whichever accounts it covers AT
//! THE TIME — so deleting it restores no association, not even of an account the
//! organization placed under the configured node after the put.
//!
//! RULE: a stored organization enrollment configuration drops the organization
//! rule mode `AssociateAccounts` / `DisassociateAccounts` set on every account it
//! covers, resolved against the organization AS IT STANDS, so that removing the
//! configuration leaves each of those accounts with no mode of its own: the
//! configuration "take[s] precedence over settings made by `AssociateAccounts`
//! and `DisassociateAccounts`"
//! (`smithy_query(query="doc",shape="PutOrganizationEnrollmentConfiguration")`),
//! and after a delete "earlier account associations aren't restored. Affected
//! accounts inherit the organization rule mode from the closest parent that has
//! an organization enrollment configuration, or get None allowed if no parent has
//! one"
//! (`smithy_query(query="doc",shape="DeleteOrganizationEnrollmentConfiguration")`).
//! Being covered is the same continuous reach the ENABLING half of the same
//! configuration has, "including accounts that join later" (same put doc), so two
//! accounts in identical standing when the configuration is deleted — both
//! associated, both under the configured node — answer identically, whether the
//! organization placed them there before or after the put.
//!
//! The rows span what the rule generalises over: WHEN the organization places the
//! account under the configured node (before the put, after it, never), which
//! node the configuration sits on (an OU, an OU nested under the configured one,
//! the organization root, and the account itself — both `OrganizationTargetType`s),
//! and both `OrganizationRuleMode` values. The rows where the account ends up
//! outside the configuration's reach are the control: their association is
//! untouched, so no row passes by dropping every mode in the store.
//!
//! Where each account sits is a PRECONDITION written where the service that owns
//! it writes it — the Organizations store — because the Organizations operations
//! that place an account under a node are not implemented yet. The association,
//! the put, the delete and everything the rule is asserted on go over this
//! service's own wire.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;
use smithy_server_runtime::MultiServiceRouter;

use super::account_association::stored_enrollment;
use super::automation_rule_lifecycle::{call, call_ok, member, string_member};
use super::member_account_association_gate::assert_access_denied;
use super::organization_configuration_enables_automation::{
    account_target, listed_account, organizational_unit_target, put, Organization, ANY_ALLOWED,
    NONE_ALLOWED,
};
use super::organization_configuration_reaches_accounts_that_join_later::{
    emulator_without_the_joiner, join_organization, JOINS_LATER,
};
use super::organization_rule_scope_gate::organization_rule;

/// The one `OrganizationEnrollmentConfigurationType` the model declares
/// (`smithy_query(query="shape",shape="OrganizationEnrollmentConfigurationType")`).
const CONFIGURATION_TYPE: &str = "OrganizationRuleMode";

/// The `OrganizationRuleModeSourceType` values this suite reads, from
/// `smithy_query(query="shape",shape="OrganizationRuleModeSourceType")` — spelled
/// out here rather than imported so a wrong value in the implementation cannot
/// make this suite pass.
const SOURCE_APPLIED: &str = "Applied";
const SOURCE_INHERITED: &str = "Inherited";
const SOURCE_DIRECT: &str = "Direct";
const SOURCE_DEFAULT: &str = "Default";

/// When the organization places the watched account under the node a case's
/// configuration sits on, relative to the put that stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placed {
    /// Already placed when the put arrives.
    Before,
    /// Placed afterwards — the case the documented clause is about.
    After,
    /// Never placed in the organization at all.
    Never,
}

/// One row: the case name, how the put names its target, the mode it stores,
/// which node the organization places the watched account under and when, and
/// whether the configuration COVERS that account by the time it is deleted.
struct Row {
    case: &'static str,
    target_of: fn(&Organization) -> Value,
    mode: &'static str,
    parent_of: fn(&Organization) -> String,
    placed: Placed,
    covered: bool,
}

/// The table: each way an associated account can come to be covered by a stored
/// configuration, against targets at each level of the organization and in both
/// modes, with the accounts the configuration never reaches as the control.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "placed-under-the-configured-unit-after-the-put",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: NONE_ALLOWED,
            parent_of: |organization| organization.outer.clone(),
            placed: Placed::After,
            covered: true,
        },
        Row {
            case: "placed-in-a-unit-nested-under-the-configured-one-after-the-put",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.inner.clone(),
            placed: Placed::After,
            covered: true,
        },
        Row {
            case: "placed-under-the-configured-organization-root-after-the-put",
            target_of: |organization| organizational_unit_target(&organization.root),
            mode: NONE_ALLOWED,
            parent_of: |organization| organization.root.clone(),
            placed: Placed::After,
            covered: true,
        },
        Row {
            // A configuration on the ACCOUNT itself reaches it as the target,
            // wherever the organization then places it.
            case: "a-configuration-on-the-account-itself-and-placed-after-the-put",
            target_of: |_| account_target(JOINS_LATER),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.sibling.clone(),
            placed: Placed::After,
            covered: true,
        },
        Row {
            // The row the one-shot drop already got right: the organization
            // placed the account under the target before the put arrived.
            case: "already-under-the-configured-unit-when-the-put-arrives",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.outer.clone(),
            placed: Placed::Before,
            covered: true,
        },
        Row {
            // Control: the configuration sits on a node the account joined no
            // part of, so it covers that account at no point.
            case: "placed-in-a-unit-no-configuration-applies-to",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.sibling.clone(),
            placed: Placed::After,
            covered: false,
        },
        Row {
            // Control: the organization never holds the account, so no OU and no
            // organization root reaches it.
            case: "never-placed-in-the-organization-at-all",
            target_of: |organization| organizational_unit_target(&organization.root),
            mode: NONE_ALLOWED,
            parent_of: |organization| organization.root.clone(),
            placed: Placed::Never,
            covered: false,
        },
    ]
}

/// The id a case's `OrganizationTarget` names, whichever of the union's two
/// members it is (`smithy_query(query="shape",shape="OrganizationTarget")`).
fn target_id(target: &Value) -> String {
    target
        .get("accountId")
        .or_else(|| target.get("organizationalUnitId"))
        .and_then(Value::as_str)
        .expect("every case names an account or a node as its target")
        .to_string()
}

/// Associate `account_id`, the call that sets its organization rule mode to
/// `AnyAllowed` on the account itself.
async fn associate(router: &MultiServiceRouter, account_id: &str, case: &str) {
    let associated = call_ok(
        router,
        "AssociateAccounts",
        &json!({"accountIds": [account_id]}),
        case,
    )
    .await;
    assert_eq!(
        member(&associated, "accountIds"),
        &json!([account_id]),
        "case {case:?}: the association reports the account it associated, got {associated}"
    );
}

/// Remove the whole configuration stored on `target`.
async fn delete(router: &MultiServiceRouter, target: &Value, case: &str) {
    call_ok(
        router,
        "DeleteOrganizationEnrollmentConfiguration",
        &json!({"target": target, "configurationTypes": [CONFIGURATION_TYPE]}),
        case,
    )
    .await;
}

/// The effective mode and source `ListAccounts` reports for `account_id`.
async fn reported_mode(
    router: &MultiServiceRouter,
    account_id: &str,
    case: &str,
) -> (String, String, Option<String>) {
    let listed = listed_account(router, account_id, case)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: {account_id} has a stored enrollment, so it is listed"));
    let source = member(&listed, "organizationRuleModeSource");
    (
        string_member(&listed, "organizationRuleMode"),
        string_member(source, "sourceType"),
        source
            .get("sourceTargetId")
            .and_then(Value::as_str)
            .map(ToString::to_string),
    )
}

/// Deleting a configuration restores the association of NO account it covered,
/// whether the organization placed that account under the configured node before
/// or after the put — while an account the configuration never covered keeps the
/// mode its association set.
#[tokio::test]
async fn a_delete_restores_no_association_of_an_account_placed_under_the_target_later() {
    for row in rows() {
        let case = row.case;
        // One fresh store per case, so each is judged on the state its own calls
        // put there.
        let (router, engine, organization) = emulator_without_the_joiner();
        let parent = (row.parent_of)(&organization);

        // The association first, as the account's own setting: no organization
        // enrollment configuration applies to it yet, so the call is served.
        associate(&router, JOINS_LATER, case).await;
        let (mode, source, _) = reported_mode(&router, JOINS_LATER, case).await;
        assert_eq!(
            (mode.as_str(), source.as_str()),
            (ANY_ALLOWED, SOURCE_DIRECT),
            "case {case:?}: an association sets {ANY_ALLOWED} on the account itself, so \
             {JOINS_LATER} starts from that setting"
        );

        if row.placed == Placed::Before {
            join_organization(&engine, JOINS_LATER, &parent);
        }
        let target = (row.target_of)(&organization);
        put(&router, &target, row.mode, case).await;
        if row.placed == Placed::After {
            join_organization(&engine, JOINS_LATER, &parent);
        }

        // While the configuration stands, it supplies the mode of every account
        // it covers, ahead of the account's own setting.
        let configured_target = target_id(&target);
        let (mode, source, source_target) = reported_mode(&router, JOINS_LATER, case).await;
        let (expected_mode, expected_source, expected_source_target) = match (
            row.covered,
            configured_target == JOINS_LATER,
        ) {
            (true, true) => (row.mode, SOURCE_APPLIED, Some(configured_target.clone())),
            (true, false) => (row.mode, SOURCE_INHERITED, Some(configured_target.clone())),
            (false, _) => (ANY_ALLOWED, SOURCE_DIRECT, None),
        };
        assert_eq!(
            (mode.as_str(), source.as_str(), source_target.clone()),
            (expected_mode, expected_source, expected_source_target.clone()),
            "case {case:?}: with the configuration stored, {JOINS_LATER} (covered: {}) must \
             report {expected_mode} from {expected_source} {expected_source_target:?}",
            row.covered
        );

        delete(&router, &target, case).await;

        // The documented sentence: the association is not restored. An account
        // the configuration covered has no mode of its own left, so it is at the
        // default; one it never covered still carries what its association set.
        let (expected_mode, expected_source, expected_stored) = if row.covered {
            (NONE_ALLOWED, SOURCE_DEFAULT, None)
        } else {
            (ANY_ALLOWED, SOURCE_DIRECT, Some(ANY_ALLOWED))
        };
        let (mode, source, source_target) = reported_mode(&router, JOINS_LATER, case).await;
        assert_eq!(
            (mode.as_str(), source.as_str()),
            (expected_mode, expected_source),
            "case {case:?}: once the configuration is gone, {JOINS_LATER} (covered: {}) must \
             report {expected_mode} from {expected_source}, got {mode} from {source}",
            row.covered
        );
        assert_eq!(
            source_target, None,
            "case {case:?}: no target carries a configuration to name once it is deleted, got \
             {source_target:?}"
        );
        let stored = stored_enrollment(&engine, JOINS_LATER);
        assert_eq!(
            stored.organization_rule_mode.as_deref(),
            expected_stored,
            "case {case:?}: {JOINS_LATER} (covered: {}) must carry the organization rule mode \
             {expected_stored:?} of its own, got {stored:?}",
            row.covered
        );

        // The delete leaves Automation enabled for the account either way:
        // "Automation stays enabled for affected accounts".
        assert_eq!(
            stored.status,
            state::ENROLLED_STATUS,
            "case {case:?}: Automation stays enabled for {JOINS_LATER}, got {stored:?}"
        );
    }
}

/// The account whose association the delete did not restore is not reachable
/// again either: no automation may be initiated in it and no organization rule
/// may be scoped to it, exactly as for an account the configured node already
/// held — while an account the configuration never covered stays reachable.
#[tokio::test]
async fn an_account_whose_mode_the_configuration_dropped_is_not_reachable_after_the_delete() {
    let case = "placed-under-the-configured-unit-after-the-put";
    let (router, engine, organization) = emulator_without_the_joiner();
    let target = organizational_unit_target(&organization.outer);

    associate(&router, JOINS_LATER, case).await;
    put(&router, &target, ANY_ALLOWED, case).await;
    join_organization(&engine, JOINS_LATER, &organization.inner);

    // The inventory the association's enablement analysed, which is what an
    // automation in that account is started from.
    let inventory: Vec<String> = state::recommended_action_inventory(JOINS_LATER)
        .into_iter()
        .map(|(action_id, _)| action_id)
        .collect();
    assert!(
        inventory.len() > 1,
        "case {case:?}: the account's inventory must span more than one action, so the same \
         action is not automated twice, got {inventory:?}"
    );

    // While the `AnyAllowed` configuration stands, the account is reachable.
    let (status, body) = call(
        &router,
        "StartAutomationEvent",
        &json!({"recommendedActionId": inventory[0]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the configuration permits organization rules to apply to {JOINS_LATER}, \
         so an automation is initiated there, got {status} and {body}"
    );
    call_ok(
        &router,
        "CreateAutomationRule",
        &organization_rule("while-configured", Some(&[JOINS_LATER.to_string()])),
        case,
    )
    .await;

    delete(&router, &target, case).await;

    // With the association not restored, the account is back outside the
    // caller's reach: the same refusal an account that was never associated
    // gets.
    assert_access_denied(
        call(
            &router,
            "StartAutomationEvent",
            &json!({"recommendedActionId": inventory[1]}),
        )
        .await,
        case,
    );
    assert_access_denied(
        call(
            &router,
            "CreateAutomationRule",
            &organization_rule("after-the-delete", Some(&[JOINS_LATER.to_string()])),
        )
        .await,
        case,
    );

    // The control, in the same store: an account the configuration never covered
    // keeps the association it was given, so it stays reachable throughout.
    let case = "an-account-the-configuration-never-covered";
    let control = "777777777777";
    associate(&router, control, case).await;
    let control_inventory: Vec<String> = state::recommended_action_inventory(control)
        .into_iter()
        .map(|(action_id, _)| action_id)
        .collect();
    let (status, body) = call(
        &router,
        "StartAutomationEvent",
        &json!({"recommendedActionId": control_inventory[0]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {control} carries the mode its association set, so an automation is \
         initiated there, got {status} and {body}"
    );
}
