// SPDX-License-Identifier: CC0-1.0

//! A Classic load balancer's OWN elastic network interfaces, in the inventory EC2 holds.
//!
//! A load balancer placed in a VPC is REACHED at an address inside that VPC: Elastic Load
//! Balancing puts one service-managed elastic network interface in each subnet the load balancer
//! is attached to and takes a private address of that subnet for it, and — for a load balancer
//! whose name resolves to public addresses — the public address beside it. Those interfaces are
//! ordinary describable EC2 network interfaces, marked as created and managed by the service
//! through `NetworkInterface$RequesterId` / `NetworkInterface$RequesterManaged`, so a client
//! doing an address-level diagnosis of its VPC finds them with `DescribeNetworkInterfaces` and
//! can tell which load balancer each one belongs to by its description.
//!
//! They are not this service's records: they live in the account's EC2 inventory, the one
//! `DescribeNetworkInterfaces` answers from, so they are written there rather than kept in a copy
//! of this store no reader of that inventory can see. [`release_load_balancer_interfaces`] is the
//! exact reverse — the interfaces carry the load balancer's traffic, so they do not outlive it —
//! and [`reconcile_load_balancer_interfaces`] moves only the delta when the subnets change.
//!
//! A load balancer in EC2-Classic — one placed by Availability Zone, in no VPC of the account's
//! own — has no subnet to put an interface in, so it holds none: there is nowhere for one to sit.
//!
//! LOCKING. The EC2 store lock is taken for one placement or release and dropped before
//! returning. The caller may hold this service's own store, so the order is always this service
//! and then EC2; EC2 never reaches this service, so no cycle exists.

use ::std::collections::BTreeSet;

use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use super::{LoadBalancer, SCHEME_INTERNAL};

/// "The alias or Amazon Web Services account ID of the principal or service that created the
/// network interface" (`NetworkInterface$RequesterId`) for an interface Elastic Load Balancing
/// created: the alias the service is published under, which is also what the `requester-id`
/// filter of a describe selects it by. The same alias the ELBv2 surface's own interfaces carry —
/// one service, one alias.
pub const SERVICE_REQUESTER: &str =
    ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::service_interfaces::SERVICE_REQUESTER;

/// The `NetworkInterfaceType` of a Classic load balancer's own interfaces, from the modelled
/// enum's `interface` member: the Classic surface publishes no type of its own, so its interfaces
/// are the ordinary kind, which is what `DescribeNetworkInterfaces` reports them as.
pub const INTERFACE_TYPE_CLASSIC: &str = "interface";

/// How the account's EC2 inventory describes an interface carrying the traffic of the load
/// balancer `name`, so a caller reading that inventory can tell which load balancer an interface
/// belongs to: `ELB` and the load balancer's own name, the only name a Classic load balancer has.
#[must_use]
pub fn interface_description(name: &str) -> String {
    format!("ELB {name}")
}

/// Whether the name of the load balancer `record` resolves to PUBLIC addresses, which is what its
/// scheme decides: `Scheme` is the choice between "an Internet-facing load balancer with a DNS
/// name that resolves to public IP addresses" and one "with a DNS name that resolves to private
/// IP addresses", so an `internal` load balancer's nodes carry only private addresses and every
/// other one's carry a public address beside them.
#[must_use]
pub fn carries_public_addresses(record: &LoadBalancer) -> bool {
    record.scheme != SCHEME_INTERNAL
}

/// Put one service-managed interface in each subnet `record` is attached to, and answer the
/// `NetworkInterfaceId` of each one placed.
///
/// Each interface takes a private address out of its own subnet's range through the EC2 store's
/// one choice-and-take, so no two resources of a subnet can be handed the same address and no
/// address a load balancer holds can be handed to anything else. A subnet the inventory does not
/// hold, and one whose range has no free address left, place no interface rather than one
/// carrying an invented address.
///
/// Nothing is placed on an engine that holds no such inventory: the interfaces are that service's
/// records, and this path never makes a second home for them.
pub fn place_load_balancer_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    record: &LoadBalancer,
) -> Vec<String> {
    let Some(state) = ec2::service_state(engine) else {
        return Vec::new();
    };
    let subnets: Vec<String> = record.subnets.clone();
    let mut store = state.lock();
    place_in_subnets(&mut store, region, record, &subnets)
}

/// Make the interfaces `record` holds agree with the subnets it is attached to NOW, and answer
/// the `NetworkInterfaceId` of each one it holds afterwards.
///
/// A subnet the call RETAINED keeps the interface already in it, address and id and all — the
/// load balancer never stopped being reachable there — so only the delta moves: an interface in a
/// subnet the load balancer has left is given back, and a subnet it has just been attached to
/// gets one of its own.
///
/// `held` is what the record held before the call. On an engine with no inventory to read nothing
/// is reconciled and `held` stands, so a call cannot drop a reference to an interface it could
/// not resolve.
pub fn reconcile_load_balancer_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    record: &LoadBalancer,
    held: &[String],
) -> Vec<String> {
    let Some(state) = ec2::service_state(engine) else {
        return held.to_vec();
    };
    let mut store = state.lock();
    let attached: BTreeSet<&str> = record.subnets.iter().map(String::as_str).collect();
    let mut kept: Vec<String> = Vec::with_capacity(held.len());
    let mut covered: BTreeSet<String> = BTreeSet::new();
    for id in held {
        let in_subnet = store
            .network_interfaces
            .get(id)
            .and_then(|interface| interface.subnet_id.clone())
            .filter(|subnet| attached.contains(subnet.as_str()));
        match in_subnet {
            Some(subnet) => {
                covered.insert(subnet);
                kept.push(id.clone());
            }
            // An interface in a subnet this load balancer has left, and one the inventory no
            // longer holds, are both references it does not keep.
            None => {
                let _removed = store.remove_network_interface(id);
            }
        }
    }
    let opening: Vec<String> = record
        .subnets
        .iter()
        .filter(|subnet_id| !covered.contains(*subnet_id))
        .cloned()
        .collect();
    kept.extend(place_in_subnets(&mut store, region, record, &opening));
    kept
}

/// Place one interface of `record` in each subnet `subnet_ids` names, inside an inventory guard
/// the caller already holds.
///
/// The one placement both [`place_load_balancer_interfaces`] and
/// [`reconcile_load_balancer_interfaces`] perform, so a load balancer's first interfaces and the
/// ones a later subnet change opens are stored identically.
fn place_in_subnets(
    store: &mut ec2::ComAmazonawsEc2Amazonec2State,
    region: &str,
    record: &LoadBalancer,
    subnet_ids: &[String],
) -> Vec<String> {
    let description = interface_description(&record.name);
    let public_addresses = carries_public_addresses(record);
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
    let mut placed: Vec<String> = Vec::with_capacity(subnet_ids.len());
    for subnet_id in subnet_ids {
        let Some(subnet) = store.subnets.get(subnet_id) else {
            continue;
        };
        let vpc_id = subnet.vpc_id.clone().unwrap_or_default();
        let availability_zone = subnet
            .availability_zone
            .clone()
            .or_else(|| record.subnet_zones.get(subnet_id).cloned())
            .unwrap_or_default();
        let availability_zone_id = subnet.availability_zone_id.clone().unwrap_or_default();
        let Some(cidr_block) = subnet.cidr_block.clone() else {
            continue;
        };
        let Some(address) = store.mint_private_ip_in_cidr(&vpc_id, &cidr_block) else {
            continue;
        };
        let spec = ec2::NetworkInterfaceSpec {
            subnet_id: subnet_id.clone(),
            vpc_id: vpc_id.clone(),
            availability_zone,
            availability_zone_id,
            region: region.to_string(),
            description: description.clone(),
            interface_type: INTERFACE_TYPE_CLASSIC.to_string(),
            private_ip_addresses: vec![address.clone()],
            groups: groups.clone(),
            // A load balancer's interface is attached to no instance of the account: the load
            // balancer itself holds it, which is what `RequesterManaged` reports.
            attachment: None,
            requester: Some(SERVICE_REQUESTER.to_string()),
            // The load balancer carries the create's tags; its interfaces are not the resource
            // the request tagged.
            tags: Vec::new(),
            ..Default::default()
        };
        match store.insert_network_interface(spec) {
            Some(network_interface_id) => {
                // An internet-facing load balancer's name "resolves to public IP addresses"
                // (`CreateLoadBalancer$Scheme`), and those addresses are the ones its interfaces
                // hold: each one is given a public address beside its private one, through EC2's
                // own single place an Amazon-assigned public address of an interface comes from.
                // An `internal` load balancer's name resolves to private addresses alone, so its
                // interfaces are given none.
                if public_addresses {
                    let _assigned = store.assign_amazon_public_ipv4(&network_interface_id);
                }
                placed.push(network_interface_id);
            }
            None => {
                // The inventory holds no more interfaces, so the address this one would have
                // held goes back to the subnet it came out of.
                store.release_private_ip(&vpc_id, &address);
            }
        }
    }
    placed
}

/// Take the interfaces `network_interface_ids` names back out of the account's EC2 inventory —
/// the exact reverse of [`place_load_balancer_interfaces`], so the addresses they held can be
/// handed out again.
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
        let _removed = store.remove_network_interface(network_interface_id);
    }
}
