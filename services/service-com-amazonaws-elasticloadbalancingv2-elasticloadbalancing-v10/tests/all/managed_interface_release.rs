// SPDX-License-Identifier: CC0-1.0

//! The LIFETIME of the service-managed elastic network interfaces Elastic Load Balancing
//! places for a load balancer, in the account's EC2 inventory.
//!
//! The rule under test: **a requester-managed elastic network interface Elastic Load
//! Balancing places for a load balancer (`NetworkInterface$RequesterId` `amazon-elb`,
//! `NetworkInterface$RequesterManaged` true, described `ELB <family>/<name>/<id>`) exists
//! exactly as long as that load balancer's attachment to the subnet the interface sits in:
//! when the load balancer is deleted, every interface it held is released from the account's
//! inventory — a `DescribeNetworkInterfaces` filtered on that load balancer's interfaces
//! reports none and each of their ids names no interface of the account — and the private
//! addresses they held go back to the subnets they came out of. Nothing else is released: an
//! interface another load balancer holds, and an interface in a subnet the load balancer
//! KEEPS, are untouched.**
//!
//! Which is what lets a client tear its network down: the documented way to find a load
//! balancer's own nodes is `DescribeNetworkInterfaces`, so a client that waits for its load
//! balancer's interfaces to drain before deleting the subnets and the VPC they pin converges
//! on an empty set once the load balancer is gone instead of polling forever against
//! interfaces reported `in-use` by a resource that no longer exists.
//!
//! The rows differ along what the rule generalises over: the FAMILY (Application, Network and
//! Gateway, whose interfaces are of three different `NetworkInterfaceType`s), the SCHEME
//! (`internet-facing`, whose nodes also hold a public address, and `internal`), and HOW MANY
//! subnets the load balancer is placed across (one, two, three) — so a release that handled
//! one family, one scheme or one count alone fails the suite. The second test is the same
//! rule over the DELTA of a `SetSubnets`, where the load balancer survives: a subnet it
//! leaves releases its interface, a subnet it keeps does not.
//!
//! The interfaces are the account's EC2 records, so every read of them goes through EC2's own
//! `DescribeNetworkInterfaces` with that service mounted beside this one on one engine
//! (`target_security_group_health_check::emulator_with_ec2`), filtered by the description
//! Elastic Load Balancing gives them — the reader the sibling suite
//! `all/node_interface_public_address.rs` already has. The awsQuery harness (`action`,
//! `call`, `p`) is `provisioning_loop`'s.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use crate::node_interface_public_address::{ec2_client, interface_description, node_interfaces};
use crate::provisioning_loop::{action, call, p};
use crate::target_security_group_health_check::emulator_with_ec2;

/// The network every row runs in: one VPC with an internet gateway attached — which AWS
/// requires of a public placement — and three subnets of it, one per zone, so a row can be
/// placed across one, two or three zones. The zones belong to the Region every request of
/// this crate's suites is signed for.
const VPC_CIDR: &str = "10.97.0.0/16";
const SUBNETS: [(&str, &str); 3] = [
    ("10.97.1.0/24", "us-west-2a"),
    ("10.97.2.0/24", "us-west-2b"),
    ("10.97.3.0/24", "us-west-2c"),
];

/// How many private addresses one of these interfaces takes out of its subnet: an interface
/// of a load balancer here is reached over IPv4 at ONE address of the subnet it sits in, so a
/// release gives back exactly one address per interface.
const ADDRESSES_PER_INTERFACE: i32 = 1;

/// One row: the load balancer to create, and the `NetworkInterfaceType` its own interfaces
/// are of.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The `Type` the create names (`LoadBalancerTypeEnum`).
    lb_type: &'static str,
    /// The `Scheme` the create names, or `None` for a family that carries none.
    scheme: Option<&'static str>,
    /// How many of [`SUBNETS`] the load balancer is placed across, which is how many
    /// interfaces it holds.
    zones: usize,
    /// The `NetworkInterfaceType` of its interfaces, from that EC2 enum's own members
    /// (`smithy_query(query="shape",shape="NetworkInterfaceType")`: `load_balancer`,
    /// `network_load_balancer`, `gateway_load_balancer`).
    interface_type: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing application load balancer across two zones",
        name: "eni-release-app-public",
        lb_type: "application",
        scheme: Some("internet-facing"),
        zones: 2,
        interface_type: "load_balancer",
    },
    Row {
        case: "an internal application load balancer across three zones",
        name: "eni-release-app-private",
        lb_type: "application",
        scheme: Some("internal"),
        zones: 3,
        interface_type: "load_balancer",
    },
    Row {
        case: "an internet-facing network load balancer in one zone",
        name: "eni-release-net-public",
        lb_type: "network",
        scheme: Some("internet-facing"),
        zones: 1,
        interface_type: "network_load_balancer",
    },
    Row {
        case: "an internal network load balancer across two zones",
        name: "eni-release-net-private",
        lb_type: "network",
        scheme: Some("internal"),
        zones: 2,
        interface_type: "network_load_balancer",
    },
    Row {
        // "You can't specify a scheme for a Gateway Load Balancer", and it carries no
        // security group either.
        case: "a gateway load balancer across two zones",
        name: "eni-release-gwy",
        lb_type: "gateway",
        scheme: None,
        zones: 2,
        interface_type: "gateway_load_balancer",
    },
];

/// The load balancer every row's delete is judged against as well: it holds interfaces in the
/// very same subnets and is never deleted, so a release that took more than the deleted load
/// balancer's own interfaces fails the suite.
const BYSTANDER: Row = Row {
    case: "the load balancer that is never deleted",
    name: "eni-release-bystander",
    lb_type: "application",
    scheme: Some("internal"),
    zones: 3,
    interface_type: "load_balancer",
};

/// The account's network: the subnets a row is placed in and the security group its load
/// balancer is associated with, all made through EC2's own API.
struct Network {
    /// The `SubnetId` of each entry of [`SUBNETS`], in that order.
    subnets: Vec<String>,
    security_group: String,
}

/// Create that network, and answer it.
async fn seed_network(ec2: &::aws_sdk_ec2::Client) -> Network {
    let vpc = ec2
        .create_vpc()
        .cidr_block(VPC_CIDR)
        .send()
        .await
        .expect("EC2 must create the suite's VPC")
        .vpc
        .and_then(|vpc| vpc.vpc_id)
        .expect("a created VPC carries its id");
    let gateway = ec2
        .create_internet_gateway()
        .send()
        .await
        .expect("EC2 must create an internet gateway")
        .internet_gateway
        .and_then(|gateway| gateway.internet_gateway_id)
        .expect("a created internet gateway carries its id");
    ec2.attach_internet_gateway()
        .internet_gateway_id(&gateway)
        .vpc_id(&vpc)
        .send()
        .await
        .expect("EC2 must attach the internet gateway to the suite's VPC");
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let subnet = ec2
            .create_subnet()
            .vpc_id(&vpc)
            .cidr_block(cidr)
            .availability_zone(zone)
            .send()
            .await
            .expect("EC2 must create the suite's subnets")
            .subnet
            .and_then(|subnet| subnet.subnet_id)
            .expect("a created subnet carries its id");
        subnets.push(subnet);
    }
    let security_group = ec2
        .create_security_group()
        .vpc_id(&vpc)
        .group_name("eni-release-group")
        .description("a group of this suite")
        .send()
        .await
        .expect("EC2 must create the suite's security group")
        .group_id
        .expect("a created security group carries its id");
    Network {
        subnets,
        security_group,
    }
}

/// How many addresses the subnet `subnet_id` has left, as EC2 reports it
/// (`Subnet$AvailableIpAddressCount`) — the account's own account of what a placement took
/// and a release gave back.
async fn available_addresses(ec2: &::aws_sdk_ec2::Client, case: &str, subnet_id: &str) -> i32 {
    ec2.describe_subnets()
        .subnet_ids(subnet_id)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must report {subnet_id}: {error:?}"))
        .subnets
        .unwrap_or_default()
        .first()
        .and_then(|subnet| subnet.available_ip_address_count)
        .unwrap_or_else(|| panic!("case {case:?}: {subnet_id} must report its free addresses"))
}

/// The subnets `row` is placed in: the id EC2 handed back for each, beside the CIDR block it
/// was created with — which is the range an interface of that subnet holds an address out of.
fn placed_in(row: &Row, network: &Network) -> Vec<(String, &'static str)> {
    network
        .subnets
        .iter()
        .zip(SUBNETS)
        .take(row.zones)
        .map(|(subnet_id, (cidr, _zone))| (subnet_id.clone(), cidr))
        .collect()
}

/// Just the ids of such a placement.
fn subnet_ids(placement: &[(String, &'static str)]) -> Vec<String> {
    placement
        .iter()
        .map(|(subnet_id, _cidr)| subnet_id.clone())
        .collect()
}

/// Create the load balancer `row` describes in `network` and answer its ARN.
async fn create(router: &MultiServiceRouter, row: &Row, network: &Network) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    if let Some(scheme) = row.scheme {
        form.push(p("Scheme", scheme));
    }
    for (index, (subnet, _cidr)) in placed_in(row, network).iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    // A Gateway Load Balancer carries no security group at all.
    if row.lb_type != "gateway" {
        form.push(p("SecurityGroups.member.1", &network.security_group));
    }
    let created = call(router, &form).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected the create to be served, got {} body {}",
        row.case, created.status, created.body
    );
    created.text("LoadBalancerArn").unwrap_or_else(|| {
        panic!(
            "case {:?}: no LoadBalancerArn in {}",
            row.case, created.body
        )
    })
}

/// Delete the load balancer `arn` names, which must be served.
async fn delete(router: &MultiServiceRouter, case: &str, arn: &str) {
    let mut form = action("DeleteLoadBalancer");
    form.push(p("LoadBalancerArn", arn));
    let deleted = call(router, &form).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected DeleteLoadBalancer to be served, got {} body {}",
        deleted.status, deleted.body
    );
}

/// Replace the subnets of the load balancer `arn` names with `subnets`, which must be served.
async fn set_subnets(router: &MultiServiceRouter, case: &str, arn: &str, subnets: &[String]) {
    let mut form = action("SetSubnets");
    form.push(p("LoadBalancerArn", arn));
    for (index, subnet) in subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected SetSubnets to be served, got {} body {}",
        reply.status, reply.body
    );
}

/// The `NetworkInterfaceId` of every interface of a reported set.
fn ids(interfaces: &[::aws_sdk_ec2::types::NetworkInterface]) -> BTreeSet<String> {
    interfaces
        .iter()
        .filter_map(|interface| interface.network_interface_id())
        .map(str::to_string)
        .collect()
}

/// The `SubnetId` of every interface of a reported set.
fn subnets_of(interfaces: &[::aws_sdk_ec2::types::NetworkInterface]) -> BTreeSet<String> {
    interfaces
        .iter()
        .filter_map(|interface| interface.subnet_id())
        .map(str::to_string)
        .collect()
}

/// Assert that `interfaces` are exactly the interfaces the rule says a load balancer of `row`
/// placed in `expected_subnets` holds: one per subnet, each service-managed, of that family's
/// own type, in use, and holding an address of the subnet it sits in.
fn assert_placed(
    row: &Row,
    interfaces: &[::aws_sdk_ec2::types::NetworkInterface],
    expected_subnets: &[(String, &'static str)],
) {
    let case = row.case;
    assert_eq!(
        interfaces.len(),
        expected_subnets.len(),
        "case {case:?}: expected one interface per subnet the load balancer is attached to, \
         got {} ({:?})",
        interfaces.len(),
        ids(interfaces)
    );
    let expected: BTreeSet<String> = subnet_ids(expected_subnets).into_iter().collect();
    let held = subnets_of(interfaces);
    assert_eq!(
        held, expected,
        "case {case:?}: expected the interfaces to sit in the subnets the load balancer is \
         attached to, got {held:?}"
    );
    for interface in interfaces {
        let reported = interface
            .network_interface_id()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            interface.requester_id(),
            Some("amazon-elb"),
            "case {case:?}: expected {reported} to name the service that created it, got {:?}",
            interface.requester_id()
        );
        assert_eq!(
            interface.requester_managed(),
            Some(true),
            "case {case:?}: expected {reported} to be reported as service-managed, got {:?}",
            interface.requester_managed()
        );
        assert_eq!(
            interface.interface_type().map(|held| held.as_str()),
            Some(row.interface_type),
            "case {case:?}: expected {reported} to be of this family's own interface type, \
             got {:?}",
            interface.interface_type()
        );
        assert_eq!(
            interface.status().map(|status| status.as_str()),
            Some("in-use"),
            "case {case:?}: expected {reported} to be held by the load balancer, got {:?}",
            interface.status()
        );
        // The address it holds is an address OF the subnet it sits in, which is what the
        // release gives back to that subnet.
        let subnet_id = interface.subnet_id().unwrap_or_default();
        let cidr = expected_subnets
            .iter()
            .find_map(|(held, cidr)| (held == subnet_id).then_some(*cidr))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {reported} sits in {subnet_id:?}, which is no subnet the \
                        load balancer is attached to"
                )
            });
        let block: ::ipnet::Ipv4Net = cidr
            .parse()
            .expect("the suite's subnets are created with readable CIDR blocks");
        let address = interface
            .private_ip_address()
            .unwrap_or_else(|| panic!("case {case:?}: expected {reported} to hold an address"));
        assert!(
            address
                .parse()
                .is_ok_and(|held: ::std::net::Ipv4Addr| block.contains(&held)),
            "case {case:?}: expected {reported} to hold an address of {subnet_id} ({cidr}), \
             got {address:?}"
        );
    }
}

/// RULE: deleting a load balancer releases every service-managed interface it held — the
/// filtered describe reports none, each id names no interface of the account, and the
/// addresses go back to the subnets — and releases nothing else.
#[tokio::test]
async fn a_deleted_load_balancers_managed_interfaces_are_released() {
    let router = emulator_with_ec2();
    let ec2 = ec2_client(&router);
    let network = seed_network(&ec2).await;

    let bystander = create(&router, &BYSTANDER, &network).await;
    let bystander_interfaces = node_interfaces(&ec2, BYSTANDER.case, &bystander).await;
    assert_placed(
        &BYSTANDER,
        &bystander_interfaces,
        &placed_in(&BYSTANDER, &network),
    );
    let bystander_ids = ids(&bystander_interfaces);

    for row in ROWS {
        let case = row.case;
        let subnets = placed_in(row, &network);
        let mut before: Vec<i32> = Vec::with_capacity(subnets.len());
        for (subnet, _cidr) in &subnets {
            before.push(available_addresses(&ec2, case, subnet).await);
        }

        let arn = create(&router, row, &network).await;
        let placed = node_interfaces(&ec2, case, &arn).await;
        assert_placed(row, &placed, &subnets);
        let placed_ids = ids(&placed);
        for ((subnet, _cidr), free_before) in subnets.iter().zip(&before) {
            let now = available_addresses(&ec2, case, subnet).await;
            assert_eq!(
                now,
                free_before - ADDRESSES_PER_INTERFACE,
                "case {case:?}: expected the placement to take one address of {subnet}, \
                 which reported {free_before} free before it and {now} after"
            );
        }

        delete(&router, case, &arn).await;

        // The poll a client makes converges: the describe filtered on this load balancer's
        // own interfaces reports none.
        let after = node_interfaces(&ec2, case, &arn).await;
        assert!(
            after.is_empty(),
            "case {case:?}: expected no interface described {:?} once the load balancer is \
             deleted, got {:?}",
            interface_description(&arn),
            ids(&after)
        );
        // And the records are GONE from the inventory rather than merely out of one filter's
        // answer: an id that names no interface of the account is refused by name.
        for id in &placed_ids {
            let refused = ec2
                .describe_network_interfaces()
                .network_interface_ids(id)
                .send()
                .await;
            let code = refused
                .as_ref()
                .err()
                .and_then(|error| error.as_service_error())
                .and_then(::aws_sdk_ec2::error::ProvideErrorMetadata::code)
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                code, "InvalidNetworkInterfaceID.NotFound",
                "case {case:?}: expected {id} to name no interface of the account once the \
                 load balancer is deleted, got {refused:?}"
            );
        }
        // The addresses they held are the subnets' again, which is what lets the subnet be
        // used — and deleted — afterwards.
        for ((subnet, _cidr), free_before) in subnets.iter().zip(&before) {
            let now = available_addresses(&ec2, case, subnet).await;
            assert_eq!(
                now, *free_before,
                "case {case:?}: expected the release to give {subnet} its address back, \
                 which reported {free_before} free before the placement and {now} after the \
                 delete"
            );
        }
        // Nothing else was released: the load balancer that was not deleted still holds
        // every interface it did.
        let bystander_now = node_interfaces(&ec2, case, &bystander).await;
        assert_eq!(
            ids(&bystander_now),
            bystander_ids,
            "case {case:?}: expected the other load balancer to keep its own interfaces, \
             got {:?}",
            ids(&bystander_now)
        );
    }
}

/// RULE, over the DELTA of a surviving load balancer: a subnet the load balancer LEAVES
/// releases the interface that was in it, a subnet it KEEPS keeps the very interface it had,
/// address and id and all, and a subnet it has just been attached to gets one of its own.
#[tokio::test]
async fn a_subnet_the_load_balancer_leaves_releases_only_its_own_interface() {
    let case = "an internal application load balancer moved off its first subnet";
    let router = emulator_with_ec2();
    let ec2 = ec2_client(&router);
    let network = seed_network(&ec2).await;

    let row = Row {
        case,
        name: "eni-release-resubnetted",
        lb_type: "application",
        scheme: Some("internal"),
        zones: 2,
        interface_type: "load_balancer",
    };
    let first_two = placed_in(&row, &network);
    let arn = create(&router, &row, &network).await;
    let placed = node_interfaces(&ec2, case, &arn).await;
    assert_placed(&row, &placed, &first_two);
    let left_behind: BTreeSet<String> = placed
        .iter()
        .filter(|interface| interface.subnet_id() == Some(network.subnets[0].as_str()))
        .filter_map(|interface| interface.network_interface_id())
        .map(str::to_string)
        .collect();
    let kept: BTreeSet<String> = placed
        .iter()
        .filter(|interface| interface.subnet_id() == Some(network.subnets[1].as_str()))
        .filter_map(|interface| interface.network_interface_id())
        .map(str::to_string)
        .collect();
    assert_eq!(
        left_behind.len(),
        1,
        "case {case:?}: the load balancer must hold one interface in its first subnet, got \
         {left_behind:?}"
    );
    assert_eq!(
        kept.len(),
        1,
        "case {case:?}: the load balancer must hold one interface in its second subnet, got \
         {kept:?}"
    );
    let free_before = available_addresses(&ec2, case, &network.subnets[0]).await;

    // The load balancer leaves its first subnet and is attached to the third instead, so one
    // interface is released, one is kept and one is new.
    let moved: Vec<(String, &'static str)> = network
        .subnets
        .iter()
        .zip(SUBNETS)
        .skip(1)
        .map(|(subnet_id, (cidr, _zone))| (subnet_id.clone(), cidr))
        .collect();
    set_subnets(&router, case, &arn, &subnet_ids(&moved)).await;

    let now = node_interfaces(&ec2, case, &arn).await;
    let settled = Row {
        zones: moved.len(),
        ..row
    };
    assert_placed(&settled, &now, &moved);
    let now_ids = ids(&now);
    assert!(
        now_ids.is_superset(&kept),
        "case {case:?}: expected the interface in the subnet the load balancer kept to stay, \
         got {now_ids:?} against {kept:?}"
    );
    assert!(
        now_ids.is_disjoint(&left_behind),
        "case {case:?}: expected the interface in the subnet the load balancer left to be \
         released, got {now_ids:?} against {left_behind:?}"
    );
    let free_now = available_addresses(&ec2, case, &network.subnets[0]).await;
    assert_eq!(
        free_now,
        free_before + ADDRESSES_PER_INTERFACE,
        "case {case:?}: expected the subnet the load balancer left to get its address back, \
         which reported {free_before} free before the change and {free_now} after"
    );

    // And the whole set drains when the load balancer itself goes, whichever subnets it was
    // holding by then.
    delete(&router, case, &arn).await;
    let drained = node_interfaces(&ec2, case, &arn).await;
    assert!(
        drained.is_empty(),
        "case {case:?}: expected no interface described {:?} once the load balancer is \
         deleted, got {:?}",
        interface_description(&arn),
        ids(&drained)
    );
}

// The same allocation is visible on the NLB and on the ENI that EC2 actually owns.
#[tokio::test]
async fn an_elastic_address_cannot_be_taken_until_its_node_leaves() {
    let router = emulator_with_ec2();
    let ec2 = ec2_client(&router);
    let net = seed_network(&ec2).await;
    let address = ec2
        .allocate_address()
        .domain(::aws_sdk_ec2::types::DomainType::Vpc)
        .send()
        .await
        .unwrap();
    let id = address.allocation_id().unwrap();
    let ip = address.public_ip().unwrap();
    let create = |name: &str| {
        let mut req = action("CreateLoadBalancer");
        req.extend([
            p("Type", "network"),
            p("Scheme", "internet-facing"),
            p("Name", name),
            p("SubnetMappings.member.1.SubnetId", &net.subnets[0]),
            p("SubnetMappings.member.1.AllocationId", id),
        ]);
        req
    };
    let first = call(&router, &create("address-owner")).await;
    assert_eq!(first.status, 200, "{}", first.body);
    let arn = first.text("LoadBalancerArn").unwrap();
    assert_eq!(first.text("IpAddress").as_deref(), Some(ip));
    assert_eq!(
        call(&router, &create("address-owner"))
            .await
            .text("LoadBalancerArn"),
        Some(arn.clone())
    );
    let rejected = call(&router, &create("other-owner")).await;
    assert_eq!(rejected.status, 400, "{}", rejected.body);
    assert_eq!(
        rejected.text("Code").as_deref(),
        Some("InvalidConfigurationRequest")
    );
    let mut other = action("CreateLoadBalancer");
    other.extend([
        p("Type", "network"),
        p("Name", "second-node"),
        p("Subnets.member.1", &net.subnets[1]),
    ]);
    let second = call(&router, &other).await.text("LoadBalancerArn").unwrap();
    let mut remap = action("SetSubnets");
    remap.extend([
        p("LoadBalancerArn", &second),
        p("SubnetMappings.member.1.SubnetId", &net.subnets[1]),
        p("SubnetMappings.member.1.AllocationId", id),
    ]);
    let denied = call(&router, &remap).await;
    assert_eq!(denied.status, 400);
    assert_eq!(
        denied.text("Code").as_deref(),
        Some("InvalidConfigurationRequest")
    );
    let held = ec2
        .describe_addresses()
        .allocation_ids(id)
        .send()
        .await
        .unwrap();
    let eni = held.addresses()[0].network_interface_id().unwrap();
    let info = ec2
        .describe_network_interfaces()
        .network_interface_ids(eni)
        .send()
        .await
        .unwrap();
    let nic = &info.network_interfaces()[0];
    assert_eq!(nic.subnet_id(), Some(net.subnets[0].as_str()));
    assert_eq!(nic.association().unwrap().allocation_id(), Some(id));
    assert_eq!(nic.association().unwrap().public_ip(), Some(ip));
    assert!(ec2
        .release_address()
        .allocation_id(id)
        .send()
        .await
        .is_err());
    let mut remove = action("DeleteLoadBalancer");
    remove.push(p("LoadBalancerArn", &arn));
    assert_eq!(call(&router, &remove).await.status, 200);
    let free = ec2
        .describe_addresses()
        .allocation_ids(id)
        .send()
        .await
        .unwrap();
    assert_eq!(free.addresses()[0].public_ip(), Some(ip));
    assert!(free.addresses()[0].association_id().is_none());
    assert_eq!(call(&router, &create("other-owner")).await.status, 200);
}
