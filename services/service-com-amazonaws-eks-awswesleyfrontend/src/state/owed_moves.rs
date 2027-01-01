// SPDX-License-Identifier: CC0-1.0

//! The asynchronous moves this service's clock owes its records: WHEN they fall due, and
//! what a caller reading inside the span one runs in is told.
//!
//! Every asynchronous move of this service is recorded the same way: the call that accepts
//! it writes the transient status onto the record together with the instant the clock owes
//! the next status at, and whichever later call finds that instant passed materialises the
//! move ([`ComAmazonawsEksAwswesleyfrontendState::materialize_due_transitions`]).
//!
//! THE RULE, for a reporting call as much as for a mutating one: a call is answered from
//! the store as it stands at the instant the request ARRIVES. It materialises the
//! transitions that are already due by then — a move the clock owed at that instant
//! whether or not anybody called — and nothing else: no call starts, skips, brings forward
//! or WAITS OUT a transition that is not yet due. So the transient status a record carries
//! from the accepting call until the clock owes the next one is reported to every caller
//! that reads inside that span (`CREATING`, `UPDATING`, `DELETING`, a certificate
//! authority's `ACTIVATING` signing status, its `IN_PROGRESS` trust distribution, an
//! insights refresh's `IN_PROGRESS`, an `Update`'s `InProgress`), and every state refusal
//! that goes with it — the second change refused while an update runs, the activation
//! refused before the trust distribution completes — stands for that whole span. Amazon
//! EKS publishes those statuses as the ones a client polls on ("During an update, the
//! cluster status moves to UPDATING... When the update is complete... the cluster status
//! moves to Active", `UpdateClusterConfig`; "you can track this through the CA's
//! distributionStatus", `CreateCertificateAuthority`), which a caller can only read if the
//! call it makes inside the span answers with them.

use super::*;

/// The window inside which every move this service's clock owes a record falls due: a
/// CEILING on those spans rather than one of them, held above the longest
/// ([`CLUSTER_ACTIVATION_DELAY`], the one span of this service that a client's next call
/// does not close; every other is [`PROMPT_MOVE_SPAN`]).
///
/// Nothing that is NOT one of this service's compressed transitions — a term, a validity
/// period, a window measured in days — falls inside it, so an instant further out than
/// this window is one no transition of this service is owed at. That is what makes it the
/// instant a suite holds a due instant at to observe a record MID-MOVE: a move held past
/// this window is one the clock has not reached, however fast or slow the host runs.
pub const OWED_MOVE_SETTLEMENT_WINDOW: Duration = Duration::from_secs(5);

/// WHEN this service owes a move a client DRIVES A FLOW THROUGH: a change, an activation,
/// the asynchronous `Update` that tracks one — every move of this service except the
/// provisioning of a cluster's own control plane, which is owed the longer
/// [`CLUSTER_ACTIVATION_DELAY`] because its completion is what publishes the cluster's
/// connection surface.
///
/// It is a POSITION IN THE REQUEST SEQUENCE rather than a length of time, which is what
/// makes which status a caller reads a fact of the record rather than of how fast the host
/// runs: the move is owed at the instant immediately AFTER the call that accepted it — the
/// smallest instant this service's clock tells from it — so
///
/// * the call that ACCEPTED the move answers with the transitional status (`CREATING`,
///   `UPDATING`, `InProgress`, `DELETING`), which is where a client reads it and what the
///   state refusals of that move are judged against, because that call answers from the
///   record it has just written; and
/// * EVERY request that arrives after it, whenever it arrives, finds the move
///   materialised — never one request and not the next.
///
/// The other side of that is what a client's POLLING costs. A client waits on each move of
/// a flow by polling, and a poll loop probes BEFORE it sleeps: a probe that still finds the
/// move owed costs the flow not the span but the WHOLE poll interval it then sleeps through
/// — an interval sized for the real service, which takes minutes over these moves. Four
/// such moves cost four of those intervals, which is longer than the session a client gives
/// a create-change-teardown flow, so the flow reaches no verdict at all; a move the probe
/// after the accepting call already finds settled costs none of them, and every stage of
/// the flow settles inside one session.
///
/// * The due instant is stored on the record and materialised by whichever later call
///   finds the clock past it, so two callers read the same status and nothing sleeps.
/// * A suite that has to observe a record MID-MOVE drives the clock to hold that instant
///   past [`OWED_MOVE_SETTLEMENT_WINDOW`] rather than racing the span.
pub const PROMPT_MOVE_SPAN: Duration = Duration::from_nanos(1);

/// How long a move the clock owes a resource a client DRIVES A FLOW THROUGH
/// reports its transitional status before the next one is owed.
///
/// A client installs an add-on, reconfigures it, waits for the workload it runs and
/// removes it again — several accepted calls in ONE session, each followed by the reads
/// that observe what it started. So the span is the one this service owes every move a
/// client waits on inside a flow — a node group's activation, a cluster update's
/// ([`UPDATE_COMPLETION_DELAY`], all of them [`PROMPT_MOVE_SPAN`]) — rather than the
/// longer one it owes a teardown ([`CLUSTER_DELETION_DELAY`]) or the provisioning of a
/// cluster's own control plane ([`CLUSTER_ACTIVATION_DELAY`], the move whose completion
/// publishes a connection surface a client must not see early): an add-on's install,
/// change and removal are no slower to settle than the node group they run on, so
/// install, reconfigure and remove reach their verdicts inside one session rather than
/// one poll interval each.
pub const DRIVEN_MOVE_SETTLEMENT_DELAY: Duration = PROMPT_MOVE_SPAN;

/// How long the asynchronous update of an ADD-ON reports `InProgress`, and the add-on it
/// changes `UPDATING`, before the clock owes the change ([`AddonRecord::apply_update`]).
///
/// An add-on update is a step of the same client-driven flow its install is, so it
/// settles in [`DRIVEN_MOVE_SETTLEMENT_DELAY`], which is the span a CLUSTER's own updates
/// take as well ([`UPDATE_COMPLETION_DELAY`]) and for the same reasons.
pub const ADDON_UPDATE_COMPLETION_DELAY: Duration = DRIVEN_MOVE_SETTLEMENT_DELAY;
