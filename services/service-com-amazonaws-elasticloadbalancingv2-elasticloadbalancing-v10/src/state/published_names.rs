// SPDX-License-Identifier: CC0-1.0

//! The DNS names a load balancer PUBLISHES, and the node addresses each one resolves to.
//!
//! `LoadBalancer$DNSName` is "the public DNS name of the load balancer" — the value a client is
//! handed and then RESOLVES — and Elastic Load Balancing publishes a second name beside it for
//! every Availability Zone the load balancer has a node in: the zone's own name prefixed to the
//! load balancer's, which a client that wants ONE zone's nodes resolves instead of the whole
//! load balancer's name. So one load balancer publishes a FAMILY of names, and what each one
//! stands for follows from one rule:
//!
//! * the load balancer's own name resolves to the addresses of EVERY node it has;
//! * `<zone>.<name>` resolves to the addresses of the nodes in THAT zone alone;
//! * `<zone>.<name>` naming a zone the load balancer has no node in resolves to nothing, which
//!   is the name that does not exist a resolver answers `NXDOMAIN` for, carrying the `SOA` of
//!   the zone the load balancer's own name sits in ([`zone_authority`]) — so a client can tell
//!   a zone with a node from a zone the load balancer is not attached to, which is the whole
//!   point of resolving a zonal name.
//!
//! The value the control plane PUBLISHES is either that name itself — for a load balancer every
//! client of which is one inside the emulated network, which resolves the names this emulator
//! publishes — or that name on the PORT this emulator serves the load balancer at, for one whose
//! clients sit outside this process and resolve none of them
//! ([`super::load_balancer_endpoint`], which states the reading in full). Either way the value is
//! one a client was HANDED and then RESOLVES — `DNSName` is "the public DNS name of the load
//! balancer" — so it stands for this load balancer's NODES exactly as the name Elastic Load
//! Balancing's own form gives it does ([`super::LoadBalancerRecord::published_host`]): both are
//! answered here, with the zonal names sitting under each ([`published_names`]). What such a value
//! never resolves to is ITSELF: the address this emulator serves the load balancer at stands in
//! for a node only where the value asked about is a NAME, because a resolver asked for an address
//! answers nothing — an address is dialled as it stands
//! ([`PublishedLoadBalancerNames::asked`]). The zone a name of this load balancer sits in is that
//! name's ([`zone_authority`]).
//!
//! WHICH addresses a node answers at is the SCHEME's and the ADDRESS TYPE's: "the nodes of an
//! Internet-facing load balancer have public IP addresses. … The DNS name of an Internet-facing
//! load balancer is publicly resolvable to the public IP addresses of the nodes", while "the
//! nodes of an internal load balancer have only private IP addresses … the DNS name of an
//! internal load balancer is publicly resolvable to the private IP addresses of the nodes"
//! (`CreateLoadBalancerInput$Scheme`) — and every `IpAddressType` but `ipv4` gives the load
//! balancer IPv6 addresses beside them, one per node out of the IPv6 range of that node's own
//! subnet ([`super::service_interfaces`]). A NODE is one of the service-managed elastic network
//! interfaces this service places in each subnet the load balancer is attached to, so the
//! addresses are read off the account's EC2 inventory at the instant the name is resolved — the
//! same records `DescribeNetworkInterfaces` answers with — and never minted here.
//!
//! The names are answered through the register the owning service records itself in
//! ([`::service_common::published_resource_names`]), which is what the resolvers of this
//! emulator ask: the service is recorded when it is mounted ([`register_published_names`]) and
//! every question is answered out of this store and EC2's, so a load balancer that has been
//! attached to another subnet, had its scheme's addresses change or been deleted is answered
//! out of what the two services hold NOW.
//!
//! This is the DNS half of the published value; the socket that answers AT the address is
//! [`super::load_balancer_endpoint`], and what a request addressed there is answered with is
//! [`crate::service::data_plane`].
//!
//! LOCK ORDER: this service's store is taken first and released before EC2's, exactly as
//! [`super::service_interfaces`] takes them — EC2 never reaches this service, so no cycle
//! exists.

use ::std::net::IpAddr;
use ::std::sync::Arc;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames, ZoneAuthority,
};

use super::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State as ElbState;

/// Record this service as the publisher of its load balancers' names on `engine`, so every
/// resolver of this emulator answers them out of this service's own store.
///
/// Called when the service is mounted; mounting it again records the same reading over the same
/// stores. Nothing is recorded on an engine that vends no register, where a published name
/// simply resolves to nothing, as it did before one existed.
pub fn register_published_names<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(register) = PublishedResourceNameRegister::of(engine) else {
        return;
    };
    let Some(state) = super::service_state(engine) else {
        return;
    };
    register.registering(
        super::SERVICE_NAMESPACE,
        Arc::new(PublishedLoadBalancerNames {
            state,
            interfaces: ec2::service_state(engine),
        }),
    );
}

/// The names this service publishes, read off the two stores that hold the facts: the load
/// balancers and the account's network interfaces.
struct PublishedLoadBalancerNames {
    /// The ONE shared store the control plane writes, so a name is answered out of the load
    /// balancer a create, a `SetSubnets` or a delete has just persisted.
    state: ::engine::ServiceState<ElbState>,
    /// The account's EC2 inventory, where a load balancer's own node interfaces live
    /// ([`super::service_interfaces`]); `None` on an engine that holds none, and then a node's
    /// address is the one address this emulator serves the load balancer at.
    interfaces: Option<::engine::ServiceState<ec2::ComAmazonawsEc2Amazonec2State>>,
}

/// What ONE load balancer's published names come to for the name asked about: which of its own
/// node interfaces the name names, and whether their public or their private addresses are what
/// it resolves to.
struct Asked {
    /// The interfaces this load balancer holds in the account's inventory
    /// ([`super::LoadBalancerRecord::network_interface_ids`]) — its OWN nodes, so an interface
    /// of the account in one of the same subnets, and the node of another load balancer beside
    /// it, is never answered as one of this load balancer's.
    interfaces: Vec<String>,
    /// The subnets whose nodes the name names: every subnet the load balancer is attached to for
    /// its own name, and the one subnet of a zone for that zone's name.
    subnets: Vec<String>,
    /// Whether this load balancer's nodes carry PUBLIC addresses, which is what its scheme
    /// decides ([`super::internet_facing_placement::placement_needs_internet_gateway`], this
    /// crate's one reading of that rule).
    public_nodes: bool,
    /// The `host` of the address this emulator serves the load balancer at, for a load balancer
    /// whose nodes the account's inventory holds no interface for — there is no interface to
    /// read an address off, and the one address it answers at is where its nodes are.
    served_host: Option<IpAddr>,
}

impl PublishedResourceNames for PublishedLoadBalancerNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = normalized(name);
        if asked.is_empty() {
            return None;
        }
        let (published, addresses) = match self.asked(&asked)? {
            Named::Nodes(published, asked) => (published, self.node_addresses(&asked)),
            Named::Absent(published) => (published, Vec::new()),
        };
        // A name of this load balancer's that names NO address — one whose nodes the account's
        // inventory holds nothing for, on an emulator serving it at no address of its own — is
        // still a name the zone it sits in decides: it is answered as one that does not exist,
        // with that zone's authority, rather than as an answer carrying no address.
        if addresses.is_empty() {
            return Some(PublishedNameAnswer::Nonexistent(zone_authority(&published)));
        }
        Some(PublishedNameAnswer::Addresses(addresses))
    }
}

/// What the name asked about is, for the load balancer whose own published name it sits under:
/// the nodes it names, or no name of that load balancer at all. Both carry that load balancer's
/// published name, which is what the zone deciding the name is read off ([`zone_authority`]).
enum Named {
    /// The name names nodes of the load balancer — every one of them, or one zone's.
    Nodes(String, Asked),
    /// The name sits under the load balancer's own published name and the load balancer
    /// publishes nothing under it: the zonal name of a zone it has no node in, and any other
    /// label somebody put in front of its name.
    Absent(String),
}

impl PublishedLoadBalancerNames {
    /// What `asked` names, as [`Named`] states it, or `None` for a name that sits under no load
    /// balancer's published name at all — a name this service decides nothing about.
    fn asked(&self, asked: &str) -> Option<Named> {
        let store = self.state.lock();
        for record in store.load_balancers.values() {
            // Every value this load balancer PUBLISHES for a client to reach it by
            // ([`published_names`]), because each one is a value a client was handed and then
            // resolves. The zone every name of this load balancer sits in is the matched
            // value's ([`zone_authority`]).
            for published in published_names(record) {
                let Some(zonal) = (match asked == published {
                    true => Some(None),
                    false => asked
                        .strip_suffix(published.as_str())
                        .and_then(|label| label.strip_suffix('.'))
                        .map(Some),
                }) else {
                    continue;
                };
                let subnets: Vec<String> = match zonal {
                    // The load balancer's own name: every node it has.
                    None => record
                        .availability_zones
                        .iter()
                        .map(|zone| zone.subnet_id.clone())
                        .collect(),
                    // One zone's name: the node in that zone alone, and nothing at all for a
                    // zone this load balancer is not attached to.
                    Some(label) => record
                        .availability_zones
                        .iter()
                        .filter(|zone| zone.zone_name.eq_ignore_ascii_case(label))
                        .map(|zone| zone.subnet_id.clone())
                        .collect(),
                };
                if subnets.is_empty() {
                    // A name under this load balancer's own name that it publishes nothing
                    // under: the zone its name sits in is what says so.
                    return Some(Named::Absent(published));
                }
                return Some(Named::Nodes(
                    published,
                    Asked {
                        interfaces: record.network_interface_ids.clone(),
                        subnets,
                        public_nodes:
                            super::internet_facing_placement::placement_needs_internet_gateway(
                                record.family(),
                                record.scheme.as_deref().unwrap_or_default(),
                            ),
                        // The address this emulator serves the load balancer at stands in for a
                        // node only where the value ASKED about is a NAME: a resolver asked for
                        // an address answers nothing about it — an address is dialled as it
                        // stands, and answering it with itself would make the published address
                        // a name a resolver resolves, which no address is.
                        served_host: match is_a_host_name(asked) {
                            true => super::service_interfaces::served_node_address(record)
                                .and_then(|host| host.parse::<IpAddr>().ok()),
                            false => None,
                        },
                    },
                ));
            }
        }
        None
    }

    /// The addresses the nodes of `asked` in its subnets answer at: the public address of each
    /// node for a load balancer whose scheme gives its nodes one, and the private address of
    /// each otherwise, read off the account's own inventory.
    ///
    /// A load balancer the inventory holds no interface for — one placed where there was no
    /// inventory to put one in — is answered at the one address this emulator serves it at,
    /// which is where its nodes are reached here.
    fn node_addresses(&self, asked: &Asked) -> Vec<IpAddr> {
        let mut addresses: Vec<IpAddr> = Vec::new();
        if let Some(state) = &self.interfaces {
            let store = state.lock();
            for (network_interface_id, interface) in &store.network_interfaces {
                let is_a_node = asked
                    .interfaces
                    .iter()
                    .any(|held| held == network_interface_id)
                    && interface
                        .subnet_id
                        .as_deref()
                        .is_some_and(|subnet| asked.subnets.iter().any(|held| held == subnet));
                if !is_a_node {
                    continue;
                }
                let held = match asked.public_nodes {
                    true => interface
                        .association
                        .as_ref()
                        .and_then(|association| association.public_ip.clone()),
                    false => interface.private_ip_address.clone(),
                };
                for address in held
                    .into_iter()
                    .chain(interface_ipv6_addresses(interface))
                    .filter_map(|address| address.parse::<IpAddr>().ok())
                {
                    if !addresses.contains(&address) {
                        addresses.push(address);
                    }
                }
            }
        }
        if addresses.is_empty() {
            addresses.extend(asked.served_host);
        }
        // IPv4 first, as a resolver that prefers it answers.
        addresses.sort_by_key(|address| (address.is_ipv6(), address.to_string()));
        addresses
    }
}

/// Every NAME ONE load balancer publishes for a client to resolve it by, in the form a name is
/// compared in ([`normalized`]) and empty for a load balancer that has none: the NAME Elastic
/// Load Balancing's own form gives it ([`super::LoadBalancerRecord::published_host`]).
///
/// That name is the `DNSName` the control plane hands a client where every client of the load
/// balancer is one inside the emulated network; where a client sits outside this process, the
/// control plane hands it that name on the PORT this emulator serves the load balancer at
/// ([`super::load_balancer_endpoint`]) — and such a value is an ADDRESS rather than a name: a
/// resolver is asked for a host name, and a name with a port written into it is no host name at
/// all, so no resolver of this emulator answers it. Each zonal name of the load balancer sits
/// under its NAME, exactly as it sits under its own name.
fn published_names(record: &super::LoadBalancerRecord) -> Vec<String> {
    let named = normalized(&record.published_host);
    match named.is_empty() {
        true => Vec::new(),
        false => vec![named],
    }
}

/// Whether `value` is a host NAME rather than an ADDRESS a client dials: a value carrying no port
/// and no address literal, which is what a resolver answers an address OF at all.
fn is_a_host_name(value: &str) -> bool {
    let host = ::service_common::data_plane_addressing::host_only(value);
    host == value && !value.starts_with('[') && value.parse::<IpAddr>().is_err()
}

/// The IPv6 addresses one interface holds, for a load balancer reached over IPv6 as well: the
/// values `NetworkInterface$Ipv6Addresses` carries.
fn interface_ipv6_addresses(
    interface: &::service_com_amazonaws_ec2_amazonec2::ops::types::NetworkInterface,
) -> Vec<String> {
    interface
        .ipv6_addresses
        .iter()
        .flatten()
        .filter_map(|held| held.ipv6_address.clone())
        .collect()
}

/// `name` as it is compared: without the trailing dot that spells the root explicitly, and
/// case-folded, because a name is compared without regard to case (RFC 4343).
fn normalized(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// The TTL the `SOA` of the zone a load balancer's names sit in carries, and the fields that
/// follow its mailbox: the serial, refresh, retry, expire and minimum an `SOA` value states
/// (RFC 1035 §3.3.13) — read through the tree's one reading of what the `SOA` of a zone Amazon
/// Web Services operates carries
/// ([`::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL`]), so two negative answers of this
/// emulator cannot state different ones.
///
/// The PRIMARY NAME SERVER is this machine's own name
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]): the zone is answered by the
/// resolvers of this emulator, which run here, and no name-server host is published for it — so
/// the record names where the authority really is rather than a host of AWS's own that nothing
/// here answers at.
fn zone_start_of_authority() -> String {
    format!(
        "{}. {}",
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
        ::service_common::dns_record_wire::ZONE_SOA_RDATA_TAIL
    )
}

/// The AUTHORITY the zone a load balancer's names sit in states for a name it publishes nothing
/// under: that zone's own `SOA`, which a negative answer carries so a resolver can cache the
/// absence (RFC 2308 §3).
///
/// The ZONE is the published name without its first label — that label names the load balancer
/// itself, and the rest is the zone its name and every zonal name beside it sit in. A published
/// name of one label alone sits in no zone below the root, and then it is its own authority.
///
/// A published value that is an ADDRESS of this machine rather than a name
/// ([`super::LoadBalancerRecord::dns_name`], the address this emulator answers the load balancer
/// on) names no zone to take a label off: it names the interface the core binds its listeners
/// on, and the zone reserved for that interface
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]) is the one the names under it
/// sit in.
fn zone_authority(published: &str) -> ZoneAuthority {
    let host = ::service_common::data_plane_addressing::host_only(published);
    let zone = match host.parse::<IpAddr>().is_ok() {
        true => ::service_common::data_plane_addressing::LOOPBACK_ZONE.to_string(),
        false => published
            .split_once('.')
            .map_or(published, |(_label, zone)| zone)
            .to_string(),
    };
    ZoneAuthority {
        start_of_authority: zone_start_of_authority(),
        zone,
        ttl: ::service_common::dns_record_wire::ZONE_SOA_TTL,
    }
}
