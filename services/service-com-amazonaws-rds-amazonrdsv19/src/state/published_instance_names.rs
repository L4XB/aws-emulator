// SPDX-License-Identifier: CC0-1.0

//! The endpoint NAMES this service's DB INSTANCES publish for a client to resolve, and the
//! address each one stands for, as the resolvers of this emulator reach them.
//!
//! `Endpoint$Address` is "the DNS address of the DB instance" — the value a client is handed and
//! then RESOLVES, wherever that client runs. A DB instance created with `PubliclyAccessible`
//! false is reached inside its own VPC alone — "the DNS endpoint resolves to the public IP address
//! from outside of the DB instance's virtual private cloud" is what the TRUE value asks for — so
//! the name such an instance publishes stands for the PRIVATE address it holds on the interface
//! Amazon EC2 created for it in one of its DB subnet group's subnets
//! ([`super::instance_interfaces`]), and for nothing else. A resolver anywhere is answered that
//! address: the name is published for every client, and only a client of that network can open a
//! connection to what it stands for.
//!
//! So this register answers, for the names of ONE service:
//!
//! * an instance's OWN published endpoint name: the address that instance holds in its VPC;
//! * every OTHER name under the zone those names sit in — the Region's endpoint zone, shared by
//!   every DB instance of the Region — is a name this service publishes nothing at, which the
//!   zone's own authority establishes does not exist;
//! * a name under no such zone is left to the resolver's own reading, since this service decides
//!   nothing about it.
//!
//! The sibling [`super::vpc_instance_names`] answers the same names INSIDE one VPC, where the
//! query carries the VPC it was asked in; this one is the reading for a query that carries none.
//! Both are taken PER QUERY off this service's own store, so an instance that has just been
//! created, renamed or deleted is observed by the next query, and neither holds a copy of the
//! instances or of the addresses.
//!
//! An instance whose published value is an ADDRESS rather than a name — one a client OUTSIDE the
//! VPC reaches, which publishes the address this emulator answers its plane at
//! ([`super::DbInstanceRecord::endpoint_address`]) — is answered for by nothing here: an address
//! literal is not a name a resolver is asked about.
//!
//! LOCK ORDER: the register is asked with no guard of the asking component held, and this reading
//! takes only this service's own store and releases it before answering.

use ::std::sync::Arc;

use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames, ZoneAuthority,
};

use super::ComAmazonawsRdsAmazonrdsv19State;

/// This service's store, as the register asks it about a published name.
#[derive(Clone)]
pub struct PublishedInstanceNames(::engine::ServiceState<ComAmazonawsRdsAmazonrdsv19State>);

/// Written by hand rather than derived, for the reason the in-VPC reading's own is: what is
/// diagnosable here is how many instances the store holds names for.
impl ::std::fmt::Debug for PublishedInstanceNames {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("PublishedInstanceNames")
            .field("instances", &self.0.lock().db_instances.len())
            .finish()
    }
}

impl PublishedResourceNames for PublishedInstanceNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        self.0.lock().published_instance_name_answer(name)
    }
}

/// Record this service as the publisher of its DB instances' endpoint names on `engine`, so every
/// resolver of this emulator answers them out of this service's own store.
///
/// Called when the service is mounted ([`crate::service::EmulatedService::new`]); mounting it
/// again records the same reading over the same store. Nothing is recorded on an engine that vends
/// no register, where a published name resolves to nothing, as it did before one existed.
pub fn register_as_the_published_instance_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    if let (Some(register), Some(state)) = (
        PublishedResourceNameRegister::of(engine),
        super::service_state(engine),
    ) {
        register.registering(super::ARN_NAMESPACE, Arc::new(PublishedInstanceNames(state)));
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// What this service answers for the published name `name`, and `None` for a name under no
    /// endpoint zone of its own — a name nothing of this service's is known by.
    ///
    /// The instance is the one whose published endpoint name the asked name IS, and what it stands
    /// for is the address that instance holds inside its own VPC; every other name under the zone
    /// that instance's name sits in is a name the zone establishes does not exist.
    #[must_use]
    pub fn published_instance_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = super::vpc_instance_names::asked_name(name);
        if asked.is_empty() {
            return None;
        }
        // Whether any instance publishes its endpoint name under the zone the asked name sits in,
        // which is what makes the name one this service answers for at all.
        let mut under_an_endpoint_zone = None;
        for instance in self.db_instances.values() {
            // The NAME the instance publishes and the zone it sits in, read through the one
            // reading of that question both registers of this service take
            // ([`super::vpc_instance_names::published_endpoint_name`]): an instance publishing an
            // ADDRESS names no zone, and one holding no address inside a VPC has nothing for its
            // name to stand for, so neither is answered for here.
            let (Some((published, zone)), Some(address)) = (
                super::vpc_instance_names::published_endpoint_name(instance),
                instance.private_vpc_address(),
            ) else {
                continue;
            };
            if published == asked {
                return Some(PublishedNameAnswer::Addresses(vec![address.into()]));
            }
            if super::vpc_instance_names::under_the_zone(&asked, &zone) {
                under_an_endpoint_zone = Some(zone);
            }
        }
        under_an_endpoint_zone.map(|zone| PublishedNameAnswer::Nonexistent(zone_authority(&zone)))
    }
}

/// The AUTHORITY the zone a DB instance's endpoint names sit in states for a name it publishes
/// nothing under: that zone's own `SOA`, which a negative answer carries so a resolver can cache
/// the absence (RFC 2308 §3).
///
/// The PRIMARY NAME SERVER is this machine's own name
/// (`service_common::data_plane_addressing::LOOPBACK_ZONE`): the zone is answered by the resolvers
/// of this emulator, which run here, and no name-server host is published for it. The fields
/// behind the mailbox are the tree's one reading of what the `SOA` of a zone Amazon Web Services
/// operates carries (`service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL`), so two negative
/// answers of this emulator cannot state different ones.
fn zone_authority(zone: &str) -> ZoneAuthority {
    ZoneAuthority {
        zone: zone.to_string(),
        start_of_authority: format!(
            "{}. {}",
            ::service_common::data_plane_addressing::LOOPBACK_ZONE,
            ::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL
        ),
        ttl: ::service_common::dns_record_wire::ZONE_SOA_TTL,
    }
}

#[cfg(test)]
mod tests {
    use ::std::net::{IpAddr, Ipv4Addr};

    use super::*;
    use crate::state::instances::settled_db_instance_for_tests;
    use crate::state::{ServedEndpoint, VpcNetworkInterface};

    /// The address Amazon EC2 assigned the private instance's interface, out of its subnet's range.
    const PRIVATE_ADDRESS: &str = "10.63.1.47";

    /// A store holding two DB instances of one Region: one reached only inside its VPC, which
    /// publishes the NAME of its endpoint, and one a client outside reaches, which publishes the
    /// address this emulator answers its plane at.
    fn store() -> ComAmazonawsRdsAmazonrdsv19State {
        let mut state = ComAmazonawsRdsAmazonrdsv19State::default();
        let mut private = settled_db_instance_for_tests("emu-pubname-private");
        private.engine = "mysql".to_string();
        private.publicly_accessible = false;
        private.served_endpoint = Some(ServedEndpoint {
            host: "127.0.0.1".to_string(),
            port: 41_017,
        });
        private.vpc_interface = Some(VpcNetworkInterface {
            interface_id: "eni-0a1b2c3d4e5f60718".to_string(),
            private_address: PRIVATE_ADDRESS.to_string(),
            vpc_id: "vpc-0a1b2c3d4e5f60718".to_string(),
        });
        let mut public = settled_db_instance_for_tests("emu-pubname-public");
        public.engine = "mysql".to_string();
        public.publicly_accessible = true;
        public.served_endpoint = Some(ServedEndpoint {
            host: "127.0.0.1".to_string(),
            port: 41_018,
        });
        public.vpc_interface = private.vpc_interface.clone();
        for record in [private, public] {
            state.db_instances.insert(
                (record.region.clone(), record.identifier.clone()),
                record,
            );
        }
        state
    }

    /// RULE: the endpoint NAME a DB instance publishes resolves to the private address it holds in
    /// its VPC; every other name under the zone that name sits in is established not to exist; and
    /// a name under no endpoint zone of this service — the ADDRESS a publicly accessible instance
    /// publishes among them — is a name this service decides nothing about.
    #[test]
    fn a_published_endpoint_name_resolves_to_the_address_the_instance_holds() {
        let store = store();
        let held = store
            .db_instances
            .get(&("us-west-2".to_string(), "emu-pubname-private".to_string()))
            .expect("the store holds the private instance");
        let published = held.endpoint_address();
        let address = Some(PublishedNameAnswer::Addresses(vec![IpAddr::V4(
            PRIVATE_ADDRESS
                .parse::<Ipv4Addr>()
                .expect("the fixture's address"),
        )]));
        let zone = "us-west-2.rds.amazonaws.com";
        let absent = || Some(PublishedNameAnswer::Nonexistent(zone_authority(zone)));
        // The rows span what the reading generalises over: the published name and the spellings a
        // resolver may be handed it in, another name under the same zone, a deeper name under it,
        // the name of the instance a client outside the VPC reaches (which publishes an address
        // and so no name at all), a name under another zone, and no name at all.
        let rows: &[(&str, String, Option<PublishedNameAnswer>)] = &[
            ("the published name", published.clone(), address.clone()),
            (
                "the same name fully qualified",
                format!("{published}."),
                address.clone(),
            ),
            (
                "the same name in upper case",
                published.to_ascii_uppercase(),
                address.clone(),
            ),
            (
                "an instance identifier nothing published",
                format!("emu-pubname-absent.bbbbbbbbbbbb.{zone}"),
                absent(),
            ),
            (
                "the same identifier under another minted label",
                format!("emu-pubname-private.cccccccccccc.{zone}"),
                absent(),
            ),
            (
                "a deeper name under the same zone",
                format!("writer.emu-pubname-private.bbbbbbbbbbbb.{zone}"),
                absent(),
            ),
            (
                "the name of the instance that publishes an address",
                "emu-pubname-public.bbbbbbbbbbbb.us-west-2.rds.amazonaws.com".to_string(),
                absent(),
            ),
            (
                "the address that instance publishes",
                "127.0.0.1".to_string(),
                None,
            ),
            (
                "a name under another zone",
                "db.example.com".to_string(),
                None,
            ),
            ("no name at all", String::new(), None),
        ];
        for (case, name, expected) in rows {
            let answered = store.published_instance_name_answer(name);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?} for {name:?}, got {answered:?}"
            );
        }
    }
}
