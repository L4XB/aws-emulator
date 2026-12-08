// SPDX-License-Identifier: CC0-1.0

//! WHICH accounts the account listing (`ListAccounts`) reports, and what each
//! row's `status` says about them.
//!
//! RULE: the listing reports one `AccountInfo` per account ENROLLED IN COMPUTE
//! OPTIMIZER — "[l]ists the accounts in your organization that are enrolled in
//! Compute Optimizer and whether they have enabled Automation"
//! (`smithy_query(query="doc",shape="ListAccounts")`) — beside every account this
//! service holds an Automation enrollment for, each account once and ordered by
//! account id; the Automation enrollment is only what the row REPORTS ("The
//! enrollment status of the account: Active, Inactive, Pending, or Failed",
//! `smithy_query(query="shape",shape="AccountInfo")`, member `status`), so an
//! account that opted in to Compute Optimizer and has enabled Automation nowhere
//! is reported carrying the inactive status, never left out.
//!
//! The rows span what the rule generalises over: each form Compute Optimizer's
//! own store can hold an account in (no record at all, a record that opted it
//! out, one that opted it in, and one whose opt-in is still reaching it), crossed
//! with the Automation enrollment this service holds for it (none at all, and
//! each `EnrollmentStatus` value, the two no wire call can set included) — and,
//! for the sequence the pages are windows onto, an account only one of the two
//! stores knows, one both know, and every page size from one to one past the
//! length of the union.
//!
//! The Compute Optimizer opt-in is a PRECONDITION written where that service
//! writes it — its `UpdateEnrollmentStatus` is the only call that records one, and
//! it records a member account's only for the accounts AWS Organizations already
//! holds — so the fixture records it there, through the writer
//! [`crate::organization_configuration_opt_in_restriction`] owns. Everything the
//! rule is asserted on goes over this service's own wire.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state as compute_optimizer;
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;
use smithy_server_runtime::MultiServiceRouter;

use super::account_association::seed_enrollment;
use super::automation_rule_lifecycle::{call_ok, emulator_with_engine, member, string_member};
use super::disassociated_member_retrieval::walk;
use super::organization_configuration_opt_in_restriction::{
    seed_compute_optimizer_enrollment, OptIn,
};

/// The `EnrollmentStatus` value set, from
/// `smithy_query(query="shape",shape="EnrollmentStatus")` — spelled out here
/// rather than imported so a wrong value in the implementation cannot make this
/// suite pass.
const ACTIVE: &str = "Active";
const INACTIVE: &str = "Inactive";
const PENDING: &str = "Pending";
const FAILED: &str = "Failed";

/// The `OrganizationRuleMode` an account no association and no organization
/// enrollment configuration has touched is in, from
/// `smithy_query(query="shape",shape="OrganizationRuleMode")`.
const NONE_ALLOWED: &str = "NoneAllowed";

/// One row of the reported-set table: the case name, the account id, the form
/// Compute Optimizer holds it in, and the Automation enrollment this service
/// holds for it (`None` for an account it has never seen).
struct Row {
    case: &'static str,
    account_id: &'static str,
    opt_in: OptIn,
    automation: Option<&'static str>,
}

impl Row {
    /// Is this account one the listing must report: enrolled in Compute
    /// Optimizer, or holding an Automation enrollment of its own?
    fn is_reported(&self) -> bool {
        self.opt_in.is_opted_in() || self.automation.is_some()
    }

    /// The `status` its row must carry: the Automation enrollment this service
    /// holds for it, and the inactive status while it holds none.
    fn expected_status(&self) -> &'static str {
        self.automation.unwrap_or(INACTIVE)
    }
}

/// The table: every form of Compute Optimizer record against every Automation
/// enrollment an account can be in.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The state the issue's reproduction leaves its member account in.
            case: "opted-in-and-never-enabled-automation",
            account_id: "111111111111",
            opt_in: OptIn::OptedIn,
            automation: None,
        },
        Row {
            case: "opted-in-while-the-opt-in-is-still-reaching-it",
            account_id: "222222222222",
            opt_in: OptIn::OptedInStillReaching,
            automation: None,
        },
        Row {
            case: "opted-in-with-automation-enabled",
            account_id: "333333333333",
            opt_in: OptIn::OptedIn,
            automation: Some(ACTIVE),
        },
        Row {
            case: "opted-in-with-automation-disabled",
            account_id: "444444444444",
            opt_in: OptIn::OptedIn,
            automation: Some(INACTIVE),
        },
        Row {
            case: "opted-in-with-automation-pending",
            account_id: "555555555555",
            opt_in: OptIn::OptedIn,
            automation: Some(PENDING),
        },
        Row {
            case: "opted-in-with-automation-failed",
            account_id: "666666666666",
            opt_in: OptIn::OptedIn,
            automation: Some(FAILED),
        },
        Row {
            case: "opted-out-and-never-enabled-automation",
            account_id: "777777777777",
            opt_in: OptIn::OptedOut,
            automation: None,
        },
        Row {
            case: "opted-out-but-automation-enabled",
            account_id: "888888888888",
            opt_in: OptIn::OptedOut,
            automation: Some(ACTIVE),
        },
        Row {
            case: "no-compute-optimizer-record-and-no-automation-enrollment",
            account_id: "999999999999",
            opt_in: OptIn::Absent,
            automation: None,
        },
        Row {
            case: "no-compute-optimizer-record-but-automation-enabled",
            account_id: "121212121212",
            opt_in: OptIn::Absent,
            automation: Some(ACTIVE),
        },
    ]
}

/// Every `AccountInfo` the listing reports, walked to the end so no case depends
/// on a page size — through the page walker the sibling suites already own
/// ([`crate::disassociated_member_retrieval::walk`]), so this suite grows no
/// second copy of it. `maxResults` is left out, so the service's own default page
/// size is what cuts the pages.
async fn listed(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    walk(router, "ListAccounts", &json!({}), "accounts", case).await
}

/// The account ids a walk reported, in the order it reported them.
fn reported_ids(accounts: &[Value]) -> Vec<String> {
    accounts
        .iter()
        .map(|account| string_member(account, "accountId"))
        .collect()
}

/// The one row reported for `account_id`, or `None`.
fn reported(accounts: &[Value], account_id: &str) -> Option<Value> {
    accounts
        .iter()
        .find(|account| string_member(account, "accountId") == account_id)
        .cloned()
}

/// When Compute Optimizer last wrote the enrollment it holds for `account_id`,
/// in epoch seconds — the instant the listing reports for an account this service
/// has written no enrollment of its own for.
fn compute_optimizer_recorded_at(engine: &Arc<engine::InMemoryEngine>, account_id: &str) -> f64 {
    let store = compute_optimizer::service_state(&**engine)
        .expect("the engine bears the Compute Optimizer store");
    let guard = store.lock();
    guard
        .organization_members
        .get(account_id)
        .and_then(|member| member.last_updated_timestamp)
        .map(|stamp| stamp.as_secs_f64())
        .unwrap_or_default()
}

/// Does this service's enrollment store hold an entry for `account_id`? Read
/// where the operations that enable Automation write it, so a READ that quietly
/// created one would show.
fn holds_enrollment(engine: &Arc<engine::InMemoryEngine>, account_id: &str) -> bool {
    let service_state =
        state::service_state(&**engine).expect("the engine bears this service's state");
    // Bound, so the store guard is dropped before the state handle it borrows.
    let held = service_state.lock().enrollments.contains_key(account_id);
    held
}

/// An account enrolled in Compute Optimizer is reported whatever Automation
/// enrollment this service holds for it — the account that has enabled Automation
/// nowhere included, carrying the inactive status — while an account enrolled in
/// neither service is reported by nothing.
#[tokio::test]
async fn the_listing_reports_every_account_enrolled_in_compute_optimizer() {
    // The harness opts the calling (management) account in to Automation, which
    // is the one status under which this service performs an action.
    let (router, engine) = emulator_with_engine();
    for row in rows() {
        seed_compute_optimizer_enrollment(&engine, row.account_id, row.opt_in);
        if let Some(status) = row.automation {
            seed_enrollment(&engine, row.account_id, status, None, None);
        }
    }

    let accounts = listed(&router, "every-form").await;
    for row in rows() {
        let case = row.case;
        match reported(&accounts, row.account_id) {
            Some(reported) => {
                assert!(
                    row.is_reported(),
                    "case {case:?}: {} is enrolled in neither service, so nothing reports it, \
                     got {reported}",
                    row.account_id
                );
                assert_eq!(
                    string_member(&reported, "status"),
                    row.expected_status(),
                    "case {case:?}: the row reports the Automation enrollment this service holds \
                     for {}, got {reported}",
                    row.account_id
                );
                assert_eq!(
                    string_member(&reported, "organizationRuleMode"),
                    NONE_ALLOWED,
                    "case {case:?}: no association and no configuration has touched {}, so the \
                     management account may not rule it, got {reported}",
                    row.account_id
                );
                assert!(
                    member(&reported, "lastUpdatedTimestamp")
                        .as_f64()
                        .is_some_and(|stamp| stamp > 0.0),
                    "case {case:?}: lastUpdatedTimestamp is a required member, got {reported}"
                );
                if row.automation.is_none() {
                    assert!(
                        reported.get("statusReason").is_none(),
                        "case {case:?}: nothing has explained a status this service never wrote, \
                         got {reported}"
                    );
                }
            }
            None => assert!(
                !row.is_reported(),
                "case {case:?}: {} is enrolled in Compute Optimizer or holds an Automation \
                 enrollment, so the listing must report it, got {:?}",
                row.account_id,
                reported_ids(&accounts)
            ),
        }
    }

    // Each account once, in ascending account-id order: the union of the two
    // stores is ONE sequence, so an account both of them know is no two rows.
    let ids = reported_ids(&accounts);
    let mut expected: Vec<String> = rows()
        .iter()
        .filter(|row| row.is_reported())
        .map(|row| row.account_id.to_string())
        .chain([state::caller_account_id()])
        .collect();
    expected.sort();
    assert_eq!(
        ids, expected,
        "case \"every-form\": the listing reports each enrolled account exactly once, ordered by \
         account id"
    );
}

/// The pages of a walk are windows onto that ONE sequence: for every page size
/// from one to one past the length of the union, each page holds
/// `min(maxResults, remaining)` accounts and the walk reports every account once,
/// in the one order.
#[tokio::test]
async fn the_listing_pages_the_accounts_both_stores_know() {
    let (router, engine) = emulator_with_engine();
    // An account only Compute Optimizer knows, one only this service knows, and
    // one both know — interleaved by id, so no page boundary can fall where one
    // store's accounts end.
    let opted_in_only = ["200000000001", "200000000004"];
    let enrolled_only = ["200000000002", "200000000005"];
    let both = ["200000000003"];
    for account_id in opted_in_only.iter().chain(&both) {
        seed_compute_optimizer_enrollment(&engine, account_id, OptIn::OptedIn);
    }
    for account_id in enrolled_only.iter().chain(&both) {
        seed_enrollment(&engine, account_id, ACTIVE, None, None);
    }

    let whole = reported_ids(&listed(&router, "whole").await);
    let mut expected: Vec<String> = opted_in_only
        .iter()
        .chain(&enrolled_only)
        .chain(&both)
        .map(ToString::to_string)
        .chain([state::caller_account_id()])
        .collect();
    expected.sort();
    assert_eq!(
        whole, expected,
        "case \"whole\": the sequence is the union of the two stores, ordered by account id"
    );

    for page_size in 1..=expected.len() + 1 {
        let case = format!("maxResults={page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({"maxResults": page_size});
            if let Some(token) = &token {
                request["nextToken"] = json!(token);
            }
            let page = call_ok(&router, "ListAccounts", &request, &case).await;
            let ids = reported_ids(
                &member(&page, "accounts")
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            );
            let remaining = expected.len() - walked.len();
            assert_eq!(
                ids.len(),
                remaining.min(page_size),
                "case {case:?}: a page holds min(maxResults, remaining) accounts, got {page}"
            );
            walked.extend(ids);
            token = page
                .get("nextToken")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                walked.len() <= expected.len(),
                "case {case:?}: the walk must terminate, walked {walked:?}"
            );
        }
        assert_eq!(
            walked, expected,
            "case {case:?}: the walk reports every account of the union once, in the one order"
        );
    }
}

/// Reporting an account the Compute Optimizer store alone knows writes NOTHING:
/// the listing leaves this service holding no enrollment for it, so the next
/// caller is answered the same row — and once a wire call does enable Automation
/// for that account, the same row reports what that call persisted.
#[tokio::test]
async fn reporting_an_opted_in_account_enrolls_it_in_nothing() {
    let (router, engine) = emulator_with_engine();
    let account_id = "131313131313";
    seed_compute_optimizer_enrollment(&engine, account_id, OptIn::OptedIn);

    let first = listed(&router, "first-read").await;
    let second = listed(&router, "second-read").await;
    let row = reported(&first, account_id).unwrap_or_else(|| {
        panic!("case \"first-read\": the opted-in account must be reported, got {first:?}")
    });
    assert_eq!(
        string_member(&row, "status"),
        INACTIVE,
        "case \"first-read\": the account has enabled Automation nowhere, got {row}"
    );
    assert_eq!(
        reported(&second, account_id).as_ref(),
        Some(&row),
        "case \"second-read\": a read must leave the next caller the same row, got {second:?}"
    );
    assert!(
        !holds_enrollment(&engine, account_id),
        "case \"second-read\": reporting {account_id} must not write an enrollment for it"
    );
    // The required `lastUpdatedTimestamp` of such a row is the instant the
    // enrollment that put the account in this listing was recorded at, not the
    // instant the listing was read at.
    let recorded_at = compute_optimizer_recorded_at(&engine, account_id);
    let reported_at = member(&row, "lastUpdatedTimestamp")
        .as_f64()
        .unwrap_or(f64::NAN);
    assert!(
        (reported_at - recorded_at).abs() < 1e-3,
        "case \"first-read\": the row must report the instant the opt-in was recorded at \
         ({recorded_at}), got {row}"
    );

    // The round trip: the one wire call that enables Automation for another
    // account is what moves the status the row reports.
    call_ok(
        &router,
        "AssociateAccounts",
        &json!({"accountIds": [account_id]}),
        "associate",
    )
    .await;
    let after = reported(&listed(&router, "associate").await, account_id)
        .unwrap_or_else(|| panic!("case \"associate\": the associated account stays reported"));
    assert_eq!(
        string_member(&after, "status"),
        ACTIVE,
        "case \"associate\": an association enables the Automation feature, got {after}"
    );
    assert!(
        holds_enrollment(&engine, account_id),
        "case \"associate\": the association is what writes this service's own enrollment"
    );
}
