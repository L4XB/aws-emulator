// SPDX-License-Identifier: CC0-1.0

//! The organization as an operation of this service OBSERVES it: the hierarchy
//! the Organizations control plane holds, the Compute Optimizer opt-ins, and the
//! stored organization enrollment configurations brought up to date with both.
//!
//! Every operation that resolves anything through the organization reads it
//! here, so none of them can disagree about what a stored configuration has
//! reached. An organization enrollment configuration "enables Automation for
//! affected member accounts that have opted in to Compute Optimizer, including
//! accounts that join later"
//! (`smithy_query(query="doc",shape="PutOrganizationEnrollmentConfiguration")`),
//! and both facts that sentence turns on — which node holds each member account,
//! and which accounts have opted in — are records OTHER services own
//! ([`super::OrganizationHierarchy`], [`super::ComputeOptimizerOptIns`]). Nothing
//! tells this service when one of them changes, so BOTH halves of a stored
//! configuration are applied against them wherever this service looks at them
//! ([`super::ComAmazonawsComputeoptimizerautomationComputeoptimizerautomationserviceState::apply_organization_enrollment_configurations`]):
//! an account that joins a configured OU or the organization root, or that opts
//! in to Compute Optimizer, after the put is enabled by the stored
//! configuration, and the mode an association set on it is dropped the way that
//! of an account the configured node already held is — so a later delete
//! restores neither, "earlier account associations aren't restored"
//! (`smithy_query(query="doc",shape="DeleteOrganizationEnrollmentConfiguration")`)
//! — which is what the mode every reader resolves for such an account then
//! reports
//! ([`super::ComAmazonawsComputeoptimizerautomationComputeoptimizerautomationserviceState::effective_rule_mode_for_account`]),
//! and exactly as the node it sits on reports ("An organization enrollment
//! configuration applies and enables Automation for affected member accounts,
//! including accounts that join later").
//!
//! The writes that apply them were owed from the instant the account became
//! affected, whether or not anybody called: they are a function of the stored
//! configurations and of the two sibling stores alone, never of the request or
//! of the caller, and they are idempotent, so what a reader sees does not depend
//! on who read before it. Nothing else here writes.

use super::{now, service_state, ComputeOptimizerOptIns, OrganizationHierarchy};

/// The organization an operation resolves its targets, scopes and member
/// accounts through.
///
/// Both members are SNAPSHOTS, taken once per call so neither sibling store's
/// lock is held while this service's store is read or written — the way each of
/// them is read on its own.
#[derive(Debug, Clone, Default)]
pub struct ObservedOrganization {
    /// The organization this emulator's account is in, as the Organizations
    /// control plane holds it.
    pub hierarchy: OrganizationHierarchy,
    /// The accounts Compute Optimizer holds an opt-in for.
    pub opt_ins: ComputeOptimizerOptIns,
}

impl ObservedOrganization {
    /// Observe the organization reachable from `engine` and apply both halves
    /// of every stored organization enrollment configuration to it.
    ///
    /// Called BEFORE a handler takes this service's own store lock, like the two
    /// snapshot reads it is built from, so no call holds two stores at once and
    /// the brief write it makes is over before the handler's own guard exists.
    ///
    /// An engine bearing no store of this service answers the two snapshots and
    /// applies nothing: there are no stored configurations to apply.
    pub fn observe<Eng: Send + Sync + 'static>(engine: &Eng) -> Self {
        let hierarchy = OrganizationHierarchy::read(engine);
        let opt_ins = ComputeOptimizerOptIns::read(engine);
        if let Some(state) = service_state(engine) {
            state
                .lock()
                .apply_organization_enrollment_configurations(&hierarchy, &opt_ins, now());
        }
        Self { hierarchy, opt_ins }
    }
}
