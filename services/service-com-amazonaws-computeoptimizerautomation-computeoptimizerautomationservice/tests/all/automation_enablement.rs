// SPDX-License-Identifier: CC0-1.0

//! ENABLING the Automation feature for one account, through EVERY operation that
//! enables it.
//!
//! RULE: whichever operation enables Automation for an account, the account is
//! left with the same two facts — its enrollment reports the enabled status and
//! carries no `statusReason` (the reason belongs to the status it explained), and
//! the recommended actions the analysis that enrollment starts produces are
//! recorded for it — and the account's `lastUpdatedTimestamp` moves only when
//! that write changed something, so a repeat of the enabling call stamps
//! nothing and records no second inventory.
//!
//! The three documented enablers are the rows: "Active - Enables the Automation
//! feature for your account"
//! (`smithy_query(query="doc",shape="UpdateEnrollmentConfigurationRequest",member="status")`),
//! an association that "automatically enables the Automation feature" for a
//! member account
//! (`smithy_query(query="doc",shape="AssociateAccounts")`), and a configuration
//! that "enables Automation for affected member accounts that have opted in to
//! Compute Optimizer"
//! (`smithy_query(query="doc",shape="PutOrganizationEnrollmentConfiguration")`).
//! Each row starts from a DIFFERENT account in a non-enabled status that carries
//! a reason, so what the enabling write changes is observable.
//!
//! Every enabling call and every read-back goes over the wire — an awsJson1_0
//! `POST /` through the same
//! [`MultiServiceRouter`](smithy_server_runtime::MultiServiceRouter) the emulator
//! binary mounts — through the harness `automation_rule_lifecycle` owns; the
//! store is read only where the enabling write lands, and written only for a
//! precondition no operation of this API can establish.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;
use smithy_server_runtime::MultiServiceRouter;

use super::account_association::{seed_enrollment, stored_enrollment};
use super::automation_rule_lifecycle::{call_ok, emulator_with_engine, string_member};
use super::organization_configuration_enables_automation::{
    emulator_with_an_organization, listed_account, organizational_unit_target, put,
    stored_action_ids, ANY_ALLOWED, ENABLED_STATUS, NONE_ALLOWED, UNDER_INNER,
};
use super::recommended_action_inventory::listed_actions;

/// The status each row's account is in BEFORE the enabling call, from
/// `smithy_query(query="shape",shape="EnrollmentStatus")`: a status the account
/// is NOT enabled under, which an enabling write therefore has to change.
const PRIOR_STATUS: &str = "Failed";

/// The `statusReason` that explained [`PRIOR_STATUS`], so that dropping it is
/// observable.
const PRIOR_REASON: &str = "the opt-in did not complete";

/// The member account the association row enables, in the model's `AccountId`
/// form (`^[0-9]{12}$`), and not the calling account.
const ASSOCIATED_MEMBER: &str = "121212121212";

/// An instant well in the past, written over an account's stored update instant
/// before the REPEAT of an enabling call: a repeat that re-stamped the
/// configuration would replace it with the call's own instant, so the stale one
/// standing is what "stamped only when the write changed something" means.
fn stale_instant() -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_secs(1_000_000_000)
}

/// Which operation a row enables its account through.
#[derive(Clone, Copy, Debug)]
enum EnablingCall {
    /// `UpdateEnrollmentConfiguration` on the calling account's own enrollment.
    OwnOptIn,
    /// `AssociateAccounts` naming a member account.
    Association,
    /// `PutOrganizationEnrollmentConfiguration` over an OU the account sits in.
    OrganizationConfiguration,
}

/// One row's harness: the mounted router, the engine its store lives in, the
/// account the row enables and, for the organization row, the target the put
/// names.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    account_id: String,
    target: Value,
}

/// Build the harness for `enabling`, with the account the row is about in
/// [`PRIOR_STATUS`] and carrying [`PRIOR_REASON`].
///
/// The prior enrollment is a PRECONDITION written where the handlers write it:
/// no operation of this API sets another account's status, and `Failed` "cannot
/// be used to update the enrollment status of an account" at all.
fn harness(enabling: EnablingCall) -> Harness {
    match enabling {
        EnablingCall::OwnOptIn => {
            let (router, engine) = emulator_with_engine();
            let account_id = state::caller_account_id();
            seed_enrollment(&engine, &account_id, PRIOR_STATUS, Some(PRIOR_REASON), None);
            Harness {
                router,
                engine,
                account_id,
                target: Value::Null,
            }
        }
        EnablingCall::Association => {
            let (router, engine) = emulator_with_engine();
            seed_enrollment(
                &engine,
                ASSOCIATED_MEMBER,
                PRIOR_STATUS,
                Some(PRIOR_REASON),
                None,
            );
            Harness {
                router,
                engine,
                account_id: ASSOCIATED_MEMBER.to_string(),
                target: Value::Null,
            }
        }
        EnablingCall::OrganizationConfiguration => {
            let (router, engine, organization) = emulator_with_an_organization();
            seed_enrollment(&engine, UNDER_INNER, PRIOR_STATUS, Some(PRIOR_REASON), None);
            let target = organizational_unit_target(&organization.inner);
            Harness {
                router,
                engine,
                account_id: UNDER_INNER.to_string(),
                target,
            }
        }
    }
}

/// Enable Automation for `harness`'s account the way `enabling` names, over the
/// wire.
async fn enable(harness: &Harness, enabling: EnablingCall, case: &str) {
    match enabling {
        EnablingCall::OwnOptIn => {
            let answer = call_ok(
                &harness.router,
                "UpdateEnrollmentConfiguration",
                &json!({"status": ENABLED_STATUS}),
                case,
            )
            .await;
            assert_eq!(
                string_member(&answer, "status"),
                ENABLED_STATUS,
                "case {case:?}: the opt-in must report the status it stored, got {answer}"
            );
        }
        EnablingCall::Association => {
            call_ok(
                &harness.router,
                "AssociateAccounts",
                &json!({"accountIds": [harness.account_id]}),
                case,
            )
            .await;
        }
        EnablingCall::OrganizationConfiguration => {
            put(&harness.router, &harness.target, ANY_ALLOWED, case).await;
        }
    }
}

/// The whole recommended-action inventory of `account_id`, as the ids the
/// analysis produces for it in analysis order.
fn whole_inventory(account_id: &str) -> Vec<String> {
    state::recommended_action_inventory(account_id)
        .into_iter()
        .map(|(action_id, _)| action_id)
        .collect()
}

/// The `recommendedActionId`s `ListRecommendedActions` reports for
/// `account_id`, walked to the end so no case depends on a page size.
async fn listed_action_ids(
    router: &MultiServiceRouter,
    account_id: &str,
    case: &str,
) -> Vec<String> {
    listed_actions(
        router,
        &json!({"filters": [{"name": "AccountId", "values": [account_id]}]}),
        case,
    )
    .await
    .iter()
    .map(|action| string_member(action, "recommendedActionId"))
    .collect()
}

/// Put `account_id`'s stored update instant at `at`.
///
/// A test PRECONDITION for the repeat cases: it makes "a repeat stamps nothing"
/// an assertion about a value no call of the repeat could have produced.
fn set_update_instant(
    engine: &Arc<engine::InMemoryEngine>,
    account_id: &str,
    at: ::aws_smithy_types::DateTime,
) {
    let service_state =
        state::service_state(&**engine).expect("the engine bears this service's state");
    let mut guard = service_state.lock();
    let enrollment = guard
        .enrollments
        .get_mut(account_id)
        .expect("the enabling call stored this account's enrollment");
    enrollment.last_updated_timestamp = Some(at);
}

/// One row: the case name, the operation that enables the account, and the
/// `OrganizationRuleMode` the enabled account reports afterwards — the
/// association's own fact, which only that path records.
type EnablingRow = (&'static str, EnablingCall, &'static str);

/// Every operation that enables Automation for an account leaves the same two
/// facts about it — the enabled status with no reason, and the account's whole
/// analysed inventory — and a repeat of the enabling call changes nothing at
/// all.
#[tokio::test]
async fn every_operation_that_enables_automation_writes_the_same_two_facts() {
    let rows: [EnablingRow; 3] = [
        ("own-opt-in", EnablingCall::OwnOptIn, NONE_ALLOWED),
        ("association", EnablingCall::Association, ANY_ALLOWED),
        (
            "organization-configuration",
            EnablingCall::OrganizationConfiguration,
            ANY_ALLOWED,
        ),
    ];

    for (case, enabling, expected_mode) in rows {
        let harness = harness(enabling);
        let account_id = harness.account_id.clone();
        let inventory = whole_inventory(&account_id);

        // The precondition: not enabled, explained by a reason, and nothing of
        // the account's analysis recorded.
        let before = stored_enrollment(&harness.engine, &account_id);
        assert_eq!(
            before.status, PRIOR_STATUS,
            "case {case:?}: the row must start from a status the account is not enabled under, \
             got {before:?}"
        );
        assert_eq!(
            before.status_reason.as_deref(),
            Some(PRIOR_REASON),
            "case {case:?}: the row must start from a status that carries a reason, got {before:?}"
        );
        assert!(
            stored_action_ids(&harness.engine, &account_id).is_empty(),
            "case {case:?}: the row must start with none of {account_id}'s analysis recorded, got \
             {:?}",
            stored_action_ids(&harness.engine, &account_id)
        );

        enable(&harness, enabling, case).await;

        // Fact one: the enrollment reports the enabled status, and the reason
        // that explained the status it was in is gone.
        let stored = stored_enrollment(&harness.engine, &account_id);
        assert_eq!(
            stored.status,
            state::ENROLLED_STATUS,
            "case {case:?}: the call must enable Automation for {account_id}, got {stored:?}"
        );
        assert_eq!(
            stored.status_reason, None,
            "case {case:?}: the reason belongs to the status it explained, and {account_id} is \
             now enabled, got {stored:?}"
        );
        assert!(
            stored.last_updated_timestamp.is_some(),
            "case {case:?}: the call changed {account_id}'s configuration, so it is stamped, got \
             {stored:?}"
        );
        // Fact two: the whole inventory the account's analysis produces.
        let recorded = stored_action_ids(&harness.engine, &account_id);
        assert_eq!(
            recorded, inventory,
            "case {case:?}: an enabled account holds the recommended actions its analysis \
             produces, got {recorded:?}"
        );

        // Both facts read back over the wire.
        let row = listed_account(&harness.router, &account_id, case)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: an enabled account must be reported by this service")
            });
        assert_eq!(
            string_member(&row, "status"),
            ENABLED_STATUS,
            "case {case:?}: the enabled status must be reported, got {row}"
        );
        assert_eq!(
            row.get("statusReason"),
            None,
            "case {case:?}: an enabled account reports no reason, got {row}"
        );
        assert_eq!(
            string_member(&row, "organizationRuleMode"),
            expected_mode,
            "case {case:?}: enabling Automation must not change which rule mode {account_id} \
             reports, got {row}"
        );
        let listed = listed_action_ids(&harness.router, &account_id, case).await;
        assert_eq!(
            listed, inventory,
            "case {case:?}: the listing reports exactly the inventory the enabling call recorded, \
             got {listed:?}"
        );

        // A REPEAT of the same enabling call changes nothing: the account is
        // already enabled, so the stale instant written over its stamp stands
        // and no action is recorded twice.
        set_update_instant(&harness.engine, &account_id, stale_instant());
        enable(&harness, enabling, &format!("{case}-repeat")).await;
        let repeated = stored_enrollment(&harness.engine, &account_id);
        assert_eq!(
            repeated.last_updated_timestamp,
            Some(stale_instant()),
            "case {case:?}: a repeat of the enabling call changed nothing, so it must stamp \
             nothing, got {repeated:?}"
        );
        assert_eq!(
            repeated.status,
            state::ENROLLED_STATUS,
            "case {case:?}: the account stays enabled, got {repeated:?}"
        );
        assert_eq!(
            repeated.status_reason, None,
            "case {case:?}: the account stays without a reason, got {repeated:?}"
        );
        assert_eq!(
            stored_action_ids(&harness.engine, &account_id),
            inventory,
            "case {case:?}: the inventory is recorded once, not once per enabling call, got {:?}",
            stored_action_ids(&harness.engine, &account_id)
        );
    }
}
