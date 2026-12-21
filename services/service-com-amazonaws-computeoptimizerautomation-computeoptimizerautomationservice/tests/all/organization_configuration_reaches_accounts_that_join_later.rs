// SPDX-License-Identifier: CC0-1.0

//! An organization enrollment configuration enables Automation for the affected,
//! opted-in member accounts "INCLUDING ACCOUNTS THAT JOIN LATER".
//!
//! RULE: a stored organization enrollment configuration enables Automation for
//! every member account its target affects that has opted in to Compute
//! Optimizer, resolved against the organization and the opt-ins AS THEY STAND —
//! so an account the organization places at or under the target after the put,
//! and an affected account that opts in to Compute Optimizer after it, are
//! enabled by that configuration exactly as an account that was already both
//! when the put arrived is. "The organization enrollment configuration sets the
//! organization rule mode on the specified account, organizational unit (OU), or
//! organization root and enables Automation for affected member accounts that
//! have opted in to Compute Optimizer, including accounts that join later"
//! (`smithy_query(query="doc",shape="PutOrganizationEnrollmentConfiguration")`),
//! which is what the node the configuration sits on reports: "`All` - An
//! organization enrollment configuration applies and enables Automation for
//! affected member accounts, including accounts that join later"
//! (`smithy_query(query="doc",shape="OrganizationalUnitInfo",member="autoEnrollMemberAccounts")`).
//!
//! The rows span what the rule generalises over: WHICH of the two facts arrives
//! after the put (the organization placing the account, the opt-in, or both, with
//! the already-eligible account as the row the previous behaviour got right),
//! both `OrganizationTargetType`s and the organization root, a target one and two
//! levels above the account, both `OrganizationRuleMode` values, and the two
//! ways an account can fail to be reached — it joins a node no configuration
//! applies to, or it joins the configured node having opted in to nothing.
//!
//! Where each account sits and what it opted in to are PRECONDITIONS written
//! where the services that own them write them — the hierarchy in the
//! Organizations store, the opt-in in Compute Optimizer's — because the
//! Organizations operations that place an account under a node are not
//! implemented yet. Everything the rule is asserted on goes over this service's
//! own wire.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations_state;
use smithy_server_runtime::MultiServiceRouter;

use super::account_association::seed_enrollment;
use super::automation_rule_lifecycle::{call_ok, emulator_with_engine, member, string_member};
use super::organization_configuration_enables_automation::{
    account_target, listed_account, listed_action_ids, organizational_unit_target,
    place_member_account, put, seed_organization, stored_action_ids, Organization, ANY_ALLOWED,
    ENABLED_STATUS, MANAGEMENT_STATUS_REASON, NONE_ALLOWED, NOT_ENABLED_STATUS,
};
use super::organization_configuration_opt_in_restriction::seed_compute_optimizer_opt_in;

/// The member account this suite watches, in the modelled `AccountId` form
/// (`^[0-9]{12}$`) and none of the accounts the seeded organization already
/// holds: the one whose eligibility arrives late.
///
/// `pub(crate)` so the sibling suite about the OTHER half of a configuration
/// reaching such an account watches the same account through the same fixture.
pub(crate) const JOINS_LATER: &str = "666666666666";

/// The `AutoEnrollMemberAccounts` of a node a configuration applies to, from
/// `smithy_query(query="shape",shape="AutoEnrollMemberAccounts")` — spelled out
/// here rather than imported so a wrong value in the implementation cannot make
/// this suite pass.
const AUTO_ENROLL_ALL: &str = "All";

/// Both `RecommendedActionType` values, from
/// `smithy_query(query="shape",shape="RecommendedActionType")`, so a preview
/// naming them selects over the whole of an account's inventory.
const RECOMMENDED_ACTION_TYPES: [&str; 2] =
    ["UpgradeEbsVolumeType", "SnapshotAndDeleteUnattachedEbsVolume"];

/// When the fixture performs one of the two changes that make an account
/// eligible, relative to the put that stores the configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    /// Already done when the put arrives.
    Before,
    /// Done afterwards — the case the documented clause is about.
    After,
    /// Never done at all.
    Never,
}

/// One row: the case name, how the put names its target, the mode it stores,
/// which node the organization places the watched account under and when, when
/// Compute Optimizer records its opt-in, and whether the stored configuration
/// must have enabled Automation for it by the end.
struct Row {
    case: &'static str,
    target_of: fn(&Organization) -> Value,
    mode: &'static str,
    parent_of: fn(&Organization) -> String,
    joins: When,
    opts_in: When,
    enabled: bool,
}

/// The table: each way the account's eligibility can arrive late, against
/// targets at each level of the organization and in both modes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "joins-the-configured-organizational-unit-after-the-put",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.outer.clone(),
            joins: When::After,
            opts_in: When::Before,
            enabled: true,
        },
        Row {
            case: "joins-a-unit-nested-under-the-configured-one-after-the-put",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: NONE_ALLOWED,
            parent_of: |organization| organization.inner.clone(),
            joins: When::After,
            opts_in: When::Before,
            enabled: true,
        },
        Row {
            case: "joins-under-the-configured-organization-root-and-opts-in-after-the-put",
            target_of: |organization| organizational_unit_target(&organization.root),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.root.clone(),
            joins: When::After,
            opts_in: When::After,
            enabled: true,
        },
        Row {
            case: "opts-in-after-the-put-from-inside-the-configured-unit",
            target_of: |organization| organizational_unit_target(&organization.inner),
            mode: NONE_ALLOWED,
            parent_of: |organization| organization.inner.clone(),
            joins: When::Before,
            opts_in: When::After,
            enabled: true,
        },
        Row {
            // The row the one-shot enabling already got right: both facts hold
            // when the put arrives.
            case: "already-affected-and-opted-in-when-the-put-arrives",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.outer.clone(),
            joins: When::Before,
            opts_in: When::Before,
            enabled: true,
        },
        Row {
            // A configuration stored on the ACCOUNT itself, before the
            // organization held that account at all: wherever the organization
            // then places it, the configuration is on the account.
            case: "joins-the-organization-under-a-configuration-on-the-account-itself",
            target_of: |_| account_target(JOINS_LATER),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.sibling.clone(),
            joins: When::After,
            opts_in: When::Before,
            enabled: true,
        },
        Row {
            // Affected by nothing: the configuration sits on a node the account
            // joined no part of.
            case: "joins-a-unit-no-configuration-applies-to",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.sibling.clone(),
            joins: When::After,
            opts_in: When::After,
            enabled: false,
        },
        Row {
            // Affected, but the restrictive clause leaves it out: it has opted
            // in to nothing.
            case: "joins-the-configured-unit-having-opted-in-to-nothing",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.outer.clone(),
            joins: When::After,
            opts_in: When::Never,
            enabled: false,
        },
    ]
}

/// A harness whose organization is seeded WITHOUT the watched account, and whose
/// calling (management) account is opted in with a `statusReason`, so a write to
/// its own enrollment would show.
///
/// The member accounts the organization already holds have opted in to nothing,
/// so nothing enables them either — they are the standing control that a
/// configuration reaches an account through the two facts this suite moves, not
/// through being under the target alone.
pub(crate) fn emulator_without_the_joiner(
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, Organization) {
    let (router, engine) = emulator_with_engine();
    seed_enrollment(
        &engine,
        &state::caller_account_id(),
        ENABLED_STATUS,
        Some(MANAGEMENT_STATUS_REASON),
        None,
    );
    let organization = seed_organization(&engine);
    (router, engine, organization)
}

/// Have the organization place `account_id` under `parent_id`, the way
/// `CreateAccount` or `MoveAccount` would — a write to the store the
/// Organizations control plane owns, which this service only reads.
pub(crate) fn join_organization(
    engine: &Arc<engine::InMemoryEngine>,
    account_id: &str,
    parent_id: &str,
) {
    let organizations = organizations_state::service_state(&**engine)
        .expect("the engine bears the Organizations store");
    let mut guard = organizations.lock();
    let organization_id = guard
        .organization
        .as_ref()
        .expect("the fixture seeded an organization")
        .id
        .clone();
    place_member_account(&mut guard, &organization_id, account_id, parent_id);
}

/// The whole recommended-action inventory an enabled account holds, by id.
fn whole_inventory(account_id: &str) -> Vec<String> {
    state::recommended_action_inventory(account_id)
        .into_iter()
        .map(|(action_id, _)| action_id)
        .collect()
}

/// A stored configuration enables Automation for an account whose eligibility
/// arrives after the put: the account is reported with the enabled status and the
/// configuration's rule mode, and holds the inventory its enrollment's analysis
/// produces — while an account the configuration does not affect, or one that has
/// opted in to nothing, is left exactly where it was.
#[tokio::test]
async fn a_stored_configuration_enables_an_account_whose_eligibility_arrives_later() {
    for row in rows() {
        let case = row.case;
        let (router, engine, organization) = emulator_without_the_joiner();
        let parent = (row.parent_of)(&organization);
        if row.joins == When::Before {
            join_organization(&engine, JOINS_LATER, &parent);
        }
        if row.opts_in == When::Before {
            seed_compute_optimizer_opt_in(&engine, JOINS_LATER);
        }

        put(&router, &(row.target_of)(&organization), row.mode, case).await;

        // Whatever arrives after the put cannot have been enabled BY the put:
        // the account is not yet affected, or not yet opted in.
        if row.joins == When::After || row.opts_in == When::After {
            let at_put_time = stored_action_ids(&engine, JOINS_LATER);
            assert!(
                at_put_time.is_empty(),
                "case {case:?}: at put time {JOINS_LATER} is not yet both affected and opted in, \
                 so the put enabled nothing for it, got {at_put_time:?}"
            );
        }

        if row.joins == When::After {
            join_organization(&engine, JOINS_LATER, &parent);
        }
        if row.opts_in == When::After {
            seed_compute_optimizer_opt_in(&engine, JOINS_LATER);
        }

        let listed = listed_account(&router, JOINS_LATER, case).await;
        let recorded = stored_action_ids(&engine, JOINS_LATER);
        let retrieved = listed_action_ids(&router, JOINS_LATER, case).await;
        if row.enabled {
            let account = listed.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the stored configuration affects {JOINS_LATER} and it has \
                     opted in to Compute Optimizer, so the configuration enables Automation for \
                     it and this service knows it"
                )
            });
            assert_eq!(
                string_member(&account, "status"),
                ENABLED_STATUS,
                "case {case:?}: the configuration enables Automation for {JOINS_LATER}, so its \
                 enrollment status must be {ENABLED_STATUS}, got {account}"
            );
            assert_eq!(
                string_member(&account, "organizationRuleMode"),
                row.mode,
                "case {case:?}: {JOINS_LATER} takes the configuration's mode, got {account}"
            );
            assert_eq!(
                recorded,
                whole_inventory(JOINS_LATER),
                "case {case:?}: an enabled account's resources are analysed, so {JOINS_LATER} \
                 must hold its whole recommended-action inventory, got {recorded:?}"
            );
            // `AnyAllowed` permits organization rules to apply to the account,
            // which is what brings its inventory into the management account's
            // retrieval scope; `NoneAllowed` enables Automation without
            // permitting that, so the same inventory stays outside it.
            let expected = if row.mode == ANY_ALLOWED {
                whole_inventory(JOINS_LATER)
            } else {
                Vec::new()
            };
            assert_eq!(
                retrieved, expected,
                "case {case:?}: with the configuration's mode {:?} the organization retrieves \
                 {expected:?} of {JOINS_LATER}, got {retrieved:?}",
                row.mode
            );
        } else {
            match row.opts_in {
                When::Never => assert!(
                    listed.is_none(),
                    "case {case:?}: {JOINS_LATER} is enrolled in neither service, so it is \
                     reported by nothing, got {listed:?}"
                ),
                _ => {
                    let reported = listed.unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: {JOINS_LATER} is enrolled in Compute Optimizer, so \
                             the listing reports it whatever its Automation enrollment"
                        )
                    });
                    assert_eq!(
                        string_member(&reported, "status"),
                        NOT_ENABLED_STATUS,
                        "case {case:?}: no stored configuration affects {JOINS_LATER}, so nothing \
                         enabled Automation for it, got {reported}"
                    );
                }
            }
            assert!(
                recorded.is_empty(),
                "case {case:?}: an account nothing enabled has no analysed actions, got \
                 {recorded:?}"
            );
            assert!(
                retrieved.is_empty(),
                "case {case:?}: an account nothing enabled has nothing to retrieve, got \
                 {retrieved:?}"
            );
        }

        // The management account is reached by no configuration, whoever joins:
        // its stored enrollment is left exactly as it was, the reason its status
        // carries included.
        let management = listed_account(&router, &state::caller_account_id(), case)
            .await
            .expect("the calling account is opted in, so this service knows it");
        assert_eq!(
            management.get("statusReason").and_then(Value::as_str),
            Some(MANAGEMENT_STATUS_REASON),
            "case {case:?}: a configuration never enables Automation for the management account, \
             so its stored enrollment is untouched, got {management}"
        );
    }
}

/// The node reporting that a configuration "enables Automation for affected
/// member accounts, including accounts that join later" and the account that
/// joined later agree: that account is listed, previewed and automated like any
/// other account the configuration enabled.
#[tokio::test]
async fn an_account_that_joined_later_is_listable_previewable_and_automatable() {
    let case = "joins-the-configured-unit-then-opts-in";
    let (router, engine, organization) = emulator_without_the_joiner();
    put(
        &router,
        &organizational_unit_target(&organization.outer),
        ANY_ALLOWED,
        case,
    )
    .await;
    join_organization(&engine, JOINS_LATER, &organization.inner);
    seed_compute_optimizer_opt_in(&engine, JOINS_LATER);

    // What the node has reported all along, including before the account
    // existed.
    let page = call_ok(
        &router,
        "ListOrganizationalUnits",
        &json!({"organizationalUnitIds": [organization.outer]}),
        case,
    )
    .await;
    let node = member(&page, "organizationalUnits")
        .as_array()
        .and_then(|nodes| nodes.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: the organization holds the unit, got {page}"));
    assert_eq!(
        string_member(&node, "autoEnrollMemberAccounts"),
        AUTO_ENROLL_ALL,
        "case {case:?}: the configuration applies to the node, got {node}"
    );

    let inventory = whole_inventory(JOINS_LATER);
    assert_eq!(
        listed_action_ids(&router, JOINS_LATER, case).await,
        inventory,
        "case {case:?}: the account the configuration enabled has its whole inventory to list"
    );

    let previewed = call_ok(
        &router,
        "ListAutomationRulePreview",
        &json!({
            "ruleType": "OrganizationRule",
            "recommendedActionTypes": RECOMMENDED_ACTION_TYPES,
            "organizationScope": {"accountIds": [JOINS_LATER]},
        }),
        case,
    )
    .await;
    let previewed_ids: Vec<String> = previewed
        .get("previewResults")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|result| string_member(result, "recommendedActionId"))
        .collect();
    assert_eq!(
        previewed_ids, inventory,
        "case {case:?}: an organization rule scoped to the account previews its whole inventory, \
         got {previewed:?}"
    );

    let started = call_ok(
        &router,
        "StartAutomationEvent",
        &json!({"recommendedActionId": inventory[0]}),
        case,
    )
    .await;
    assert_eq!(
        string_member(&started, "recommendedActionId"),
        inventory[0],
        "case {case:?}: the automation is of the action the request named, got {started}"
    );
    let events = call_ok(
        &router,
        "ListAutomationEvents",
        &json!({"filters": [{"name": "AccountId", "values": [JOINS_LATER]}]}),
        case,
    )
    .await;
    assert_eq!(
        member(&events, "automationEvents")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|row| string_member(row, "recommendedActionId"))
            .collect::<Vec<String>>(),
        vec![inventory[0].clone()],
        "case {case:?}: the automation ran in the account the configuration enabled, so its event \
         is reported for that account, got {events}"
    );
}

/// The enablement a stored configuration owes an account that joined later is the
/// SAME whoever asks and however often: it is a function of the configurations,
/// of the organization and of the opt-ins, so one read leaves the next caller the
/// identical row, and which operation looked first changes nothing.
#[tokio::test]
async fn what_the_configuration_owes_does_not_depend_on_who_read_first() {
    let case = "two-reads-of-one-joined-account";
    let (router, engine, organization) = emulator_without_the_joiner();
    put(
        &router,
        &organizational_unit_target(&organization.root),
        ANY_ALLOWED,
        case,
    )
    .await;
    join_organization(&engine, JOINS_LATER, &organization.root);
    seed_compute_optimizer_opt_in(&engine, JOINS_LATER);

    let first = listed_account(&router, JOINS_LATER, case)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the configuration enabled the joined account"));
    let second = listed_account(&router, JOINS_LATER, case).await;
    assert_eq!(
        second.as_ref(),
        Some(&first),
        "case {case:?}: a read must leave the next caller the same row, got {second:?}"
    );

    // The same account, in a harness where a DIFFERENT operation is the first to
    // observe the organization: what it reports, and what the listing then
    // reports, is the same either way.
    let case = "a-different-operation-looks-first";
    let (other_router, other_engine, other_organization) = emulator_without_the_joiner();
    put(
        &other_router,
        &organizational_unit_target(&other_organization.root),
        ANY_ALLOWED,
        case,
    )
    .await;
    join_organization(&other_engine, JOINS_LATER, &other_organization.root);
    seed_compute_optimizer_opt_in(&other_engine, JOINS_LATER);
    assert_eq!(
        listed_action_ids(&other_router, JOINS_LATER, case).await,
        whole_inventory(JOINS_LATER),
        "case {case:?}: the action listing reports the inventory of the account the configuration \
         enabled, whether or not any other operation looked first"
    );
    let listed = listed_account(&other_router, JOINS_LATER, case)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the configuration enabled the joined account"));
    assert_eq!(
        string_member(&listed, "status"),
        string_member(&first, "status"),
        "case {case:?}: the status the configuration owes the account is the same whichever \
         operation observed the organization first, got {listed}"
    );
}
