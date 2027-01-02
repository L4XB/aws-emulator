// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-route53recoverycluster-togglecustomerapi service.
//!
//! # What this service holds
//!
//! `ToggleCustomerAPI` is Route 53 ARC's **cluster (data-plane)** API: it reads and
//! toggles routing controls, and models no operation that can create or delete one.
//! Clusters, control panels and routing controls are created by the separate
//! recovery-control **config** (CONTROL plane) API, so WHICH of them exist — and their
//! names, their hosting control panel and cluster, and their owner — is that service's
//! store to answer, never a table of this one's. This module reaches it: [`stores`]
//! resolves both halves out of the ONE shared engine and [`DataPlane`] joins them, so a
//! resource a client creates through the control plane is addressable here immediately
//! and one it deletes there stops being addressable here.
//!
//! What this service OWNS is the switch itself
//! ([`ComAmazonawsRoute53recoveryclusterTogglecustomerapiState::routing_control_states`]):
//! a routing control's `On`/`Off` state is cluster (data-plane) state in Route 53 ARC —
//! the control plane neither sets it nor reports it, and only
//! `UpdateRoutingControlState` / `UpdateRoutingControlStates` move it. A routing control
//! the registry holds and that map does not is
//! [`INITIAL_ROUTING_CONTROL_STATE`], the state a newly created routing control has, so
//! `GetRoutingControlState` and `ListRoutingControls` stay pure reads: nothing is written
//! merely because a control was read.
//!
//! The safety rules that decide whether a switch may MOVE are the control plane's
//! records as well, so they are read from the registry too and no copy of them is kept
//! here: [`DataPlane::safety_rule_violation`] evaluates them for a proposed transaction,
//! which is what the two update operations ask before they write anything.
//!
//! The ORDER those pieces are driven in is the write path of this API, so it is stated
//! once as well ([`DataPlane::update_states`]): resolve every routing control the
//! transaction names against the registry, evaluate the deployed safety rules over the
//! state it would leave, then commit each switch. Both update operations drive that one
//! sequence and differ only in how they resolve their input and which generated error enum
//! they lift its refusal ([`RoutingControlUpdateRefusal`]) into.
//!
//! No pagination-token table lives here either: `ListRoutingControls` carries its cursor
//! (the listing it was issued for, plus the routing control the next page starts at) inside
//! the opaque `NextToken` itself, so issuing a page costs no state write. What this store
//! does hold for that is the SECRET those tokens are authenticated under
//! ([`ComAmazonawsRoute53recoveryclusterTogglecustomerapiState::page_token_key`]), so a
//! position this service never offered is refused rather than seeked to
//! ([`listing_page_token`], [`listing_resume_position`]).
//!
//! # Which resources are addressable
//!
//! Every routing control and control panel the registry holds, whatever deployment
//! status the control plane reports for it: that status describes the propagation of the
//! resource DEFINITION, which the control plane's own describes report, while the switch
//! this service serves exists from the moment the resource does. So a caller that
//! creates a routing control and toggles it straight away is served, and one whose
//! resource the control plane has deleted is not.
//!
//! WHICH of them one request addresses is narrower still, because this is a CLUSTER
//! endpoint API: a request that reached a cluster's own published endpoint
//! ([`crate::service::cluster_endpoint`]) is about that cluster, so the resources this
//! endpoint reports for it — and the switches it may move — are the ones that cluster hosts
//! and no other ([`DataPlane::routing_control`], [`DataPlane::routing_controls_in`],
//! [`DataPlane::holds_control_panel`], [`DataPlane::cluster_for_update`]). A resource
//! another cluster hosts is served at THAT cluster's endpoint, so here it is as unknown as
//! one the control plane never minted. That narrowing is one predicate over the cluster a
//! registry record names as its host, so every lookup above — the single control, the
//! listing and the control-panel filter's existence check — asks the same question in the
//! same place.

use std::collections::BTreeMap;
use std::sync::MutexGuard;

/// The workspace's one implementation of a continuation token: the opaque rendering of a
/// cursor authenticated under the issuing store's key, its read-back, and the fixed-width
/// stand-in for the sequence a cursor belongs to.
use service_common::page_tokens::{page_cursor, page_token, scope_digest, PageTokenKey};

/// The cluster whose endpoint a request reached this API at, which is what decides which of
/// the registry's resources this endpoint serves.
use crate::service::cluster_endpoint::AddressedCluster;

/// The recovery-control **config** crate: the control plane that creates every resource
/// this data plane serves. Its store is the registry read here, through the shared
/// engine, so the two services cannot disagree about which routing controls exist.
use service_com_amazonaws_route53recoverycontrolconfig_route53recoverycontrolconfig as recovery_control_config;

use recovery_control_config::ops::types::RuleConfig;
use recovery_control_config::state::{
    status_at, RoutingControlRecord, SafetyRuleControls, SafetyRuleRecord, Store as Registry,
    STATUS_DEPLOYED,
};

/// The most routing control states one `UpdateRoutingControlStates` call may carry.
///
/// Route 53 ARC caps a batch update ("Routing controls per
/// `UpdateRoutingControlStates` request" in the service's quotas); a request over
/// the cap is answered with `ServiceLimitExceededException` (HTTP 402), whose own
/// documentation is "The request can't update that many routing control states at
/// the same time. Try again with fewer routing control states."
pub const MAX_UPDATE_ROUTING_CONTROL_STATE_ENTRIES: usize = 10;

/// The `ServiceLimitExceededException$Message` a batch over that cap is refused with.
///
/// The entry list carries no modelled `@length` bound, so the cap is a runtime service
/// QUOTA rather than a constraint on the request shape, and Route 53 ARC words its refusal
/// as the quota itself: the limit is the only value in the sentence, and the number of
/// entries the request submitted does not appear — so the same sentence answers every batch
/// over the cap, whatever its size.
pub fn batch_quota_exceeded_message() -> String {
    format!(
        "Cannot update more than {MAX_UPDATE_ROUTING_CONTROL_STATE_ENTRIES} controls in a \
         single batch"
    )
}

/// A routing control's state: the on/off switch itself.
///
/// The wire form is the modelled `RoutingControlState` enum — `On` traffic flows
/// to the cell, `Off` it does not — whose value set is
/// [`crate::ops::types::ROUTING_CONTROL_STATE_VALUES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutingControlState {
    /// Traffic flows to the cell.
    On,
    /// Traffic does not flow to the cell.
    Off,
}

impl RoutingControlState {
    /// The value this state is sent and received as.
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::On => "On",
            Self::Off => "Off",
        }
    }

    /// Parse a wire value, or `None` when it is not a modelled
    /// `RoutingControlState` (the caller answers that with a `ValidationException`).
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "On" => Some(Self::On),
            "Off" => Some(Self::Off),
            _ => None,
        }
    }
}

/// The state a routing control reports until an update moves it: a newly created
/// routing control is `Off` in Route 53 ARC, so an absent switch is `Off` rather than a
/// value a read would have to write in.
pub const INITIAL_ROUTING_CONTROL_STATE: RoutingControlState = RoutingControlState::Off;

/// A routing control as this data plane reports it: what the control plane's registry
/// holds about it, joined with the switch this service owns.
#[derive(Debug, Clone)]
pub struct RoutingControl {
    /// ARN of this routing control, as the control plane minted it.
    pub routing_control_arn: String,
    /// Name of this routing control.
    pub routing_control_name: String,
    /// ARN of the control panel hosting it.
    pub control_panel_arn: String,
    /// Name of the control panel hosting it, when the registry still holds that panel.
    pub control_panel_name: Option<String>,
    /// ARN of the cluster the hosting control panel is on. Backs the "every entry of a
    /// batch update is in one cluster" rule, which is a cluster-endpoint property of
    /// this API.
    pub cluster_arn: String,
    /// Current on/off state.
    pub state: RoutingControlState,
    /// Account id of the routing control's owner.
    pub owner: String,
}

/// Per-service state for com-amazonaws-route53recoverycluster-togglecustomerapi. A handler reaches it through [`stores`].
#[derive(Debug, Default)]
pub struct ComAmazonawsRoute53recoveryclusterTogglecustomerapiState {
    /// The switch of every routing control an update has moved, keyed by the routing
    /// control's ARN. A control missing from this map is
    /// [`INITIAL_ROUTING_CONTROL_STATE`]; a switch whose routing control the control
    /// plane no longer holds is dropped by the next write
    /// ([`DataPlane::set_state`]), so the map is bounded by the registry and a deleted
    /// routing control leaves no state behind.
    pub routing_control_states: BTreeMap<String, RoutingControlState>,
    /// The secret this store's `ListRoutingControls` page tokens are authenticated under,
    /// so a position no page of this store offered — one a caller assembled, or one another
    /// store minted — is refused rather than seeked to ([`listing_page_token`]).
    pub page_token_key: PageTokenKey,
}

/// The two stores a handler of this service works over: the control plane's registry of
/// what exists, and this service's own switches.
///
/// Held as the engine's clone-cheap handles, so a handler takes both locks in ONE place
/// ([`Stores::lock`]) and in one order.
pub struct Stores {
    registry: ::engine::ServiceState<Registry>,
    switches: ::engine::ServiceState<ComAmazonawsRoute53recoveryclusterTogglecustomerapiState>,
}

impl Stores {
    /// Lock both stores and hand back the joined view.
    ///
    /// Always the registry first and the switches second: one order for every handler,
    /// so two requests cannot take the pair in opposite orders. The control plane never
    /// reaches for this service's store, so the pair has no cycle.
    pub fn lock(&self) -> DataPlane<'_> {
        let registry = self.registry.lock();
        let switches = self.switches.lock();
        DataPlane { registry, switches }
    }
}

/// The routing controls a cluster endpoint serves: the control plane's registry joined
/// with this service's switches, under one lock on each.
///
/// Every lookup resolves against the registry, so an ARN no control-plane resource was
/// minted for is unknown here however many times it has been asked for, and a resource
/// the control plane deleted is unknown again.
pub struct DataPlane<'a> {
    registry: MutexGuard<'a, Registry>,
    switches: MutexGuard<'a, ComAmazonawsRoute53recoveryclusterTogglecustomerapiState>,
}

/// Whether the cluster endpoint this request reached serves a resource the control plane's
/// registry hosts on `cluster_arn`.
///
/// This is the ONE reading of "hosted here" every lookup of this plane is narrowed by —
/// the single-control lookup behind the state read and both updates
/// ([`DataPlane::record`]), the listing ([`DataPlane::routing_controls_in`]) and the
/// control-panel existence check its filter is held to ([`DataPlane::holds_control_panel`])
/// — so a change to how "hosted here" is decided is made once and the lookups cannot drift
/// apart.
///
/// `addressed` is the cluster whose endpoint the request was sent to
/// ([`crate::service::cluster_endpoint::AddressedCluster`]): a resource hosted on another
/// cluster is served at THAT cluster's endpoint and not at this one, so it is as unknown
/// here as one the control plane never minted. A request that named no cluster was not
/// addressed to a cluster endpoint at all, and then every resource the registry holds
/// answers.
///
/// Asked about the HOSTING CLUSTER rather than about a record, so the routing-control
/// lookups and the control-panel one reach the same test over their own record type.
fn hosted_here(addressed: Option<AddressedCluster<'_>>, cluster_arn: &str) -> bool {
    addressed.is_none_or(|cluster| cluster.hosts(cluster_arn))
}

impl DataPlane<'_> {
    /// The secret this store's page tokens are authenticated under.
    ///
    /// `Copy`, so a read takes the key off the store and goes on to borrow the records it
    /// is about to report in the same call.
    pub fn page_token_key(&self) -> PageTokenKey {
        self.switches.page_token_key
    }

    /// The routing control stored under `arn` that the cluster endpoint this request
    /// reached hosts, if the control plane holds one.
    ///
    /// `addressed` is the cluster whose endpoint the request was sent to
    /// ([`crate::service::cluster_endpoint::AddressedCluster`]): a routing control hosted on
    /// another cluster is served at THAT cluster's endpoint and not at this one, so it is as
    /// unknown here as one the control plane never minted. A request that named no cluster
    /// was not addressed to a cluster endpoint at all, and then every routing control the
    /// registry holds answers.
    pub fn routing_control(
        &self,
        addressed: Option<AddressedCluster<'_>>,
        arn: &str,
    ) -> Option<RoutingControl> {
        self.record(addressed, arn)
            .map(|record| self.project(record))
    }

    /// The registry's record for `routing_control_arn` as the cluster endpoint this request
    /// reached serves it: "a routing control this endpoint hosts" read through
    /// [`hosted_here`], so the state read, the cluster an update resolves, the write itself
    /// and the listing narrow the registry by the one predicate.
    fn record(
        &self,
        addressed: Option<AddressedCluster<'_>>,
        routing_control_arn: &str,
    ) -> Option<&RoutingControlRecord> {
        self.registry
            .routing_controls
            .get(routing_control_arn)
            .filter(|record| hosted_here(addressed, &record.cluster_arn))
    }

    /// Whether the control plane holds a control panel under `arn` that the cluster
    /// endpoint this request reached hosts — the panel held to the one hosting predicate
    /// every routing-control lookup here is narrowed by as well, so a panel hosted on
    /// another cluster is served at THAT cluster's endpoint and is as unknown here as one
    /// the control plane never minted, while a request that named no cluster is answered
    /// every panel the registry holds.
    pub fn holds_control_panel(
        &self,
        addressed: Option<AddressedCluster<'_>>,
        arn: &str,
    ) -> bool {
        self.registry
            .control_panels
            .get(arn)
            .is_some_and(|panel| hosted_here(addressed, &panel.cluster_arn))
    }

    /// The cluster hosting the control panel that hosts `arn`, if that routing control is
    /// one the cluster endpoint this request reached serves.
    pub fn cluster_of(
        &self,
        addressed: Option<AddressedCluster<'_>>,
        routing_control_arn: &str,
    ) -> Option<&str> {
        self.record(addressed, routing_control_arn)
            .map(|record| record.cluster_arn.as_str())
    }

    /// The routing controls to report, in ARN order: the ones the cluster endpoint this
    /// request reached hosts, narrowed to `control_panel_arn` when a filter is given.
    ///
    /// A cluster endpoint of this API serves ONE cluster — an unfiltered listing "lists all
    /// the routing controls in the cluster" — so `addressed`, the cluster whose endpoint the
    /// request was sent to, is what decides which routing controls are reported at all; a
    /// request that named no cluster reached this emulator's own endpoint rather than a
    /// cluster's, and is answered the account's whole set.
    ///
    /// The order is total, stable and ASCENDING, which is what lets
    /// `ListRoutingControls`' pages walk the set without repeats or omissions: a cursor
    /// naming one control's ARN is a position in this order, so a page resumes from it
    /// whether or not that control is still here.
    pub fn routing_controls_in(
        &self,
        addressed: Option<AddressedCluster<'_>>,
        control_panel_arn: Option<&str>,
    ) -> Vec<RoutingControl> {
        self.registry
            .routing_controls
            .values()
            .filter(|record| {
                hosted_here(addressed, &record.cluster_arn)
                    && control_panel_arn.is_none_or(|panel| record.control_panel_arn == panel)
            })
            .map(|record| self.project(record))
            .collect()
    }

    /// Move the switch of `routing_control_arn` to `state`, answering the state it was
    /// in before — or `None` when the endpoint the request reached serves no such routing
    /// control, which is what the caller answers with `ResourceNotFoundException`. A switch
    /// a request could not read ([`DataPlane::routing_control`]) is therefore one it cannot
    /// move either.
    pub fn set_state(
        &mut self,
        addressed: Option<AddressedCluster<'_>>,
        routing_control_arn: &str,
        state: RoutingControlState,
    ) -> Option<RoutingControlState> {
        self.record(addressed, routing_control_arn)?;
        let previous = self
            .switches
            .routing_control_states
            .insert(routing_control_arn.to_string(), state)
            .unwrap_or(INITIAL_ROUTING_CONTROL_STATE);

        // The registry decides which switches may exist, so every one it does not back
        // is dropped here: a routing control the control plane has deleted leaves no
        // state behind, and the map stays bounded by the registry rather than by how
        // many resources a caller has created and deleted over time.
        let registry = &self.registry;
        self.switches
            .routing_control_states
            .retain(|arn, _| registry.routing_controls.contains_key(arn));

        Some(previous)
    }

    /// The switch `routing_control_arn` is in right now — [`INITIAL_ROUTING_CONTROL_STATE`]
    /// while no update has moved it.
    pub fn state_of(&self, routing_control_arn: &str) -> RoutingControlState {
        self.switches
            .routing_control_states
            .get(routing_control_arn)
            .copied()
            .unwrap_or(INITIAL_ROUTING_CONTROL_STATE)
    }

    /// The state `routing_control_arn` would be in once `proposed` is applied: the state
    /// the transaction sets it to, or the one it is in now when the transaction does not
    /// name it.
    fn state_after(
        &self,
        routing_control_arn: &str,
        proposed: &[(String, RoutingControlState)],
    ) -> RoutingControlState {
        proposed
            .iter()
            .find(|(arn, _)| arn == routing_control_arn)
            .map_or_else(
                || self.state_of(routing_control_arn),
                |(_, state)| *state,
            )
    }

    /// The first deployed safety rule the transaction `proposed` would leave unsatisfied,
    /// or `None` when every rule that governs it holds — which is what decides whether
    /// the transaction may be written at all.
    ///
    /// A rule governs a transaction that changes one of the controls it guards (an
    /// assertion rule's `AssertedControls`, a gating rule's `TargetControls`), and is
    /// evaluated over the post-transaction state of the controls its configuration reads
    /// (the same `AssertedControls`, a gating rule's `GatingControls`) — so a gating
    /// control is not itself gated by its own rule. A rule whose ARN the caller listed in
    /// `overridden` is left out of the evaluation, and only a rule whose configuration has
    /// finished deploying guards anything.
    ///
    /// Reporting is pure: nothing here writes.
    pub fn safety_rule_violation(
        &self,
        proposed: &[(String, RoutingControlState)],
        overridden: Option<&[String]>,
    ) -> Option<SafetyRuleViolation> {
        let overridden = overridden.unwrap_or_default();

        // Creation order, so the rule a refusal names is stable rather than a function of
        // how the ARNs happen to sort.
        let mut rules: Vec<&SafetyRuleRecord> = self.registry.safety_rules.values().collect();
        rules.sort_by_key(|rule| rule.seq);

        for rule in rules {
            if overridden.contains(&rule.arn) {
                continue;
            }
            if status_at(rule.deploy_due) != STATUS_DEPLOYED {
                continue;
            }

            let (guarded, evaluated) = match &rule.controls {
                SafetyRuleControls::Assertion { asserted_controls } => {
                    (asserted_controls.as_slice(), asserted_controls.as_slice())
                }
                SafetyRuleControls::Gating {
                    gating_controls,
                    target_controls,
                } => (target_controls.as_slice(), gating_controls.as_slice()),
            };

            if !proposed.iter().any(|(arn, _)| guarded.contains(arn)) {
                continue;
            }
            let Some(required_on) = controls_required_on(&rule.rule_config, evaluated.len()) else {
                continue;
            };

            let would_be_on = evaluated
                .iter()
                .filter(|arn| self.state_after(arn, proposed) == RoutingControlState::On)
                .count();
            // `Inverted` is the logical negation of the rule, so it flips the verdict
            // rather than the count.
            if (would_be_on >= required_on) == rule.rule_config.inverted {
                return Some(SafetyRuleViolation {
                    safety_rule_arn: rule.arn.clone(),
                    message: safety_rule_violation_message(
                        &rule_condition(required_on, rule.rule_config.inverted),
                        proposed.iter().map(|(arn, _)| arn.as_str()),
                        &rule.arn,
                    ),
                });
            }
        }

        None
    }

    /// The cluster hosting the routing control under `routing_control_arn`, or the refusal
    /// an ARN this endpoint serves no routing control for is answered with — one the control
    /// plane minted nothing for, and one hosted on a cluster other than `addressed`, the
    /// cluster whose endpoint the request reached.
    ///
    /// This is the first step of [`DataPlane::update_states`] on its own, for the one
    /// operation that needs the cluster as well as the resolution: an ARN that addresses no
    /// resource at all gets the same answer whichever update asked for it.
    pub fn cluster_for_update(
        &self,
        addressed: Option<AddressedCluster<'_>>,
        routing_control_arn: &str,
    ) -> Result<&str, RoutingControlUpdateRefusal> {
        self.cluster_of(addressed, routing_control_arn)
            .ok_or_else(|| {
                RoutingControlUpdateRefusal::RoutingControlNotFound(
                    routing_control_arn.to_string(),
                )
            })
    }

    /// Apply `proposed` — one transaction, as the `(routing control ARN, state)` pairs it
    /// would leave behind — and answer the transitions it committed, or the single refusal
    /// that stopped it and left nothing written.
    ///
    /// This is the WRITE PATH of this API, stated once for every operation that moves a
    /// switch: resolve every routing control the transaction names against the control
    /// plane's registry as the endpoint the request reached serves it
    /// ([`DataPlane::cluster_for_update`]), evaluate the deployed safety
    /// rules over the state the transaction would leave
    /// ([`DataPlane::safety_rule_violation`], with the rules `overridden` names left out of
    /// it), then commit each pair through [`DataPlane::set_state`]. A single update is the
    /// one-entry case of that transaction, so the two update operations drive this and
    /// differ only in how they resolve their input and which generated error enum they lift
    /// the refusal into.
    ///
    /// Nothing is written before the last check has passed, and the caller holds the guards
    /// throughout, so a refused transaction leaves no partial mutation and no other request
    /// observes the registry in between.
    pub fn update_states(
        &mut self,
        addressed: Option<AddressedCluster<'_>>,
        proposed: &[(String, RoutingControlState)],
        overridden: Option<&[String]>,
    ) -> Result<Vec<CommittedTransition>, RoutingControlUpdateRefusal> {
        // An ARN this endpoint serves no routing control for addresses no resource at all,
        // which is answered before any rule is consulted: one the control plane minted
        // nothing for, and one hosted on a cluster other than the one whose endpoint the
        // request reached.
        for (routing_control_arn, _) in proposed {
            self.cluster_for_update(addressed, routing_control_arn)?;
        }

        // The safety rules of the control panels hosting those controls are the standing
        // answer to whether this change may be made, so they are evaluated over the state
        // the transaction WOULD leave, and nothing is written when one of them does not
        // hold.
        if let Some(violation) = self.safety_rule_violation(proposed, overridden) {
            return Err(RoutingControlUpdateRefusal::SafetyRule(violation));
        }

        // Commit: every ARN resolved above, under these same guards, so each write lands.
        let mut committed = Vec::with_capacity(proposed.len());
        for (routing_control_arn, new_state) in proposed {
            if let Some(previous_state) = self.set_state(addressed, routing_control_arn, *new_state)
            {
                committed.push(CommittedTransition {
                    routing_control_arn: routing_control_arn.clone(),
                    previous_state,
                    new_state: *new_state,
                });
            }
        }
        Ok(committed)
    }

    /// One registry record as the routing control this data plane reports.
    fn project(&self, record: &RoutingControlRecord) -> RoutingControl {
        RoutingControl {
            routing_control_arn: record.arn.clone(),
            routing_control_name: record.name.clone(),
            control_panel_arn: record.control_panel_arn.clone(),
            control_panel_name: self
                .registry
                .control_panels
                .get(&record.control_panel_arn)
                .map(|panel| panel.name.clone()),
            cluster_arn: record.cluster_arn.clone(),
            state: self.state_of(&record.arn),
            owner: record.owner.clone(),
        }
    }
}

/// One switch a transaction moved: the routing control, the state it was in, and the state
/// it is in now.
///
/// What [`DataPlane::update_states`] answers a committed transaction with, and so what the
/// audit record of a state-changing call reports
/// ([`crate::service::audit::routing_control_states_updated`]).
#[derive(Debug, Clone)]
pub struct CommittedTransition {
    /// ARN of the routing control whose switch moved.
    pub routing_control_arn: String,
    /// The state it was in before this transaction.
    pub previous_state: RoutingControlState,
    /// The state it is in now.
    pub new_state: RoutingControlState,
}

/// Why this API refused a routing-control state update, as the write path
/// ([`DataPlane::update_states`]) decides it: the two refusals that are about the
/// transaction itself rather than about the shape of one request.
///
/// It names the modelled CLASS of the answer and nothing else, so the sentence stays in
/// [`crate::service::handler_refusal`] and each update operation only lifts it into its own
/// generated error enum — the one part of the answer that is per operation.
#[derive(Debug, Clone)]
pub enum RoutingControlUpdateRefusal {
    /// The transaction named an ARN the control plane minted no routing control for, which
    /// is a `ResourceNotFoundException` for that ARN.
    RoutingControlNotFound(String),
    /// A deployed safety rule the transaction would leave unsatisfied, which is a
    /// `ValidationException` stating that rule's own sentence.
    SafetyRule(SafetyRuleViolation),
}

/// A deployed safety rule a proposed transaction would leave unsatisfied.
///
/// Carries the rule's ARN as well as the sentence the refusal states, because that ARN is
/// what a caller puts in `SafetyRulesToOverride` to force the change through.
#[derive(Debug, Clone)]
pub struct SafetyRuleViolation {
    /// ARN of the rule whose configuration does not hold.
    pub safety_rule_arn: String,
    /// The `ValidationException$Message` the refusal states.
    pub message: String,
}

/// How many of the routing controls a rule evaluates must be `On` for its configuration
/// to hold, before `Inverted` is applied.
///
/// The modelled `RuleType` values define it
/// (`smithy_query(query="doc",shape="RuleType",model_path="services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/smithy-model/com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig.json")`):
/// `ATLEAST` is the rule's own `Threshold` ("at least N routing controls must be set",
/// N being the threshold), `AND` is every control the rule evaluates ("a shortcut for
/// 'at least N', where N is the total number of controls in the rule") and `OR` is one
/// ("a shortcut for 'at least N', where N is 1"). A type outside that value set is no
/// modelled rule type and decides nothing, so such a rule guards nothing.
fn controls_required_on(config: &RuleConfig, evaluated: usize) -> Option<usize> {
    match config.r#type.as_str() {
        "ATLEAST" => Some(config.threshold.max(0).unsigned_abs() as usize),
        "AND" => Some(evaluated),
        "OR" => Some(1),
        _ => None,
    }
}

/// The condition a blocking safety rule imposes, in the words its `RuleConfig` reads as:
/// the quoted clause of [`safety_rule_violation_message`].
///
/// `required_on` is how many of the controls the rule evaluates its configuration needs
/// `On` ([`controls_required_on`]), so one clause covers every modelled `RuleType`: the
/// `Threshold` of an `ATLEAST` rule, the number of controls of an `AND` rule and one for
/// an `OR` rule, which the model defines as the same "at least N" with N fixed
/// (`smithy_query(query="doc",shape="RuleType",model_path="services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/smithy-model/com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig.json")`).
/// `Inverted` is the logical negation of the rule ("if the rule would usually evaluate
/// true, it's evaluated as false, and vice versa"), so it states the negated clause:
/// fewer than N rather than at least N.
///
/// The clause is a SENTENCE, so the noun it counts agrees with the count it carries:
/// "1 routing control", "2 routing controls" — a rule whose configuration needs exactly one
/// control On reads as English rather than as a template with a number dropped into it.
fn rule_condition(required_on: usize, inverted: bool) -> String {
    let controls = counted_routing_controls(required_on);
    if inverted {
        format!("Fewer than {controls} must be On")
    } else {
        format!("At least {controls} must be On")
    }
}

/// `count` routing controls, as a sentence of this API names them: the number followed by the
/// noun in the grammatical number that agrees with it — singular for exactly one, plural for
/// every other count, zero included.
///
/// Stated once, so every clause this service counts routing controls in agrees the same way.
fn counted_routing_controls(count: usize) -> String {
    let noun = if count == 1 {
        "routing control"
    } else {
        "routing controls"
    };
    format!("{count} {noun}")
}

/// The `ValidationException$Message` an update a safety rule refuses states.
///
/// Route 53 ARC words this refusal as the condition that does not hold, quoted, then the
/// remediation that gets the caller through it — the `AllowSafetyRulesOverride` guidance,
/// which is what `SafetyRulesToOverride` on the request does — and then two labelled
/// lines naming the routing controls the request asked to move and the rule that blocked
/// it, so a caller can retry overriding exactly that rule. Everything outside those three
/// slots is fixed text: the rule's name, how many of its controls are `On` and the raw
/// `RuleConfig` members are not stated.
fn safety_rule_violation_message<'a>(
    condition: &str,
    routing_control_arns: impl Iterator<Item = &'a str>,
    safety_rule_arn: &str,
) -> String {
    let routing_controls: Vec<&str> = routing_control_arns.collect();
    format!(
        "Can't update the routing control state because of a configured safety rule: \
         \"{condition}.\" To override the rule and change the state, see the guidance for \
         AllowSafetyRulesOverride in the Route 53 ARC Developer Guide. \nRouting control: \
         [{controls}] \nSafety rule: {safety_rule_arn}",
        controls = routing_controls.join(", "),
    )
}

/// The `ResourceNotFoundException$ResourceType` a routing control lookup reports.
///
/// The modelled member is documented "Hypothetical resource type that was not found",
/// so it names the KIND of resource the request addressed; both operations that take a
/// `RoutingControlArn` report it from here.
pub const ROUTING_CONTROL_RESOURCE_TYPE: &str = "RoutingControl";

/// The `ResourceNotFoundException$ResourceType` a control panel lookup reports.
pub const CONTROL_PANEL_RESOURCE_TYPE: &str = "ControlPanel";

/// What this API calls a safety rule when a refusal has to name the KIND of resource a
/// member's ARN must address ([`crate::service::resource_arn::SAFETY_RULE`]).
///
/// No lookup of this API reports a safety rule as the resource that was not found — the
/// rules a request names in `SafetyRulesToOverride` are left out of the rule evaluation
/// rather than resolved — so unlike the two above it names a resource only in that refusal,
/// in the same unspaced spelling the control plane models the resource under.
pub const SAFETY_RULE_RESOURCE_TYPE: &str = "SafetyRule";

/// The `ResourceNotFoundException$Message` for a `RoutingControlArn` that names no
/// routing control.
///
/// Route 53 ARC's cluster API words this refusal `Routing Control '<arn>' not found`:
/// the kind of resource that was looked up, then the ARN the request sent, quoted. Both
/// operations that take a `RoutingControlArn` state it from here, so they cannot word
/// the same refusal differently.
pub fn routing_control_not_found_message(routing_control_arn: &str) -> String {
    format!("Routing Control '{routing_control_arn}' not found")
}

/// The `ResourceNotFoundException$Message` for a request that addresses a SET of routing
/// controls — an entry list — one of whose members names no routing control.
///
/// Route 53 ARC words this refusal for the number of resources the request ADDRESSES: a
/// request naming ONE routing control names it in the sentence
/// ([`routing_control_not_found_message`]), while one naming a set states that one or more of
/// them was not found and nothing else. The sentence is FIXED text: it interpolates nothing
/// from the request, so it reports neither which of the entries failed to resolve nor how many
/// of them did.
pub fn resources_not_found_message() -> String {
    "One or more resources not found".to_string()
}

/// The `ResourceNotFoundException$Message` for a `ControlPanelArn` filter that names no
/// control panel.
///
/// Route 53 ARC words the control-panel refusal the other way round —
/// `Control panel not found: '<arn>'`, the quoted ARN AFTER the diagnosis — so it is
/// stated here rather than folded into
/// [`routing_control_not_found_message`].
pub fn control_panel_not_found_message(control_panel_arn: &str) -> String {
    format!("Control panel not found: '{control_panel_arn}'")
}

/// The separator between the two parts of a `ListRoutingControls` cursor: the listing it
/// was issued for, and the routing control the next page starts at.
///
/// A unit separator occurs in neither — the first part is hexadecimal and an `Arn` is
/// `^[A-Za-z0-9:./_-]*$` — so the split is unambiguous.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// The LISTING a cursor belongs to, written as the two things that decide which routing
/// controls are reported at all: the cluster endpoint the call reached (the addressed
/// cluster's own id, and the empty string for a call that named no cluster, which is
/// answered the account's whole set) and the `ControlPanelArn` filter it carries.
///
/// A cluster id is a path segment of the published address and an `Arn` cannot contain the
/// separator either, so the two fields never run together; and no cluster's id is empty, so
/// a cluster endpoint and the account-wide one never write the same listing.
fn listing_scope(
    addressed: Option<AddressedCluster<'_>>,
    control_panel_arn: Option<&str>,
) -> String {
    format!(
        "{}{CURSOR_SEPARATOR}{}",
        addressed.map_or("", AddressedCluster::id),
        control_panel_arn.unwrap_or_default()
    )
}

/// The `NextToken` a `ListRoutingControls` page of this listing hands back to resume at
/// `resume_at`, the ARN of the routing control the next page starts at.
///
/// Opaque: the caller hands it back verbatim and reads no position out of it. It is
/// authenticated under this store's key, so a value a caller assembled names no position at
/// all ([`listing_resume_position`]), and it carries the listing it was issued for as a
/// fixed-width digest, so the token's size is a property of this service rather than of the
/// request that asked for it.
///
/// The cursor names the next ITEM rather than an offset, because the set it walks is the
/// control plane's registry: a routing control created or deleted between two pages would
/// shift every offset after it, but it cannot shift the ARN this page is to resume at.
pub fn listing_page_token(
    key: &PageTokenKey,
    addressed: Option<AddressedCluster<'_>>,
    control_panel_arn: Option<&str>,
    resume_at: &str,
) -> String {
    page_token(
        key,
        &format!(
            "{}{CURSOR_SEPARATOR}{resume_at}",
            scope_digest(&listing_scope(addressed, control_panel_arn))
        ),
    )
}

/// The routing control ARN `token` resumes this listing at, or `None` for any value this
/// read did not issue for it: one this store's key did not authenticate — a value a caller
/// assembled, or one another store minted — and one issued for another listing, another
/// cluster endpoint or another `ControlPanelArn`.
///
/// A position in one cluster's walk is not a position in another's, nor in the account's,
/// so a cursor read back against a different set would omit every control of it sorting
/// below that position; the caller refuses such a token instead.
pub fn listing_resume_position(
    key: &PageTokenKey,
    addressed: Option<AddressedCluster<'_>>,
    control_panel_arn: Option<&str>,
    token: &str,
) -> Option<String> {
    let cursor = page_cursor(key, token)?;
    let (issued_for, resume_at) = cursor.split_once(CURSOR_SEPARATOR)?;
    (issued_for == scope_digest(&listing_scope(addressed, control_panel_arn)))
        .then(|| resume_at.to_string())
}

/// This service's own store (the switches) in the shared engine: call it with a
/// handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsRoute53recoveryclusterTogglecustomerapiState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsRoute53recoveryclusterTogglecustomerapiState>)
}

/// The control plane's registry in the SAME shared engine — resolved by the owning
/// crate's own accessor, so there is one copy of every cluster, control panel and
/// routing control rather than two that can drift, and one reading of where that store
/// lives.
pub fn registry<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<Registry>> {
    recovery_control_config::state::service_state(engine)
}

/// Both stores at once: what every handler of this service starts from.
pub fn stores<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Stores> {
    Some(Stores {
        registry: registry(engine)?,
        switches: service_state(engine)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the clause a blocking safety rule's condition is quoted as counts the routing
    /// controls its configuration needs `On`, with the noun in the grammatical number that
    /// AGREES with that count — singular at exactly one, plural at every other count — and the
    /// negated (`Inverted`) clause counts the same way.
    #[test]
    fn the_rule_condition_agrees_its_noun_with_the_count_it_states() {
        // (the controls the configuration needs On, the clause, the negated clause). The rows
        // span the counts a stored `RuleConfig` renders this clause from: none, exactly one —
        // the count the noun is singular at, reachable as an `ATLEAST` rule's `Threshold`, as
        // an `AND` rule over one control and as every `OR` rule — the counts either side of
        // it, and one well past them.
        let rows = [
            (
                0,
                "At least 0 routing controls must be On",
                "Fewer than 0 routing controls must be On",
            ),
            (
                1,
                "At least 1 routing control must be On",
                "Fewer than 1 routing control must be On",
            ),
            (
                2,
                "At least 2 routing controls must be On",
                "Fewer than 2 routing controls must be On",
            ),
            (
                3,
                "At least 3 routing controls must be On",
                "Fewer than 3 routing controls must be On",
            ),
            (
                11,
                "At least 11 routing controls must be On",
                "Fewer than 11 routing controls must be On",
            ),
        ];
        for (required_on, expected, expected_inverted) in rows {
            for (inverted, expected) in [(false, expected), (true, expected_inverted)] {
                let case = format!("{required_on} controls required On, inverted {inverted}");
                let actual = rule_condition(required_on, inverted);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected the clause {expected:?}, got {actual:?}"
                );
            }
        }
    }

    /// RULE: a not-found refusal of this API is worded for the number of resources the request
    /// ADDRESSES — a request naming one routing control names that ARN in the sentence, while
    /// one naming a set of them states the fixed sentence that carries nothing of the request.
    #[test]
    fn the_not_found_sentence_names_one_arn_or_none_of_them() {
        // The ARNs a request can carry, differing in partition and in whether they name a
        // Region, so the single-resource sentence is read over more than one form.
        let arns = [
            "arn:aws:route53-recovery-control::000000000000:controlpanel/p0/routingcontrol/r0",
            "arn:aws-us-gov:route53-recovery-control::000000000000:controlpanel/p1/routingcontrol/r1",
            "arn:aws:route53-recovery-control:us-east-1:000000000000:controlpanel/p2/routingcontrol/r2",
        ];
        for arn in arns {
            let named = routing_control_not_found_message(arn);
            let expected = format!("Routing Control '{arn}' not found");
            assert_eq!(
                named, expected,
                "case {arn:?}: expected the single-resource sentence {expected:?}, got {named:?}"
            );

            // The set sentence is fixed text, so the ARN of no entry appears in it.
            let set = resources_not_found_message();
            assert_eq!(
                set, "One or more resources not found",
                "case {arn:?}: expected the set sentence, got {set:?}"
            );
            assert!(
                !set.contains(arn),
                "case {arn:?}: the set sentence must carry nothing of the request, got {set:?}"
            );
        }
    }
}
