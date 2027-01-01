// SPDX-License-Identifier: CC0-1.0

//! WHAT an operation of this service applies when it observes the organization:
//! BOTH halves of every stored organization enrollment configuration, not the
//! enabling one alone.
//!
//! RULE: every call that observes the organization brings the stored organization
//! enrollment configurations up to date with the organization and the opt-ins as
//! they then stand, which enables Automation for every affected member account
//! that has opted in to Compute Optimizer AND drops the organization rule mode an
//! association set on every account those configurations cover — a configuration
//! "enables Automation for affected member accounts that have opted in to Compute
//! Optimizer, including accounts that join later" and
//! "take[s] precedence over settings made by `AssociateAccounts` and
//! `DisassociateAccounts`"
//! (`smithy_query(query="doc",shape="PutOrganizationEnrollmentConfiguration")`),
//! and after a delete "earlier account associations aren't restored"
//! (`smithy_query(query="doc",shape="DeleteOrganizationEnrollmentConfiguration")`),
//! so the mode is dropped rather than shadowed. Both writes were owed from the
//! instant the account became affected, whether or not anybody called, so
//! whichever call observes next performs them — including one whose own answer is
//! computed from the very field the second half removes.
//!
//! The rows span what the rule generalises over: WHICH operation observes, over
//! every kind of call that does — the two membership writes, the configuration
//! put, the two rule writes, the automation-event write, the enrollment reader and
//! every listing — with the one listing that observes nothing
//! (`ListOrganizationEnrollmentConfigurations`, which reports the stored
//! configurations themselves) as the control, so no row passes by applying the
//! halves somewhere else. Every row is judged on BOTH halves at once, in one
//! store: an account whose mode the configuration must take away, and another
//! whose enablement it must materialise. A third account, covered by no
//! configuration, keeps the mode its association set in every row, so no row
//! passes by dropping every mode in the store.
//!
//! `DeleteOrganizationEnrollmentConfiguration` is the one observing call left out
//! here: it removes the configuration it applies, so both halves under it are
//! asserted in [`crate::delete_applies_the_configuration_it_removes`].
//!
//! Each case reads the store WHERE THE HANDLERS WRITE IT around the call under
//! test, never over the wire, because every wire read of this service observes the
//! organization too and would be the call that applied the configuration instead
//! of the one under test.
//!
//! Where each account sits and what it opted in to are PRECONDITIONS written where
//! the services that own them write them — the hierarchy in the Organizations
//! store, the opt-in in Compute Optimizer's — because the Organizations operations
//! that place an account under a node are not implemented yet. Everything the rule
//! is asserted on is driven over this service's own wire.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::account_association::stored_enrollment;
use super::automation_rule_lifecycle::{call, call_ok, create_rule, error_code, minimal_rule};
use super::configuration_drops_rule_modes_of_accounts_that_join_later::associate;
use super::organization_configuration_enables_automation::{
    account_target, organizational_unit_target, put, stored_action_ids, Organization, ANY_ALLOWED,
    ENABLED_STATUS, NONE_ALLOWED, NOT_ENABLED_STATUS, OUTSIDE_THE_ORGANIZATION, UNDER_OUTER,
    UNDER_SIBLING,
};
use super::organization_configuration_opt_in_restriction::seed_compute_optimizer_opt_in;
use super::organization_configuration_reaches_accounts_that_join_later::{
    emulator_without_the_joiner, join_organization, whole_inventory, JOINS_LATER,
};

/// Both `RecommendedActionType` values, from
/// `smithy_query(query="shape",shape="RecommendedActionType")`, so a preview
/// naming them selects over the whole of an account's inventory.
const RECOMMENDED_ACTION_TYPES: [&str; 2] =
    ["UpgradeEbsVolumeType", "SnapshotAndDeleteUnattachedEbsVolume"];

/// A preview request for the calling account's own rule type: `organizationScope`
/// is documented as not to be specified for `AccountRule`, so this names none.
fn account_rule_preview() -> Value {
    json!({
        "ruleType": "AccountRule",
        "recommendedActionTypes": RECOMMENDED_ACTION_TYPES,
    })
}

/// What a row's request is built from: the rule the fixture created before the
/// configuration was stored, and one recommended action of the account no
/// configuration covers — the only resources of this service a request can name
/// that exist before the call under test.
struct Fixture {
    rule_arn: String,
    rule_revision: i64,
    uncovered_action_id: String,
}

/// One row: the case name, the operation, how its request is built, and whether
/// that operation observes the organization and so owes both writes.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: fn(&Fixture) -> Value,
    observes_the_organization: bool,
}

/// Every kind of call that observes the organization, with the listing that
/// observes nothing as the control.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The operation whose own answer is computed from the field the
            // second half removes.
            case: "associate-accounts",
            operation: "AssociateAccounts",
            request: |_| json!({"accountIds": [OUTSIDE_THE_ORGANIZATION]}),
            observes_the_organization: true,
        },
        Row {
            case: "disassociate-accounts",
            operation: "DisassociateAccounts",
            request: |_| json!({"accountIds": [OUTSIDE_THE_ORGANIZATION]}),
            observes_the_organization: true,
        },
        Row {
            // A put of an unrelated configuration: it applies every stored
            // configuration, not only the one it writes.
            case: "put-organization-enrollment-configuration",
            operation: "PutOrganizationEnrollmentConfiguration",
            request: |_| json!({
                "target": account_target(OUTSIDE_THE_ORGANIZATION),
                "organizationRuleMode": NONE_ALLOWED,
            }),
            observes_the_organization: true,
        },
        Row {
            case: "create-automation-rule",
            operation: "CreateAutomationRule",
            request: |_| minimal_rule("created-while-a-configuration-stands"),
            observes_the_organization: true,
        },
        Row {
            case: "update-automation-rule",
            operation: "UpdateAutomationRule",
            request: |fixture| json!({
                "ruleArn": fixture.rule_arn,
                "ruleRevision": fixture.rule_revision,
                "status": "Inactive",
            }),
            observes_the_organization: true,
        },
        Row {
            case: "start-automation-event",
            operation: "StartAutomationEvent",
            request: |fixture| json!({"recommendedActionId": fixture.uncovered_action_id}),
            observes_the_organization: true,
        },
        Row {
            case: "get-enrollment-configuration",
            operation: "GetEnrollmentConfiguration",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-accounts",
            operation: "ListAccounts",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-organizational-units",
            operation: "ListOrganizationalUnits",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-recommended-actions",
            operation: "ListRecommendedActions",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-recommended-action-summaries",
            operation: "ListRecommendedActionSummaries",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-automation-events",
            operation: "ListAutomationEvents",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-automation-event-summaries",
            operation: "ListAutomationEventSummaries",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-automation-rule-preview",
            operation: "ListAutomationRulePreview",
            request: |_| account_rule_preview(),
            observes_the_organization: true,
        },
        Row {
            case: "list-automation-rule-preview-summaries",
            operation: "ListAutomationRulePreviewSummaries",
            request: |_| account_rule_preview(),
            observes_the_organization: true,
        },
        Row {
            // The control: it reports the stored configurations themselves and
            // resolves nothing through the organization, so it owes neither half
            // and leaves both to whoever observes next.
            case: "list-organization-enrollment-configurations",
            operation: "ListOrganizationEnrollmentConfigurations",
            request: |_| json!({}),
            observes_the_organization: false,
        },
    ]
}

/// What the store holds for the three accounts a case watches, read where the
/// handlers write it.
#[derive(Debug, PartialEq, Eq)]
struct Watched {
    /// The organization rule mode of its own carried by the associated account
    /// the configuration came to cover: what the dropping half takes away.
    covered_mode: Option<String>,
    /// That same account's enrollment status: the dropping half takes the mode,
    /// never the enablement.
    covered_status: String,
    /// The enrollment status of the affected account that opted in after the
    /// put: what the enabling half grants.
    eligible_status: String,
    /// That account's analysed inventory, the second half of what enabling
    /// Automation for an account consists of.
    eligible_inventory: Vec<String>,
    /// The mode of its own carried by the associated account no configuration
    /// covers: untouched by either half.
    uncovered_mode: Option<String>,
}

fn watched(engine: &Arc<engine::InMemoryEngine>) -> Watched {
    let covered = stored_enrollment(engine, JOINS_LATER);
    let eligible = stored_enrollment(engine, UNDER_OUTER);
    Watched {
        covered_mode: covered.organization_rule_mode,
        covered_status: covered.status,
        eligible_status: eligible.status,
        eligible_inventory: stored_action_ids(engine, UNDER_OUTER),
        uncovered_mode: stored_enrollment(engine, UNDER_SIBLING).organization_rule_mode,
    }
}

/// The store with both halves still owed: an associated account the
/// configuration has come to cover still carries the mode its association set,
/// and the affected account that has just opted in is enabled by nothing.
fn both_halves_owed() -> Watched {
    Watched {
        covered_mode: Some(ANY_ALLOWED.to_string()),
        covered_status: ENABLED_STATUS.to_string(),
        eligible_status: NOT_ENABLED_STATUS.to_string(),
        eligible_inventory: Vec::new(),
        uncovered_mode: Some(ANY_ALLOWED.to_string()),
    }
}

/// The store with both halves applied: the covered account has no mode of its own
/// left and stays enabled, and the eligible account is enabled with its whole
/// inventory analysed.
fn both_halves_applied() -> Watched {
    Watched {
        covered_mode: None,
        covered_status: ENABLED_STATUS.to_string(),
        eligible_status: ENABLED_STATUS.to_string(),
        eligible_inventory: whole_inventory(UNDER_OUTER),
        uncovered_mode: Some(ANY_ALLOWED.to_string()),
    }
}

/// Put one store in the state every case starts from, and answer the resources a
/// row's request can name.
///
/// In order: two accounts are associated, so each carries a mode of its own; a
/// rule is created while no configuration is stored, so creating it applies
/// nothing; the configuration is stored on the outer OU, which at that moment
/// covers neither watched account's eligibility; and only THEN do the two facts
/// arrive that make both halves due — one account joins a unit nested under the
/// configured one, and another the configured OU already held opts in to Compute
/// Optimizer.
async fn owed_by_a_stored_configuration(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    organization: &Organization,
    case: &str,
) -> Fixture {
    associate(router, JOINS_LATER, case).await;
    associate(router, UNDER_SIBLING, case).await;

    let (rule_arn, rule_revision) = create_rule(
        router,
        "created-before-the-configuration",
        "Active",
        &json!([]),
        case,
    )
    .await;

    put(
        router,
        &organizational_unit_target(&organization.outer),
        ANY_ALLOWED,
        case,
    )
    .await;

    join_organization(engine, JOINS_LATER, &organization.inner);
    seed_compute_optimizer_opt_in(engine, UNDER_OUTER);

    let uncovered_action_id = whole_inventory(UNDER_SIBLING)
        .into_iter()
        .next()
        .expect("an associated account's resources are analysed, so it holds an inventory");
    Fixture {
        rule_arn,
        rule_revision,
        uncovered_action_id,
    }
}

/// Every operation that observes the organization applies both halves of the
/// stored configurations as it does so: the account the configuration came to
/// cover loses the organization rule mode its association set while keeping its
/// enablement, and the affected account that opted in afterwards gains that
/// enablement — while the account no configuration covers keeps its own mode, and
/// the one listing that observes nothing leaves both halves to the next caller.
#[tokio::test]
async fn an_observation_applies_both_halves_of_every_stored_configuration() {
    for row in rows() {
        let case = row.case;
        // One fresh store per row, so each row is judged on its own calls.
        let (router, engine, organization) = emulator_without_the_joiner();
        let fixture = owed_by_a_stored_configuration(&router, &engine, &organization, case).await;

        let before = watched(&engine);
        assert_eq!(
            before,
            both_halves_owed(),
            "case {case:?}: both halves fall due only once the two facts above arrive, and nothing \
             has observed the organization since, so the store must hold {:?}, got {before:?}",
            both_halves_owed()
        );

        call_ok(&router, row.operation, &(row.request)(&fixture), case).await;

        let after = watched(&engine);
        let expected = if row.observes_the_organization {
            both_halves_applied()
        } else {
            both_halves_owed()
        };
        assert_eq!(
            after, expected,
            "case {case:?}: {} observes the organization: {}, so the store must hold \
             {expected:?}, got {after:?}",
            row.operation, row.observes_the_organization
        );
    }
}

/// The two writes are a function of the stored configurations and of the two
/// sibling stores alone, never of the call's own outcome: an `AssociateAccounts`
/// REFUSED because the request names an account a configuration applies to has
/// applied both halves all the same, the observation standing ahead of that
/// refusal — and the answer the operation computes from the store afterwards
/// reports no account whose mode the drop took away.
#[tokio::test]
async fn a_refused_association_applies_them_too() {
    let case = "an-association-of-an-account-a-configuration-covers";
    let (router, engine, organization) = emulator_without_the_joiner();
    owed_by_a_stored_configuration(&router, &engine, &organization, case).await;

    // The request names the account the configuration came to cover, which is
    // exactly what this operation refuses.
    let (status, body) = call(
        &router,
        "AssociateAccounts",
        &json!({"accountIds": [JOINS_LATER]}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a request naming an account a configuration applies to is rejected, got \
         {status} and {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValueException",
        "case {case:?}: the rejection is the operation's own client-input error, got {body}"
    );

    let after = watched(&engine);
    assert_eq!(
        after,
        both_halves_applied(),
        "case {case:?}: the observation that precedes the refusal applied what the configuration \
         already owed, so the store must hold {:?}, got {after:?}",
        both_halves_applied()
    );

    // And the operation answers from that store: the account it would have
    // associated is covered, so a served call naming it alongside an account no
    // configuration covers is refused as a whole, while the uncovered account on
    // its own is still answered as associated.
    let answered = call_ok(
        &router,
        "AssociateAccounts",
        &json!({"accountIds": [UNDER_SIBLING]}),
        case,
    )
    .await;
    assert_eq!(
        answered.get("accountIds"),
        Some(&json!([UNDER_SIBLING])),
        "case {case:?}: {UNDER_SIBLING} is covered by no configuration, so the store reports it \
         associated, got {answered}"
    );
}
