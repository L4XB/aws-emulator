// SPDX-License-Identifier: CC0-1.0

//! The names this service's DB INSTANCES answer at inside the VPC they are placed in, as the
//! components of other crates that resolve a query asked inside that VPC reach them.
//!
//! `Endpoint$Address` is "the DNS address of the DB instance" — the name a client is told to
//! connect to — and inside the VPC the instance's DB subnet group sits in that name resolves
//! to the address the instance holds on the interface this service had Amazon EC2 create for
//! it in one of the group's subnets ([`super::instance_interfaces`]). So:
//!
//! * an instance's OWN published endpoint name answers exactly that instance's address;
//! * every OTHER name under the zone those names sit in — the Region's endpoint zone, shared
//!   by every DB instance of the Region — is a name this service publishes nothing at, which
//!   the zone's own authority establishes does not exist;
//! * a name under no such zone is left to the resolver's own reading, since this service
//!   decides nothing about it.
//!
//! An instance whose data plane this emulator serves and which a client OUTSIDE the VPC reaches
//! publishes the ADDRESS that plane is answered at rather than a name
//! ([`super::DbInstanceRecord::endpoint_address`]), so it publishes no name in any zone and this
//! register answers for none of its own: an address literal is not a name a resolver is asked
//! about. One reached only from inside the VPC publishes its NAME
//! ([`super::DbInstanceRecord::publishes_its_endpoint_name`]), which is answered here and dialled
//! through the register of the planes served in process
//! ([`announce_instance_endpoint_name`]).
//!
//! Which names those are and which address each one stands for are this service's records, so
//! this module records that reading in the register the carrying components ask
//! ([`::service_common::vpc_resource_names`]) instead of either side holding a copy of the
//! instances or the addresses. The reading is taken PER QUERY, off the very store this
//! service's own operations write — so an instance that has just been created, renamed or
//! deleted is observed by the next query.
//!
//! An instance is answered for only inside the VPC Amazon EC2 reported its interface in: the
//! same name asked in another VPC is a name nothing of that VPC holds, which is what the real
//! resolver answers for a database that is not on its network.
//!
//! LOCK ORDER: the register is asked with no guard of the carrying component held, and this
//! reading takes only this service's own store and releases it before answering.

use ::std::net::Ipv4Addr;
use ::std::sync::Arc;

use ::service_common::vpc_resource_names::{
    InVpcNameAnswer, VpcResourceNameRegister, VpcResourceNames,
};

use super::ComAmazonawsRdsAmazonrdsv19State;

/// This service's store, as the register asks it about a name.
#[derive(Clone)]
pub struct InstanceEndpointNames(::engine::ServiceState<ComAmazonawsRdsAmazonrdsv19State>);

/// Written by hand rather than derived: what is diagnosable here is how many instances the
/// store holds names for, which is read off the store itself.
impl ::std::fmt::Debug for InstanceEndpointNames {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("InstanceEndpointNames")
            .field("instances", &self.0.lock().db_instances.len())
            .finish()
    }
}

impl VpcResourceNames for InstanceEndpointNames {
    fn in_vpc_name_answer(&self, vpc_id: &str, name: &str) -> Option<InVpcNameAnswer> {
        self.0.lock().instance_endpoint_name_answer(vpc_id, name)
    }
}

/// Record this service as what answers its DB instances' endpoint names inside the engine's
/// VPCs, which the service does when it is mounted on one
/// ([`crate::service::EmulatedService::new`]).
///
/// A component of ANOTHER crate that resolves a query asked inside a VPC — the DNS server of
/// the VPC a running function is attached to — then reads the names and the addresses out of
/// that register instead of holding a copy of them.
pub fn register_as_the_vpc_instance_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    if let (Some(register), Some(state)) = (
        VpcResourceNameRegister::of(engine),
        super::service_state(engine),
    ) {
        register.registering(
            super::ARN_NAMESPACE,
            Arc::new(InstanceEndpointNames(state)),
        );
    }
}

/// Record the pair a client composes from the endpoint NAME a DB instance publishes as an address
/// the plane behind it answers at, together with the address that name is answered with inside the
/// VPC — so the value the control plane handed a client of that network really reaches this
/// instance's engine.
///
/// An instance publishes its name only where this emulator answers that name
/// ([`super::DbInstanceRecord::publishes_its_endpoint_name`]), and a client there either dials the
/// name as it stands or resolves it first and dials the address it was answered with; both are the
/// same endpoint, so both are recorded against the SAME protocol handler
/// (`service_common::dialable_data_planes`, the register an in-process client of this emulator
/// opens its connection through). Nothing is recorded for an instance that publishes the address
/// its plane is answered at, which that listener already answers at.
///
/// Called by every operation that writes what the pair is READ off — the creates and restores that
/// place the instance's interface, and the modification that changes whether the instance publishes
/// a name at all — with the instance's `served_endpoint`, `vpc_interface` and
/// `publicly_accessible` already set: the pair is read off the record itself, so what is recorded
/// here and what the control plane publishes cannot drift. A second call REPLACES what the first
/// recorded, which is what an instance that has stopped publishing a name needs.
pub fn announce_instance_endpoint_name<Eng: Send + Sync + 'static>(
    engine: &Eng,
    record: &super::DbInstanceRecord,
    endpoint: &mut super::data_plane::DbEngineEndpoint,
) {
    // An instance that publishes the ADDRESS its plane is answered at has nothing to record here:
    // the listener already answers at it. Recording nothing also WITHDRAWS the pair an earlier call
    // recorded, which is the instance that no longer publishes a name.
    let announced: Vec<String> = match (
        record.publishes_its_endpoint_name(),
        u16::try_from(record.published_port()).ok(),
    ) {
        // A port outside the range a client can dial is no pair to announce: a record under it
        // could never be matched, and the listener's own address still answers.
        (true, Some(port)) => {
            let authority = |host: String| {
                ::service_common::data_plane_addressing::host_port_authority(&host, port)
            };
            [
                Some(record.endpoint_address()),
                record.private_vpc_address().map(|address| address.to_string()),
            ]
            .into_iter()
            .flatten()
            .map(authority)
            .collect()
        }
        _ => Vec::new(),
    };
    endpoint.answer_at_announced_names(engine, announced, Vec::new());
}

/// The NAME a DB instance publishes for its endpoint and the ZONE that name sits in, for an
/// instance that publishes a name at all — in the form a name is COMPARED in ([`asked_name`]).
///
/// The value is read through the one projection the control plane publishes it by
/// ([`super::DbInstanceRecord::endpoint_address`]), so what a register answers for and what a
/// client was handed cannot drift. `None` for an instance publishing an ADDRESS, which names no
/// zone at all ([`endpoint_zone_of`]) and is no name a resolver is asked about.
///
/// The one reading of that question, asked by BOTH registers this service answers names out of —
/// the in-VPC one below and the published one
/// ([`super::published_instance_names`]) — so a change to how a published value is
/// normalised or how its zone is derived is made once.
pub(super) fn published_endpoint_name(
    instance: &super::DbInstanceRecord,
) -> Option<(String, String)> {
    let published = instance.endpoint_address().to_ascii_lowercase();
    let zone = endpoint_zone_of(&published)?.to_string();
    Some((published, zone))
}

/// `name` as a register COMPARES it: without the trailing dot of a fully qualified name and
/// case-folded, because a name is compared without regard to case (RFC 4343). The counterpart of
/// [`published_endpoint_name`], and the same reason for being stated once.
pub(super) fn asked_name(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// Whether the name `asked` sits UNDER `zone` — a name of that zone other than the zone itself,
/// which is what a zone establishes the absence of when it publishes nothing at it.
pub(super) fn under_the_zone(asked: &str, zone: &str) -> bool {
    asked.ends_with(&format!(".{zone}"))
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// What this service answers for `name` asked inside the VPC `vpc_id`, and `None` for a
    /// name under no endpoint zone of its own — a name nothing of this service's is known by.
    ///
    /// The instance is the one whose published endpoint name the asked name IS, and it answers
    /// only inside the VPC its own interface was reported in; every other name under the zone
    /// that instance's name sits in is a name the zone establishes does not exist.
    #[must_use]
    pub fn instance_endpoint_name_answer(
        &self,
        vpc_id: &str,
        name: &str,
    ) -> Option<InVpcNameAnswer> {
        let asked = asked_name(name);
        if asked.is_empty() || vpc_id.is_empty() {
            return None;
        }
        // Whether any instance of this VPC publishes its endpoint name under the zone the
        // asked name sits in, which is what makes the name one this service answers for at
        // all.
        let mut under_an_endpoint_zone = false;
        for instance in self.db_instances.values() {
            let Some(placed) = &instance.vpc_interface else {
                continue;
            };
            if placed.vpc_id != vpc_id {
                continue;
            }
            let Some((published, zone)) = published_endpoint_name(instance) else {
                continue;
            };
            if published == asked {
                // The address EC2 assigned the interface it created for this instance, which
                // is the address inside the VPC the instance answers at. One it reported in no
                // form this resolver can answer with leaves the name EXISTING and carrying no
                // address, rather than absent.
                return Some(match placed.private_address.parse::<Ipv4Addr>() {
                    Ok(address) => InVpcNameAnswer::Addresses(vec![address]),
                    Err(_) => InVpcNameAnswer::Addresses(Vec::new()),
                });
            }
            if under_the_zone(&asked, &zone) {
                under_an_endpoint_zone = true;
            }
        }
        under_an_endpoint_zone.then_some(InVpcNameAnswer::Nonexistent)
    }
}

/// The ZONE a published DB instance endpoint name sits in: everything behind its first two
/// labels — the instance's own identifier and the server-assigned label behind it
/// ([`super::mint_endpoint_host`]) — which is the zone every endpoint name of that Region
/// shares and therefore the zone this service answers out of.
///
/// `None` for a published value that is no such name: an address literal, and anything with
/// fewer labels than the form carries, neither of which names a zone at all.
pub(super) fn endpoint_zone_of(published: &str) -> Option<&str> {
    if published.parse::<::std::net::IpAddr>().is_ok() {
        return None;
    }
    let (_identifier, behind) = published.split_once('.')?;
    let (_minted, zone) = behind.split_once('.')?;
    // The zone itself is a name of more than one label; a two-label remainder is no endpoint
    // zone of this service.
    zone.contains('.').then_some(zone)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the zone a published endpoint name sits in is everything behind its first two
    /// labels, and a published value that is no such name names no zone.
    #[test]
    fn the_endpoint_zone_is_the_name_behind_the_instance_and_minted_labels() {
        // The rows span what the reading generalises over: the published forms an endpoint
        // member carries — a name in the control plane's own domain, one in the zone this
        // process announces in — and the values that are no such name at all.
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a name in the control plane's endpoint domain",
                "db1.abcdefghijkl.us-west-2.rds.amazonaws.com",
                Some("us-west-2.rds.amazonaws.com"),
            ),
            (
                "another control plane's domain",
                "db1.abcdefghijkl.eu-central-1.docdb.amazonaws.com",
                Some("eu-central-1.docdb.amazonaws.com"),
            ),
            ("an IPv4 address literal", "127.0.0.1", None),
            ("an IPv6 address literal", "::1", None),
            ("a bare host name", "localhost", None),
            ("a two-label remainder", "db1.abcdefghijkl.local", None),
        ];
        for (case, published, expected) in rows {
            let zone = endpoint_zone_of(published);
            assert_eq!(
                zone, *expected,
                "case {case:?}: expected the zone {expected:?}, got {zone:?}"
            );
        }
    }
}
