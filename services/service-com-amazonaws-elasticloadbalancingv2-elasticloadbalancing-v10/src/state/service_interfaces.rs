// SPDX-License-Identifier: CC0-1.0

//! The load balancer's OWN elastic network interfaces, in the inventory EC2 holds.
//!
//! A load balancer is reached at an ADDRESS inside the VPC it is placed in: Elastic Load
//! Balancing puts one service-managed elastic network interface in each subnet the load
//! balancer is attached to, takes a private address of that subnet for it — and, for a load
//! balancer whose nodes carry public addresses, the PUBLIC address its published name
//! resolves to beside it ([`served_node_address`], [`place_in_subnets`]), plus an IPv6
//! address out of that subnet's own IPv6 range for a load balancer whose `IpAddressType`
//! gives it IPv6 addresses ([`node_ipv6_address`]) — and those
//! interfaces are ordinary describable EC2 network
//! interfaces — the model itself carries the
//! `NetworkInterfaceType` values a load balancer's interface is of
//! (`smithy_query(query="shape",shape="NetworkInterfaceType")`: `load_balancer`,
//! `network_load_balancer`) and marks one a service created and manages through
//! `NetworkInterface$RequesterId` / `NetworkInterface$RequesterManaged`. So a client doing an
//! address-level diagnosis of its VPC — which interface is the load balancer, which address
//! belongs to it — finds them with `DescribeNetworkInterfaces`.
//!
//! Those interfaces are not this service's records: they live in the account's EC2 inventory,
//! the one `DescribeNetworkInterfaces` answers from, so they are written there — exactly as
//! another service's endpoint addresses are — rather than kept in a copy of this store that
//! no reader of that inventory can see. [`release_load_balancer_interfaces`] is the exact
//! reverse: the interfaces carry the load balancer's traffic, so they do not outlive it.
//!
//! LOCKING. The EC2 store lock is taken for one placement or release and dropped before
//! returning. The caller may hold this service's own store, so the order is always this
//! service and then EC2; EC2 never reaches this service, so no cycle exists.

use ::std::collections::BTreeSet;

use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use super::host_counts::load_balancer_dimension_value;
use super::{load_balancer_type_code, LoadBalancerRecord};

/// "The alias or Amazon Web Services account ID of the principal or service that created the
/// network interface" (`NetworkInterface$RequesterId`) for an interface Elastic Load
/// Balancing created: the alias the service is published under, which is also what the
/// `requester-id` filter of a describe selects it by.
pub const SERVICE_REQUESTER: &str = "amazon-elb";

/// The `NetworkInterfaceType` of an Application Load Balancer's own interfaces, from the
/// modelled enum's `load_balancer` member.
pub const INTERFACE_TYPE_APPLICATION: &str = "load_balancer";

/// The `NetworkInterfaceType` of a Network Load Balancer's own interfaces, from the same
/// enum's `network_load_balancer` member.
pub const INTERFACE_TYPE_NETWORK: &str = "network_load_balancer";

/// The `NetworkInterfaceType` of a Gateway Load Balancer's own interfaces, from the same
/// enum's `gateway_load_balancer` member.
pub const INTERFACE_TYPE_GATEWAY: &str = "gateway_load_balancer";

/// Which of those types the interfaces of a load balancer of `lb_type` are of — one per
/// FAMILY, as the enum names them.
#[must_use]
pub fn interface_type(lb_type: &str) -> &'static str {
    match load_balancer_type_code(lb_type) {
        "net" => INTERFACE_TYPE_NETWORK,
        "gwy" => INTERFACE_TYPE_GATEWAY,
        _ => INTERFACE_TYPE_APPLICATION,
    }
}

/// How the account's EC2 inventory describes an interface carrying the traffic of the load
/// balancer `record`, so a caller reading that inventory can tell which load balancer an
/// interface belongs to: `ELB` and the load balancer's own `<family>/<name>/<id>`.
#[must_use]
pub fn interface_description(record: &LoadBalancerRecord) -> String {
    format!("ELB {}", load_balancer_dimension_value(record))
}

/// The address this emulator SERVES the load balancer `record` at — the address its
/// published name resolves to — or `None` for a load balancer this emulator serves at no
/// address of its own, which is one of an engine that vends no listeners.
///
/// `LoadBalancer$DNSName` is the NAME a client is handed, and the address that name resolves
/// to is the socket this emulator opened for the load balancer, recorded beside the name as
/// the record's `served_authority` ([`super::load_balancer_endpoint`]). A NODE of that load
/// balancer is reached at the very same place — there is one address the load balancer
/// answers at here — so the address its name resolves to and the address its node interface
/// announces are read off that ONE value instead of being minted twice. The port that value
/// carries belongs to the socket and not to the node, so what a node announces is the HOST
/// of it.
#[must_use]
pub fn served_node_address(record: &LoadBalancerRecord) -> Option<String> {
    let host = ::service_common::data_plane_addressing::host_only(&record.served_authority);
    host.parse::<::std::net::Ipv4Addr>()
        .ok()
        .map(|address| address.to_string())
}

/// How many IPv6 addresses ONE node of a load balancer holds: `IpAddressType`'s `dualstack`
/// is "(IPv4 and IPv6 addresses)" — one address of each family per node — so a name of the
/// load balancer answers one IPv6 address per node it names, the way it answers one IPv4
/// address per node.
const IPV6_ADDRESSES_PER_NODE: usize = 1;

/// The IPv6 address the node a load balancer puts in the subnet `subnet_id` holds, or `None`
/// when that subnet has no IPv6 range of its own and there is therefore no address to take.
///
/// A node is reached at an address OF the subnet it sits in, so its IPv6 address comes out of
/// that subnet's own IPv6 CIDR block
/// ([`ec2::ComAmazonawsEc2Amazonec2State::subnet_ipv6_cidr_block`]) and out of EC2's one
/// choice-and-take of a free address in it ([`ec2::free_subnet_ipv6_addresses`], judged
/// against every address and prefix the account's interfaces already hold) — so no two
/// resources of a subnet can be handed the same address, and an address a load balancer holds
/// cannot be handed to anything else.
///
/// Nothing is minted here: an address this emulator could not take out of the subnet's range
/// leaves the node with none rather than carrying an invented one.
fn node_ipv6_address(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    subnet_id: &str,
) -> Option<String> {
    let block = store.subnet_ipv6_cidr_block(subnet_id)?;
    let taken_addresses = store.assigned_ipv6_addresses();
    let taken_prefixes = store.assigned_ipv6_prefixes();
    ec2::free_subnet_ipv6_addresses(
        &block,
        &taken_addresses,
        &taken_prefixes,
        IPV6_ADDRESSES_PER_NODE,
    )?
    .into_iter()
    .next()
}

/// Make the IPv6 addresses the interfaces `network_interface_ids` hold agree with the address
/// type `record` carries NOW, inside an inventory guard the caller already holds.
///
/// A load balancer whose `IpAddressType` gives it IPv6 addresses
/// ([`crate::state::carries_ipv6_node_addresses`]) is reached over IPv6 at its nodes, so each
/// of its node interfaces holds one address out of the IPv6 range of its own subnet
/// ([`node_ipv6_address`]); one whose type gives it none holds none, so the addresses go back
/// to the subnets they came out of. An interface that already holds one keeps it — the node
/// never stopped being reachable there — so only the delta moves, exactly as
/// [`reconcile_load_balancer_interfaces`] moves only the interfaces themselves.
fn reconcile_node_ipv6(
    store: &mut ec2::ComAmazonawsEc2Amazonec2State,
    record: &LoadBalancerRecord,
    network_interface_ids: &[String],
) {
    let carries_ipv6 = crate::state::carries_ipv6_node_addresses(&record.ip_address_type);
    for network_interface_id in network_interface_ids {
        let Some(interface) = store.network_interfaces.get(network_interface_id) else {
            continue;
        };
        let held = interface.ipv6_addresses.iter().flatten().count();
        if !carries_ipv6 {
            if held > 0 {
                if let Some(interface) = store.network_interfaces.get_mut(network_interface_id) {
                    interface.ipv6_addresses = Some(Vec::new());
                }
            }
            continue;
        }
        if held >= IPV6_ADDRESSES_PER_NODE {
            continue;
        }
        let subnet_id = interface.subnet_id.clone().unwrap_or_default();
        // The address is chosen with the inventory read-only, and written through the guard
        // afterwards, so each node's address is judged against the ones already handed out.
        let Some(address) = node_ipv6_address(store, &subnet_id) else {
            continue;
        };
        if let Some(interface) = store.network_interfaces.get_mut(network_interface_id) {
            interface
                .ipv6_addresses
                .get_or_insert_with(Vec::new)
                .push(node_ipv6_record(address));
        }
    }
}

/// How the account's inventory carries ONE IPv6 address of a load balancer's node interface:
/// the address itself, as `NetworkInterface$Ipv6Addresses` reports it.
///
/// Neither of the other two members is one this service turns on: `IsPrimaryIpv6` belongs to
/// an interface whose primary IPv6 has been enabled (`EnablePrimaryIpv6`), and
/// `PublicIpv6DnsName` to one with public DNS names.
fn node_ipv6_record(address: String) -> ec2_types::NetworkInterfaceIpv6Address {
    ec2_types::NetworkInterfaceIpv6Address {
        ipv6_address: Some(address),
        is_primary_ipv6: None,
        public_ipv6_dns_name: None,
    }
}

/// Put one service-managed interface in each subnet `record` is attached to, and answer the
/// `NetworkInterfaceId` of each one placed.
///
/// Each interface takes a private address out of its own subnet's range through the EC2
/// store's one choice-and-take, so no two resources of a subnet can be handed the same
/// address and no address a load balancer holds can be handed to anything else. A subnet the
/// inventory does not hold, and one whose range has no free address left, place no interface
/// rather than one carrying an invented address.
///
/// Nothing is placed on an engine that holds no such inventory: the interfaces are that
/// service's records, and this path never makes a second home for them.
pub fn place_load_balancer_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    record: &LoadBalancerRecord,
) -> Vec<String> {
    let Some(state) = ec2::service_state(engine) else {
        return Vec::new();
    };
    let zones: Vec<&super::AvailabilityZoneRecord> = record.availability_zones.iter().collect();
    let mut store = state.lock();
    place_in_subnets(&mut store, record, &zones)
}

/// Make the interfaces `record` holds agree with the subnets it is attached to NOW, and
/// answer the `NetworkInterfaceId` of each one it holds afterwards.
///
/// A subnet the call RETAINED keeps the interface already in it, address and id and all — the
/// load balancer never stopped being reachable there — so only the delta moves: an interface
/// in a subnet the load balancer has left is given back, and a subnet it has just been
/// attached to gets one of its own ([`place_load_balancer_interfaces`]).
///
/// `held` is what the record held before the call. On an engine with no inventory to read
/// nothing is reconciled and `held` stands, so a call cannot drop a reference to an interface
/// it could not resolve.
pub fn reconcile_load_balancer_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    record: &LoadBalancerRecord,
    held: &[String],
) -> Vec<String> {
    let Some(state) = ec2::service_state(engine) else {
        return held.to_vec();
    };
    let mut store = state.lock();
    let subnet_of = |store: &ec2::ComAmazonawsEc2Amazonec2State, id: &String| -> Option<String> {
        store
            .network_interfaces
            .get(id)
            .and_then(|interface| interface.subnet_id.clone())
    };
    let attached: BTreeSet<&str> = record
        .availability_zones
        .iter()
        .map(|zone| zone.subnet_id.as_str())
        .collect();
    let mut kept: Vec<String> = Vec::with_capacity(held.len());
    let mut covered: BTreeSet<String> = BTreeSet::new();
    for id in held {
        match subnet_of(&store, id).filter(|subnet| attached.contains(subnet.as_str())) {
            Some(subnet) => {
                let choice = record
                    .availability_zones
                    .iter()
                    .find(|zone| zone.subnet_id == subnet)
                    .and_then(|zone| {
                        zone.addresses
                            .iter()
                            .find_map(|m| m.allocation_id.as_deref())
                    });
                let current = store.allocation_id_associated_with_interface(id);
                if current.as_deref() != choice {
                    if let Some(old) = current {
                        store.detach_elastic_ip(&old);
                    }
                    if let Some(allocation) = choice {
                        bind_node(&mut store, id, allocation);
                    } else {
                        store.assign_amazon_public_ipv4(id);
                    }
                }
                covered.insert(subnet);
                kept.push(id.clone());
            }
            // An interface in a subnet this load balancer has left, and one the inventory no
            // longer holds, are both references it does not keep.
            None => {
                release_node(&mut store, id);
            }
        }
    }
    let opening: Vec<&super::AvailabilityZoneRecord> = record
        .availability_zones
        .iter()
        .filter(|zone| !covered.contains(&zone.subnet_id))
        .collect();
    kept.extend(place_in_subnets(&mut store, record, &opening));
    // And the addresses each interface holds are made to agree with the load balancer as it
    // stands now: its `IpAddressType` decides whether its nodes are reached over IPv6 as well,
    // and a call that changed that type leaves the interfaces it RETAINED to be reconciled
    // ([`reconcile_node_ipv6`]) — a freshly placed one was given its addresses above.
    reconcile_node_ipv6(&mut store, record, &kept);
    kept
}

/// Place one interface of `record` in each subnet `zones` names, inside an inventory guard
/// the caller already holds.
///
/// The one placement both [`place_load_balancer_interfaces`] and
/// [`reconcile_load_balancer_interfaces`] perform, so a load balancer's first interfaces and
/// the ones a later subnet change opens are stored identically.
fn place_in_subnets(
    store: &mut ec2::ComAmazonawsEc2Amazonec2State,
    record: &LoadBalancerRecord,
    zones: &[&super::AvailabilityZoneRecord],
) -> Vec<String> {
    let interface_type = interface_type(&record.lb_type);
    let description = interface_description(record);
    // Whether this load balancer's NODES carry public addresses, which is the one reading of
    // that scheme rule ([`super::internet_facing_placement::placement_needs_internet_gateway`],
    // which refuses such a placement in a VPC whose public addresses route nowhere).
    let public_nodes = super::internet_facing_placement::placement_needs_internet_gateway(
        record.family(),
        record.scheme.as_deref().unwrap_or_default(),
    );
    // And WHICH public address such a node carries: the address this emulator serves this
    // load balancer at, which is the address its published name resolves to
    // ([`served_node_address`]) — so a client that resolves the name and a client that reads
    // the node's address out of the EC2 inventory are pointed at the one address the load
    // balancer answers at. `None` for a load balancer this emulator serves at no address of
    // its own, whose nodes then carry an address out of Amazon's own pool as any other
    // interface of the account does.
    let node_address = public_nodes.then(|| served_node_address(record)).flatten();
    // Whether this load balancer's nodes are reached over IPv6 as well, which is its
    // `IpAddressType`'s to decide ([`crate::state::carries_ipv6_node_addresses`], this
    // crate's one reading of that pairing).
    let carries_ipv6 = crate::state::carries_ipv6_node_addresses(&record.ip_address_type);
    // The groups the load balancer carries govern traffic to its network interfaces
    // (`CreateLoadBalancer$SecurityGroups`), so they are the groups of those interfaces.
    let groups: Vec<ec2_types::GroupIdentifier> = record
        .security_groups
        .iter()
        .map(|group_id| ec2_types::GroupIdentifier {
            group_id: Some(group_id.clone()),
            group_name: None,
        })
        .collect();
    let mut placed: Vec<String> = Vec::with_capacity(zones.len());
    for zone in zones {
        let Some(subnet) = store.subnets.get(&zone.subnet_id) else {
            continue;
        };
        let (vpc_id, availability_zone, availability_zone_id, cidr_block) = (
            subnet.vpc_id.clone().unwrap_or_default(),
            subnet
                .availability_zone
                .clone()
                .unwrap_or_else(|| zone.zone_name.clone()),
            subnet.availability_zone_id.clone().unwrap_or_default(),
            subnet.cidr_block.clone(),
        );
        let Some(cidr_block) = cidr_block else {
            continue;
        };
        let Some(address) = store.mint_private_ip_in_cidr(&vpc_id, &cidr_block) else {
            continue;
        };
        // And the IPv6 address this node holds, for a load balancer whose address type gives
        // it IPv6 addresses: one out of the IPv6 range of THIS subnet ([`node_ipv6_address`]),
        // which is the range a node sitting in it is reached at.
        let ipv6_addresses: Vec<String> = match carries_ipv6 {
            true => node_ipv6_address(store, &zone.subnet_id)
                .into_iter()
                .collect(),
            false => Vec::new(),
        };
        let spec = ec2::NetworkInterfaceSpec {
            subnet_id: zone.subnet_id.clone(),
            vpc_id: vpc_id.clone(),
            availability_zone,
            availability_zone_id,
            region: record.region.clone(),
            description: description.clone(),
            interface_type: interface_type.to_string(),
            private_ip_addresses: vec![address.clone()],
            groups: groups.clone(),
            // A load balancer's interface is attached to no instance of the account: the
            // load balancer itself holds it, which is what `RequesterManaged` reports.
            attachment: None,
            requester: Some(SERVICE_REQUESTER.to_string()),
            // The load balancer carries the create's tags; its interfaces are not the
            // resource the request tagged.
            tags: Vec::new(),
            // The IPv6 address the node is reached at, and none at all for a load balancer
            // whose address type gives it none — which is every interface of an IPv4-only
            // placement.
            ipv6_addresses,
            ..Default::default()
        };
        match store.insert_network_interface(spec) {
            Some(network_interface_id) => {
                // "The nodes of an Internet-facing load balancer have public IP addresses.
                // The DNS name of an Internet-facing load balancer is publicly resolvable to
                // the public IP addresses of the nodes" (`CreateLoadBalancerInput$Scheme`),
                // and a node IS one of these interfaces — so each interface of such a load
                // balancer holds, beside its private address, the public address that name
                // resolves to: the address this emulator serves the load balancer at
                // ([`served_node_address`]), written through EC2's own one place an
                // Amazon-assigned public address of an interface comes from. An internal load
                // balancer's nodes "have only private IP addresses", so theirs hold none, and
                // a Gateway Load Balancer carries no scheme at all.
                if let Some(id) = zone
                    .addresses
                    .iter()
                    .find_map(|m| m.allocation_id.as_deref())
                {
                    bind_node(store, &network_interface_id, id);
                } else if public_nodes {
                    let _assigned = match &node_address {
                        Some(address) => {
                            store.assign_public_ipv4_address(&network_interface_id, address)
                        }
                        None => store.assign_amazon_public_ipv4(&network_interface_id),
                    };
                }
                placed.push(network_interface_id);
            }
            None => {
                // The inventory holds no more interfaces, so the address this one would
                // have held goes back to the subnet it came out of.
                store.release_private_ip(&vpc_id, &address);
            }
        }
    }
    placed
}

/// Give the interfaces `network_interface_ids` names the security groups `group_ids`, which
/// is what a change to the load balancer's groups changes about them.
///
/// A load balancer's groups govern traffic to its network interfaces
/// (`SetSecurityGroups$SecurityGroups`), so the groups those interfaces report are the groups
/// the load balancer carries now — the interfaces themselves are not replaced, so each keeps
/// the address it holds. An interface the inventory no longer holds is left alone.
///
/// LOCKING: as [`place_load_balancer_interfaces`].
pub fn apply_load_balancer_security_groups<Eng: Send + Sync + 'static>(
    engine: &Eng,
    network_interface_ids: &[String],
    group_ids: &[String],
) {
    if network_interface_ids.is_empty() {
        return;
    }
    let Some(state) = ec2::service_state(engine) else {
        return;
    };
    let groups: Vec<ec2_types::GroupIdentifier> = group_ids
        .iter()
        .map(|group_id| ec2_types::GroupIdentifier {
            group_id: Some(group_id.clone()),
            group_name: None,
        })
        .collect();
    let mut store = state.lock();
    for network_interface_id in network_interface_ids {
        if let Some(interface) = store.network_interfaces.get_mut(network_interface_id) {
            interface.groups = Some(groups.clone());
        }
    }
}

/// Take the interfaces `network_interface_ids` names back out of the account's EC2 inventory
/// — the exact reverse of [`place_load_balancer_interfaces`], so the addresses they held can
/// be handed out again.
pub fn release_load_balancer_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    network_interface_ids: &[String],
) {
    if network_interface_ids.is_empty() {
        return;
    }
    let Some(state) = ec2::service_state(engine) else {
        return;
    };
    let mut store = state.lock();
    for network_interface_id in network_interface_ids {
        release_node(&mut store, network_interface_id);
    }
}

/// Resolve only elastic allocations held by EC2. A create with the same
/// settings may retain its own interfaces. A second balancer may not use them.
pub(crate) fn resolve_allocations<Eng: Send + Sync + 'static>(
    engine: &Eng,
    zones: &mut [super::AvailabilityZoneRecord],
    owner: Option<&LoadBalancerRecord>,
    inventory: &super::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State,
) -> Result<(), String> {
    if !zones
        .iter()
        .flat_map(|z| &z.addresses)
        .any(|a| a.allocation_id.is_some())
    {
        return Ok(());
    }
    let held = owner.map_or(&[][..], |lb| lb.network_interface_ids.as_slice());
    let mut occupied = BTreeSet::new();
    for lb in inventory.load_balancers.values() {
        if owner.is_some_and(|kept| kept.arn == lb.arn) {
            continue;
        }
        for zone in &lb.availability_zones {
            occupied.extend(
                zone.addresses
                    .iter()
                    .filter_map(|m| m.allocation_id.as_deref()),
            );
        }
    }
    let Some(state) = ec2::service_state(engine) else {
        return Ok(());
    };
    let store = state.lock();
    let mut ids = BTreeSet::new();
    for zone in zones {
        for mapping in &mut zone.addresses {
            let Some(id) = mapping.allocation_id.as_deref() else {
                continue;
            };
            if !ids.insert(id) {
                return Err(format!(
                    "Allocation {id} cannot be used in multiple subnets"
                ));
            }
            // The Query lookup handles an unknown allocation. Without an EC2
            // inventory, a stored mapping alone is not an allocation.
            let Some(address) = store.addresses.get(id) else {
                continue;
            };
            if occupied.contains(id) {
                return Err(format!("Allocation {id} is already in use"));
            }
            if address.association_id.is_some()
                && !address.network_interface_id.as_ref().is_some_and(|eni| {
                    held.contains(eni)
                        && store
                            .network_interfaces
                            .get(eni)
                            .and_then(|nic| nic.subnet_id.as_ref())
                            == Some(&zone.subnet_id)
                })
            {
                return Err(format!("Allocation {id} is already in use"));
            }
            mapping.public_ip = address.public_ip.clone();
        }
    }
    Ok(())
}

/// Free only the allocation that is currently associated with this interface.
/// Removing an NLB must leave the customer's allocation available for reuse.
fn release_node(store: &mut ec2::ComAmazonawsEc2Amazonec2State, eni: &str) {
    if let Some(id) = store.allocation_id_associated_with_interface(eni) {
        store.detach_elastic_ip(&id);
    }
    let _ = store.remove_network_interface(eni);
}

fn bind_node(store: &mut ec2::ComAmazonawsEc2Amazonec2State, eni: &str, id: &str) {
    let Some(address) = store.addresses.get(id) else {
        return;
    };
    // Never force an EC2 remap from another holder.
    if address.association_id.is_some() {
        return;
    }
    let Some(interface) = store.network_interfaces.get(eni) else {
        return;
    };
    let spec = ec2::ElasticIpAssociationSpec {
        network_interface_id: Some(eni.to_owned()),
        private_ip_address: interface.private_ip_address.clone(),
        instance_id: None,
    };
    store.associate_elastic_ip(id, &spec);
}
