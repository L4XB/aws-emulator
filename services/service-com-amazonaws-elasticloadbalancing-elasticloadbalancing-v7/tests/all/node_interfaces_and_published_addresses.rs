// SPDX-License-Identifier: CC0-1.0

//! The NODES a Classic load balancer placed in a VPC is reached at: the service-managed elastic
//! network interfaces it holds in the account's EC2 inventory, and the addresses its published
//! `DNSName` therefore stands for.
//!
//! RULE: **a load balancer placed in a VPC holds one service-managed elastic network interface in
//! each subnet it is attached to, taking a private address of that subnet for it; those
//! interfaces are the account's own EC2 records, so `DescribeNetworkInterfaces` reports them —
//! marked as created and managed by the service, described by the load balancer they carry the
//! traffic of — and the name the load balancer publishes stands for exactly their addresses:
//! "an Internet-facing load balancer with a DNS name that resolves to public IP addresses" and an
//! `internal` one "with a DNS name that resolves to private IP addresses"
//! (`CreateLoadBalancer$Scheme`). The interfaces carry that load balancer's traffic, so they do
//! not outlive it.**
//!
//! Whatever RESOLVES a name of this emulator — the authoritative name servers of a hosted zone
//! holding an alias to this load balancer among them — reads those addresses out of the register
//! this service records its published names in (`service_common::published_resource_names`),
//! which is the second half asserted here: the register's answer for the published name is the
//! very set of addresses the inventory reports, and the condition it states for the load balancer
//! is whether one of its registered instances is in service.
//!
//! The rows span what the rule generalises over: the scheme (`internal`, whose name stands for
//! the private addresses, and `internet-facing`, whose nodes carry a public address beside
//! them), how many subnets the load balancer is attached to (one, two), and a load balancer
//! placed by Availability Zone alone, which has no subnet to put an interface in.
//!
//! Every request goes through the awsQuery protocol on the multi-service router (see
//! `super::wire`), with Amazon EC2 mounted on the SAME engine, so what is asserted is the HTTP
//! behaviour of both services over one account's records.

use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::state::service_interfaces::SERVICE_REQUESTER;
use service_common::published_resource_names::PublishedResourceNameRegister;
use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, ec2_call, emulator_with_ec2, find, kid_text, param, parse, Element, Wire};

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The `NetworkInterfaceType` a Classic load balancer's own interfaces are of.
const INTERFACE_TYPE: &str = "interface";

/// The `NetworkInterface$Status` of an interface a service holds for one of its resources.
const IN_USE: &str = "in-use";

/// One id out of an EC2 answer: the first element named `tag`, which is how EC2's own ec2Query
/// envelopes carry the id of the resource a create minted.
async fn ec2_id(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    tag: &str,
) -> String {
    let answer = ec2_call(router, REGION, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {action} must answer 200, got {}",
        answer.body
    );
    find(&parse(&answer.body), tag)
        .and_then(Element::text)
        .unwrap_or_else(|| panic!("case {case:?}: no {tag} in {}", answer.body))
        .to_string()
}

/// What one interface the inventory reports comes to, for the facts this suite asserts.
#[derive(Debug)]
struct Reported {
    subnet_id: String,
    vpc_id: String,
    private_address: String,
    public_address: Option<String>,
    interface_type: String,
    status: String,
    requester_id: String,
    requester_managed: String,
}

/// The interfaces `DescribeNetworkInterfaces` reports for the load balancer `name`, selected the
/// way a client doing an address-level diagnosis of its VPC selects them: by the DESCRIPTION the
/// service gives an interface it created for one of its resources.
async fn reported_interfaces(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<Reported> {
    let answer = ec2_call(
        router,
        REGION,
        "DescribeNetworkInterfaces",
        &[
            param("Filter.1.Name", "description"),
            param("Filter.1.Value.1", &format!("ELB {name}")),
        ],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: DescribeNetworkInterfaces must answer 200, got {}",
        answer.body
    );
    let document = parse(&answer.body);
    let Some(reported) = find(&document, "networkInterfaceSet") else {
        return Vec::new();
    };
    reported
        .children()
        .filter(|node| node.name == "item")
        .map(|node| Reported {
            subnet_id: kid_text(node, "subnetId").unwrap_or_default(),
            vpc_id: kid_text(node, "vpcId").unwrap_or_default(),
            private_address: kid_text(node, "privateIpAddress").unwrap_or_default(),
            public_address: find(node, "association").and_then(|held| kid_text(held, "publicIp")),
            interface_type: kid_text(node, "interfaceType").unwrap_or_default(),
            status: kid_text(node, "status").unwrap_or_default(),
            requester_id: kid_text(node, "requesterId").unwrap_or_default(),
            requester_managed: kid_text(node, "requesterManaged").unwrap_or_default(),
        })
        .collect()
}

/// Create the load balancer `name` with one HTTP 80 listener, the scheme `scheme` and the
/// placement `placement` names, and answer the `DNSName` it published.
async fn create(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    scheme: &str,
    placement: &[(String, String)],
) -> String {
    let mut params = vec![
        param("LoadBalancerName", name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstancePort", "80"),
        param("Scheme", scheme),
    ];
    params.extend_from_slice(placement);
    let created: Wire = call(router, REGION, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateLoadBalancer must answer 200, got {}",
        created.body
    );
    let document = parse(&created.body);
    kid_text(created.result(&document), "DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", created.body))
}

/// Whether `address` lies inside the `/24` block `cidr` names — the subnet an interface took its
/// address out of, so an address the service invented rather than took cannot pass.
fn inside(cidr: &str, address: &str) -> bool {
    let prefix = |value: &str| {
        value
            .split('/')
            .next()
            .unwrap_or_default()
            .rsplit_once('.')
            .map(|(network, _host)| network.to_string())
    };
    prefix(cidr).is_some() && prefix(cidr) == prefix(address)
}

/// One row of the table: a load balancer's scheme, the subnets it is attached to and how many
/// interfaces it must then hold.
struct Row {
    case: &'static str,
    name: &'static str,
    scheme: &'static str,
    /// Which of the estate's subnets the load balancer is attached to, by index.
    subnets: &'static [usize],
    /// Whether the name this load balancer publishes stands for PUBLIC addresses.
    public_addresses: bool,
}

/// The estate's subnets: one per Availability Zone, each a `/24` of the one VPC.
const SUBNET_BLOCKS: &[(&str, &str)] = &[
    ("10.0.1.0/24", "us-west-2a"),
    ("10.0.2.0/24", "us-west-2b"),
];

/// The rows, spanning the scheme and the number of subnets a load balancer is placed in.
const ROWS: &[Row] = &[
    Row {
        case: "an internal load balancer attached to two subnets",
        name: "internal-two-subnets",
        scheme: "internal",
        subnets: &[0, 1],
        public_addresses: false,
    },
    Row {
        case: "an internal load balancer attached to one subnet",
        name: "internal-one-subnet",
        scheme: "internal",
        subnets: &[1],
        public_addresses: false,
    },
    Row {
        case: "an internet-facing load balancer attached to two subnets",
        name: "facing-two-subnets",
        scheme: "internet-facing",
        subnets: &[0, 1],
        public_addresses: true,
    },
];

#[tokio::test]
async fn each_subnet_of_a_load_balancer_holds_one_node_interface() {
    let (router, engine) = emulator_with_ec2();
    let register =
        PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");
    let vpc = ec2_id(
        &router,
        "the estate",
        "CreateVpc",
        &[param("CidrBlock", "10.0.0.0/16")],
        "vpcId",
    )
    .await;
    let mut subnets: Vec<String> = Vec::new();
    for (block, zone) in SUBNET_BLOCKS {
        subnets.push(
            ec2_id(
                &router,
                "the estate",
                "CreateSubnet",
                &[
                    param("VpcId", &vpc),
                    param("CidrBlock", block),
                    param("AvailabilityZone", zone),
                ],
                "subnetId",
            )
            .await,
        );
    }

    for row in ROWS {
        let placement: Vec<(String, String)> = row
            .subnets
            .iter()
            .enumerate()
            .map(|(slot, index)| {
                param(&format!("Subnets.member.{}", slot + 1), &subnets[*index])
            })
            .collect();
        let dns = create(&router, row.case, row.name, row.scheme, &placement).await;
        let reported = reported_interfaces(&router, row.case, row.name).await;
        assert_eq!(
            reported.len(),
            row.subnets.len(),
            "case {:?}: expected one interface per attached subnet, got {reported:?}",
            row.case
        );
        for (slot, index) in row.subnets.iter().enumerate() {
            let held = &reported[slot];
            let (block, _zone) = SUBNET_BLOCKS[*index];
            assert_eq!(
                held.subnet_id, subnets[*index],
                "case {:?}: expected the interface in subnet {}, got {held:?}",
                row.case, subnets[*index]
            );
            assert_eq!(
                held.vpc_id, vpc,
                "case {:?}: expected the interface in {vpc}, got {held:?}",
                row.case
            );
            assert!(
                inside(block, &held.private_address),
                "case {:?}: expected an address of {block}, got {held:?}",
                row.case
            );
            assert_eq!(
                held.interface_type, INTERFACE_TYPE,
                "case {:?}: expected the interface type {INTERFACE_TYPE}, got {held:?}",
                row.case
            );
            assert_eq!(
                held.status, IN_USE,
                "case {:?}: expected the status {IN_USE}, got {held:?}",
                row.case
            );
            assert_eq!(
                held.requester_id, SERVICE_REQUESTER,
                "case {:?}: expected the requester {SERVICE_REQUESTER}, got {held:?}",
                row.case
            );
            assert_eq!(
                held.requester_managed, "true",
                "case {:?}: expected a service-managed interface, got {held:?}",
                row.case
            );
            assert_eq!(
                held.public_address.is_some(),
                row.public_addresses,
                "case {:?}: expected a public address on the node {}, got {held:?}",
                row.case,
                row.public_addresses
            );
        }

        // What the published name stands for: exactly the addresses of those nodes, in the
        // family the scheme gives them.
        let expected: Vec<String> = reported
            .iter()
            .map(|held| match row.public_addresses {
                true => held.public_address.clone().unwrap_or_default(),
                false => held.private_address.clone(),
            })
            .collect();
        let mut resolved: Vec<String> = register
            .addresses_of(&dns)
            .into_iter()
            .map(|address| address.to_string())
            .collect();
        resolved.sort();
        let mut expected_sorted = expected.clone();
        expected_sorted.sort();
        assert_eq!(
            resolved, expected_sorted,
            "case {:?}: expected {dns} to resolve to its nodes' addresses {expected_sorted:?}, \
             got {resolved:?}",
            row.case
        );
        // And the condition the service states for it: nothing is registered, so no instance
        // behind the load balancer is in service.
        assert_eq!(
            register.health_of(&dns),
            Some(false),
            "case {:?}: expected the load balancer with no registration to be reported as \
             serving nothing",
            row.case
        );
    }
}

#[tokio::test]
async fn a_load_balancer_placed_by_zone_alone_holds_no_node_interface() {
    // The other side of the rule: a load balancer placed by Availability Zone — EC2-Classic or
    // the default VPC — has no subnet to put an interface in, so it holds none and the name it
    // publishes stands for the one address this emulator serves it at instead.
    const CASE: &str = "a load balancer placed by Availability Zone";
    const NAME: &str = "zone-placed-elb";
    let (router, engine) = emulator_with_ec2();
    let register =
        PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");
    let dns = create(
        &router,
        CASE,
        NAME,
        "internal",
        &[param("AvailabilityZones.member.1", "us-west-2a")],
    )
    .await;
    let reported = reported_interfaces(&router, CASE, NAME).await;
    assert!(
        reported.is_empty(),
        "case {CASE:?}: expected no node interface, got {reported:?}"
    );
    for address in register.addresses_of(&dns) {
        assert!(
            !address.to_string().starts_with("10.0."),
            "case {CASE:?}: expected no address of a subnet this load balancer is not in, got \
             {address}"
        );
    }
}

#[tokio::test]
async fn node_interfaces_do_not_outlive_their_load_balancer() {
    // The reverse of the placement: the interfaces carry this load balancer's traffic, so a
    // delete gives them back to the account's inventory — and a subnet the load balancer is
    // detached from gives back the one interface in it while the other keeps its own.
    const CASE: &str = "a load balancer whose placement changes and is then deleted";
    const NAME: &str = "released-node-elb";
    let (router, engine) = emulator_with_ec2();
    let register =
        PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");
    let vpc = ec2_id(
        &router,
        CASE,
        "CreateVpc",
        &[param("CidrBlock", "10.0.0.0/16")],
        "vpcId",
    )
    .await;
    let mut subnets: Vec<String> = Vec::new();
    for (block, zone) in SUBNET_BLOCKS {
        subnets.push(
            ec2_id(
                &router,
                CASE,
                "CreateSubnet",
                &[
                    param("VpcId", &vpc),
                    param("CidrBlock", block),
                    param("AvailabilityZone", zone),
                ],
                "subnetId",
            )
            .await,
        );
    }
    let dns = create(
        &router,
        CASE,
        NAME,
        "internal",
        &[
            param("Subnets.member.1", &subnets[0]),
            param("Subnets.member.2", &subnets[1]),
        ],
    )
    .await;
    let placed = reported_interfaces(&router, CASE, NAME).await;
    assert_eq!(
        placed.len(),
        2,
        "case {CASE:?}: expected one interface per subnet, got {placed:?}"
    );
    let kept_address = placed[0].private_address.clone();

    // Detaching the second subnet takes the interface in it out and leaves the other exactly as
    // it was, address and all.
    let detached = call(
        &router,
        REGION,
        "DetachLoadBalancerFromSubnets",
        &[
            param("LoadBalancerName", NAME),
            param("Subnets.member.1", &subnets[1]),
        ],
    )
    .await;
    assert_eq!(
        detached.status, 200,
        "case {CASE:?}: DetachLoadBalancerFromSubnets must answer 200, got {}",
        detached.body
    );
    let remaining = reported_interfaces(&router, CASE, NAME).await;
    assert_eq!(
        remaining.len(),
        1,
        "case {CASE:?}: expected the detached subnet's interface to be given back, got \
         {remaining:?}"
    );
    assert_eq!(
        remaining[0].private_address, kept_address,
        "case {CASE:?}: expected the retained interface to keep its address, got {remaining:?}"
    );
    assert_eq!(
        register
            .addresses_of(&dns)
            .into_iter()
            .map(|address| address.to_string())
            .collect::<Vec<String>>(),
        vec![kept_address.clone()],
        "case {CASE:?}: expected the published name to stand for the remaining node alone"
    );

    // And the delete gives the last one back, leaving the name standing for nothing of this
    // load balancer's.
    let deleted = call(
        &router,
        REGION,
        "DeleteLoadBalancer",
        &[param("LoadBalancerName", NAME)],
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {CASE:?}: DeleteLoadBalancer must answer 200, got {}",
        deleted.body
    );
    let gone = reported_interfaces(&router, CASE, NAME).await;
    assert!(
        gone.is_empty(),
        "case {CASE:?}: expected every node interface to be given back, got {gone:?}"
    );
    assert_eq!(
        register.health_of(&dns),
        None,
        "case {CASE:?}: expected a deleted load balancer to be assessed by nothing"
    );
}
