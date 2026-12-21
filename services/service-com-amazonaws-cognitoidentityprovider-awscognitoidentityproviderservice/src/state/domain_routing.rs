// SPDX-License-Identifier: CC0-1.0

//! WHERE a user pool's hosted domain may send its traffic: the Regions a
//! `Routing` configuration may name, and the one sentence a configuration naming
//! another Region is refused with.
//!
//! `RoutingType` "specifies routing configuration for user pool domains. Contains
//! failover settings for multi-region deployments", and its `Failover` names "the
//! secondary Amazon Web Services Region to use for failover when the primary
//! region becomes unavailable" (`FailoverType.SecondaryRegion` in this service's
//! model). A Region can only be named as that failover target while the pool HAS
//! a replica there: the configuration is a standing instruction for a failover
//! that happens later, so what it needs is a copy of the pool in that Region, not
//! a copy already taking end-user traffic — a replica "has been created, but is
//! not accepting requests for end-users" while it is `INACTIVE`
//! (`UserPoolReplicaType.Status`), and `UpdateUserPoolReplica` is how a caller
//! later "modif[ies] the status to activate or deactivate the replica". A
//! configuration naming a Region the pool holds NO replica in names a failover
//! target that does not exist: it is refused as a bad parameter
//! ([`region_not_active_message`]) and nothing of the request is applied.
//!
//! Which Regions hold a replica is read through the same reader
//! `ListUserPoolReplicas` renders ([`UserPool::to_replica_in`]), so the Region a
//! refusal reports is exactly the Region that listing reports no replica in.
//!
//! A child module of [`super`] rather than more of `state.rs`: which Regions a
//! domain may route to is one concern, asked by every operation that writes a
//! domain's `Routing`.

use super::*;

/// The sentence a `Routing` naming a Region the pool is not active in is refused
/// with. Its one variable part is that Region — the value the request carried in
/// `Routing.Failover.SecondaryRegion` — and nothing else of the request, the pool
/// or its replicas is quoted into it.
#[must_use]
pub fn region_not_active_message(region: &str) -> String {
    format!("Region {region} is not active for the user pool")
}

impl UserPool {
    /// Whether this pool HOLDS a replica in `region` as of `now`, whatever status
    /// that replica reports.
    ///
    /// Read through [`UserPool::to_replica_in`], the one reader
    /// `ListUserPoolReplicas` renders a Region's entry from, so this question and
    /// that listing cannot disagree: the pool's OWN Region holds the primary
    /// replica; a Region a `CreateUserPoolReplica` provisioned holds a secondary
    /// one from the moment of that call, whether it is still coming up, settled
    /// and not yet activated, activated, or on its way out; and a Region whose
    /// replica a delete has finished removing holds none again.
    ///
    /// A pure read: a replica whose removal the clock has already made due is
    /// computed as gone rather than written away, so asking this changes nothing
    /// a later caller sees.
    #[must_use]
    pub fn holds_replica_in_region(&self, region: &str, now: SystemTime) -> bool {
        self.to_replica_in(region, now).is_some()
    }

    /// The refusal the `routing` a request submits for one of this pool's domains
    /// earns, or `None` when the Region it names is one this pool holds a replica
    /// in as of `now`.
    ///
    /// A `Routing` carrying no `Failover` names no Region, so it asks for nothing
    /// this rule is about.
    #[must_use]
    pub fn domain_routing_defect(&self, routing: &RoutingType, now: SystemTime) -> Option<String> {
        let failover = routing.failover.as_ref()?;
        let region = failover.secondary_region.as_str();
        (!self.holds_replica_in_region(region, now)).then(|| region_not_active_message(region))
    }
}
