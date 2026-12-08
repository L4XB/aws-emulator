// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a `cluster` an operation cannot act in.
//!
//! A cluster-scoped operation resolves the `cluster` its request names to a record it may
//! act IN, and there are two ways that can fail — which Amazon ECS reports as two different
//! conditions:
//!
//! * a cluster record this account still HOLDS, deleted and so left
//!   [`super::CLUSTER_INACTIVE`] — the `Cluster$status` doc: "The cluster has been
//!   deleted. Clusters with an INACTIVE status may remain discoverable in your account
//!   for a period of time" — is reported as the cluster that was there and is not usable;
//! * a reference that resolves to NO cluster record is reported as not found
//!   ([`super::CLUSTER_NOT_FOUND_MESSAGE`], under `ClusterNotFoundException`).
//!
//! The selector is the cluster's own stored state, never the request
//! ([`cluster_scope_refusal`]): the same request earns a different answer only because the
//! cluster behind it is in a different state. Both sentences are fixed text — no name, id or
//! limit from the request reaches either — so a client can branch on which of the two states
//! it is in (wait for or re-create a deleted cluster; check the name or the Region for one
//! this account never held).
//!
//! WHICH error shape carries the tombstone's sentence is the call's own, because the two
//! families of cluster-scoped call report a different thing:
//!
//! * a call that asks Amazon ECS to RUN WORK in the cluster — a task launch, or the service
//!   whose scheduler runs tasks — could not resolve a cluster to run that work in, which is
//!   the condition `ClusterNotFoundException` is modelled for, so the tombstone is reported
//!   under that error with the sentence that says the cluster the call referenced was
//!   inactive ([`CLUSTER_INACTIVE_MESSAGE`], chosen by
//!   [`workload_cluster_refusal_message`]);
//! * a call that administers the cluster ITSELF — its configuration, its capacity providers,
//!   the container instances registered into it — reports the record it DID find in a status
//!   it cannot be administered in, as the client error that states the cluster was not ACTIVE
//!   ([`CLUSTER_NOT_ACTIVE_MESSAGE`], through [`crate::refuse_cluster_scope`]).
//!
//! Either way the error shape is what a client branches on first: a cluster reported not
//! found is one to create, while one reported not ACTIVE exists already.
//!
//! Which of the two a TOMBSTONE earns is the question only for a call that works in the
//! cluster. A read that answers ABOUT the record resolves the tombstone instead
//! ([`holds_cluster`](super::ComAmazonawsEcsAmazonec2containerservicev20141113State::holds_cluster)):
//! a describe that answers per NAME has a `failures` channel for the names it cannot resolve,
//! so it reports those names as `MISSING` — the resources the cluster held went with the
//! delete — and a listing of the cluster's own tasks or services answers with the records
//! there are left to list, which is none of them. That leaves the not-found refusal to a
//! reference that resolves to no record at all.
//!
//! Two operations state the TOMBSTONE in their own terms instead, under their own error
//! code, because the condition they report is the cluster's STATE as that call publishes it:
//! a write of the cluster's own settings ([`cluster_not_active_message`]) and a tagging
//! call on the deleted cluster's ARN ([`CLUSTER_INACTIVE_FOR_TAGGING_MESSAGE`], selected
//! by [`names_an_inactive_cluster`]).

use super::{ClusterRecord, CLUSTER_INACTIVE, CLUSTER_NOT_FOUND_MESSAGE};

/// `ClientException$message` for a write of a cluster's own SETTINGS against a cluster
/// record this store holds in a status that is not ACTIVE — a tombstone a delete left
/// [`CLUSTER_INACTIVE`].
///
/// The condition is the cluster's STATE, not its absence, so it is not the not-found
/// refusal: the settings write states which cluster is in the wrong state, taking the name
/// from the `cluster` the request named, and says which state it is not in. The fixed
/// words are everything but that name.
pub fn cluster_not_active_message(cluster_name: &str) -> String {
    format!("Cluster {cluster_name} is not in ACTIVE state")
}

/// `InvalidParameterException$message` for a TAGGING call whose `resourceArn` names a
/// cluster this store holds as a tombstone ([`CLUSTER_INACTIVE`]).
///
/// A deleted cluster is still discoverable, so its tag set is not read or written as if
/// the cluster were live: the call is refused as the bad parameter it carries. One fixed
/// sentence, naming no resource from the request.
pub const CLUSTER_INACTIVE_FOR_TAGGING_MESSAGE: &str =
    "The specified cluster is inactive. Specify an active cluster and try again.";

/// Whether `resource_arn` names one of the `clusters` this store holds as a TOMBSTONE — a
/// record a delete left [`CLUSTER_INACTIVE`].
///
/// `false` for an ARN that names no cluster at all: "this cluster is deleted" and "this
/// account never held this cluster" are different conditions, and the second one is the
/// not-found refusal every cluster resolution already answers.
pub fn names_an_inactive_cluster<'a>(
    clusters: impl IntoIterator<Item = &'a ClusterRecord>,
    resource_arn: &str,
) -> bool {
    clusters
        .into_iter()
        .any(|cluster| cluster.arn == resource_arn && cluster.status == CLUSTER_INACTIVE)
}

/// `ClientException$message` for a `cluster` this store HOLDS a record for in a status that
/// is not ACTIVE — the tombstone a delete leaves ([`CLUSTER_INACTIVE`]).
///
/// Fixed text: it names neither the cluster nor the request, and states the STATUS the
/// cluster is not in, which is the condition — the record was found, and it is not one an
/// operation may act in.
pub const CLUSTER_NOT_ACTIVE_MESSAGE: &str = "Cluster was not ACTIVE.";

/// `ClusterNotFoundException$message` for a call that asks Amazon ECS to RUN WORK in a
/// cluster this store holds as a tombstone — a record a delete left [`CLUSTER_INACTIVE`].
///
/// Such a call named a cluster to place tasks in and Amazon ECS has none to place them in:
/// the deleted record is not a cluster that runs anything, so the condition is the cluster
/// resolution the operation models `ClusterNotFoundException` for, and the sentence says
/// which of its two states the reference landed in. Fixed text in its entirety — it names
/// neither the cluster nor anything else the request carried.
pub const CLUSTER_INACTIVE_MESSAGE: &str = "The referenced cluster was inactive.";

/// WHICH of the two conditions a `cluster` an operation cannot act in is in, read off the
/// stored record alone ([`cluster_scope_refusal`]).
///
/// The two are different answers, not two wordings of one: a client branching on the error
/// re-creates a cluster that is not there, and waits for or re-creates a cluster that is
/// there and not usable yet, so each carries its own modelled error shape as well as its own
/// sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClusterScopeRefusal {
    /// A cluster record this store holds, in a status that is not ACTIVE: the cluster that
    /// was found and is not usable ([`CLUSTER_NOT_ACTIVE_MESSAGE`] for a call that
    /// administers the cluster, [`CLUSTER_INACTIVE_MESSAGE`] for one that runs work in it).
    NotActive,
    /// A reference that resolves to no cluster record at all: the cluster was not found
    /// ([`CLUSTER_NOT_FOUND_MESSAGE`]).
    NotFound,
}

impl ClusterScopeRefusal {
    /// The sentence this condition carries.
    pub fn message(self) -> &'static str {
        match self {
            Self::NotActive => CLUSTER_NOT_ACTIVE_MESSAGE,
            Self::NotFound => CLUSTER_NOT_FOUND_MESSAGE,
        }
    }
}

/// Which refusal a `cluster` that is not one
/// [`active_cluster`](super::ComAmazonawsEcsAmazonec2containerservicev20141113State::active_cluster)
/// names earns, chosen from the record this store holds under that name — which the caller
/// hands in, already looked up, so the choice reads off stored state and nothing else:
/// [`ClusterScopeRefusal::NotActive`] for a record whose status is [`CLUSTER_INACTIVE`], and
/// [`ClusterScopeRefusal::NotFound`] when there is no record at all.
///
/// One comparison over one borrowed record: every operation that resolves a `cluster`
/// answers the same condition the same way — through [`crate::refuse_cluster_scope`], which
/// turns this choice into that operation's own modelled error — and the answer follows the
/// stored record rather than whatever the caller sent.
pub fn cluster_scope_refusal(stored: Option<&ClusterRecord>) -> ClusterScopeRefusal {
    match stored.is_some_and(|cluster| cluster.status == CLUSTER_INACTIVE) {
        true => ClusterScopeRefusal::NotActive,
        false => ClusterScopeRefusal::NotFound,
    }
}

/// The `ClusterNotFoundException$message` a call that RUNS WORK in a cluster carries for a
/// `cluster` it cannot run that work in, chosen from the record this store holds under the
/// name the request resolved to ([`cluster_scope_refusal`]): [`CLUSTER_INACTIVE_MESSAGE`] for
/// the tombstone a delete left, and [`CLUSTER_NOT_FOUND_MESSAGE`] for a reference that
/// resolves to no record at all.
///
/// One error shape, two sentences: both conditions are the one cluster resolution failing, so
/// a client catches the modelled cluster error either way and the sentence tells it whether
/// the cluster is a deleted one to re-create or a name this account and Region never held.
pub fn workload_cluster_refusal_message(stored: Option<&ClusterRecord>) -> &'static str {
    match cluster_scope_refusal(stored) {
        ClusterScopeRefusal::NotActive => CLUSTER_INACTIVE_MESSAGE,
        ClusterScopeRefusal::NotFound => CLUSTER_NOT_FOUND_MESSAGE,
    }
}

/// Refuse a request that asks Amazon ECS to RUN WORK in a `cluster` it cannot run work in, as
/// the `ClusterNotFoundException` that condition is modelled as, carrying the sentence the
/// cluster's own stored state earns ([`workload_cluster_refusal_message`]).
///
/// `$error` is the operation's own modelled-error enum and `$stored` the record the store
/// holds under the name the request resolved to, so every task-placing operation answers this
/// one condition alike while keeping its own error type — spelled as a macro for the same
/// reason [`crate::refuse_cluster_scope`] is.
#[macro_export]
macro_rules! refuse_workload_cluster_scope {
    ($error:ident, $stored:expr) => {
        $error::ClusterNotFoundException($crate::ops::types::ClusterNotFoundException {
            message: Some($crate::state::workload_cluster_refusal_message($stored).to_string()),
        })
    };
}

/// Refuse a request whose `cluster` is not one the operation may act in, as the modelled
/// error the cluster's own stored state earns ([`crate::state::cluster_scope_refusal`]): the
/// `ClientException` that states the cluster was not ACTIVE for a record this store holds in
/// the status a delete leaves it in, and the `ClusterNotFoundException` that states the
/// cluster was not found for a reference resolving to no record at all.
///
/// This is the ADMINISTRATION family's answer: a call that asks Amazon ECS to RUN WORK in the
/// cluster reports the tombstone as the cluster it could not resolve to run that work in
/// instead ([`crate::refuse_workload_cluster_scope`]).
///
/// `$error` is the operation's own modelled-error enum and `$stored` the record the store
/// holds under the name the request resolved to, so every cluster-scoped operation answers
/// this one condition alike while keeping its own error type. Spelled as a macro because
/// those enums are one type per operation: the rule lives here once, rather than in each
/// handler.
#[macro_export]
macro_rules! refuse_cluster_scope {
    ($error:ident, $stored:expr) => {
        match $crate::state::cluster_scope_refusal($stored) {
            $crate::state::ClusterScopeRefusal::NotActive => {
                $error::ClientException($crate::ops::types::ClientException {
                    message: Some($crate::state::CLUSTER_NOT_ACTIVE_MESSAGE.to_string()),
                })
            }
            $crate::state::ClusterScopeRefusal::NotFound => $error::ClusterNotFoundException(
                $crate::ops::types::ClusterNotFoundException {
                    message: Some($crate::state::CLUSTER_NOT_FOUND_MESSAGE.to_string()),
                },
            ),
        }
    };
}
