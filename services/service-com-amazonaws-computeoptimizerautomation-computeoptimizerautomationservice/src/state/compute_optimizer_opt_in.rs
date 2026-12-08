// SPDX-License-Identifier: CC0-1.0

//! Which accounts have OPTED IN to Compute Optimizer.
//!
//! An organization enrollment configuration of this service "enables Automation
//! for affected member accounts that have opted in to Compute Optimizer"
//! (`smithy_query(query="doc",shape="PutOrganizationEnrollmentConfiguration")`),
//! so the set of accounts a put may enable is restricted by a fact this service
//! does not own: the opt-in Compute Optimizer records, which that service's
//! `UpdateEnrollmentStatus` is the only call that writes.
//!
//! The same fact is what the account listing REPORTS over: `ListAccounts` "[l]ists
//! the accounts in your organization that are enrolled in Compute Optimizer and
//! whether they have enabled Automation"
//! (`smithy_query(query="doc",shape="ListAccounts")`), so the accounts it reports
//! are the ones recorded here and the Automation enrollment of each is what its
//! `status` says
//! ([`super::ComAmazonawsComputeoptimizerautomationComputeoptimizerautomationserviceState::accounts_in_order`]).
//!
//! This module is therefore the seam that asks THAT service's store over the one
//! shared engine, the way the organization hierarchy is read from the
//! Organizations store ([`super::OrganizationHierarchy`]), rather than this
//! service keeping a second copy of the flag: a second copy could call an account
//! opted in that Compute Optimizer reports as `Inactive`, and the two services
//! would then disagree about one fact. A pure READ: nothing here writes to either
//! store.

use std::collections::BTreeMap;

use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state as compute_optimizer;

use super::caller_account_id;

/// The accounts Compute Optimizer holds an opt-in for, as a SNAPSHOT: taken once
/// per call, so the lock on that service's store is not held while this
/// service's store is written — exactly how the organization hierarchy is read
/// ([`super::OrganizationHierarchy`]).
///
/// Empty while the engine bears no Compute Optimizer store at all: with no record
/// of an opt-in anywhere, no account has opted in.
#[derive(Debug, Clone, Default)]
pub struct ComputeOptimizerOptIns {
    /// Every account id whose Compute Optimizer enrollment opted it in, each with
    /// the instant that enrollment was last written — `None` while the record
    /// carries none. In ascending account id order, which is the order the
    /// account listing reports them in.
    opted_in: BTreeMap<String, Option<::aws_smithy_types::DateTime>>,
}

impl ComputeOptimizerOptIns {
    /// Read the opt-ins out of the Compute Optimizer store reachable from
    /// `engine`. A READ: it stores nothing.
    ///
    /// Compute Optimizer records the enrollment of the account it answers for
    /// and, for an organization, one record per member account of it, so both are
    /// collected: an account with a record in neither has never opted in.
    ///
    /// A member account counts as opted in from the moment the enrollment written
    /// for it opted it in, whether or not that enrollment has finished reaching
    /// it (`MemberAccountEnrollment::is_enrolled`, the transient `Pending` span
    /// included): the account HAS opted in, which is what this restriction asks.
    pub fn read<Eng: Send + Sync + 'static>(engine: &Eng) -> Self {
        let Some(state) = compute_optimizer::service_state(engine) else {
            return Self::default();
        };
        let store = state.lock();
        let mut opted_in: BTreeMap<String, Option<::aws_smithy_types::DateTime>> = BTreeMap::new();
        if store.enrollment.is_opted_in() {
            opted_in.insert(
                caller_account_id(),
                store.enrollment.last_updated_timestamp,
            );
        }
        for member in store.organization_members.iter_in_order() {
            if member.is_enrolled() {
                // `or_insert`, so the record of the account's OWN enrollment
                // above stays the one its instant is read from: the caller's
                // account is the organization's management account, whose own
                // enrollment is what Compute Optimizer reports for it, and a
                // member record written for that same id says nothing newer
                // about it.
                opted_in
                    .entry(member.account_id.clone())
                    .or_insert(member.last_updated_timestamp);
            }
        }
        Self { opted_in }
    }

    /// Has `account_id` opted in to Compute Optimizer?
    pub fn includes(&self, account_id: &str) -> bool {
        self.opted_in.contains_key(account_id)
    }

    /// Every account this snapshot holds an opt-in for, in ascending account id
    /// order — the accounts the account listing reports, whatever this service's
    /// own enrollment store holds for each of them.
    pub fn iter_in_order(&self) -> impl Iterator<Item = &str> {
        self.opted_in.keys().map(String::as_str)
    }

    /// When the Compute Optimizer enrollment that opted `account_id` in was last
    /// written, or `None` for an account this snapshot does not hold or whose
    /// record carries no instant.
    ///
    /// What the account listing reports as the `lastUpdatedTimestamp` of an
    /// account THIS service has never written an enrollment for: a required
    /// member, and the only write that put such an account in the status the
    /// listing reports for it is the one recorded there — so the row carries a
    /// persisted instant rather than the instant it was read at.
    pub fn recorded_at(&self, account_id: &str) -> Option<::aws_smithy_types::DateTime> {
        self.opted_in.get(account_id).copied().flatten()
    }
}
