// SPDX-License-Identifier: CC0-1.0

//! The DNS names a read of this service ANNOUNCES for a cluster's nodes, end to end over the
//! wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/cluster_instances.rs` owns (Amazon EMR and Amazon
//! EC2 on one engine, as the assembled router mounts them). Nothing reaches into either
//! service's state struct.
//!
//! THE RULE: a DNS name this emulator announces for a resource is a name a client RESOLVES and
//! then DIALS, so every such name a cluster read carries — `Instance$PublicDnsName` and
//! `Instance$PrivateDnsName` of a listed instance, and `Cluster$MasterPublicDnsName` — is
//! either the host THIS PROCESS is reached at or the Amazon-provided PRIVATE hostname of the
//! address the node holds (`ip-<the address with dashes for dots>` under the Region's private
//! DNS domain), and never a name composed out of the resource's own address: a label prepended
//! to the zone a resolver answers with the loopback interface resolves nowhere, and a name in a
//! zone Amazon Web Services serves resolves nowhere near this process or, worse, at genuine
//! infrastructure. A node that holds no public hostname is named by the EMPTY name rather than
//! by one invented for it. Both members of a node's public endpoint are the answer of the
//! service that OWNS the instance, so the two reports of one node agree.
//!
//! The rows span the placements an Amazon EC2 instance is launched into — one that assigns no
//! public address at all, one that assigns an address in a VPC that names hostnames, and one
//! that assigns an address in a VPC that names none — and the announced host is read back
//! across the nodes of every row at once, because it is a fact of the ENDPOINT this process is
//! reached at rather than of any one node.
//!
//! Nothing here waits a fixed time and nothing asserts on a clock: every phase is a stored due
//! instant, so each wait LOOKS AGAIN until the condition holds or a generous deadline passes.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use serde_json::{json, Value};

use crate::cluster_instances::{
    ec2_ids, emr, emulator, instances_in_state, launch, list_instances, Emulator, POLL_INTERVAL,
    WAIT_DEADLINE,
};

/// The Region every request of this harness is signed for.
const REGION: &str = "us-west-2";

/// The zone every subnet this suite creates lives in.
const ZONE: &str = "us-west-2a";

/// `com.amazonaws.emr#InstanceState` for an instance that is part of the cluster.
const INSTANCE_RUNNING: &str = "RUNNING";

/// The zone a resolver answers with the loopback interface, which is the interface the core
/// binds its listeners on — read through the tree's one reading of it rather than spelled again
/// here.
const LOOPBACK_ZONE: &str = ::service_common::data_plane_addressing::LOOPBACK_ZONE;

/// The suffix of the hosts Amazon Web Services publishes its own endpoints under, which is the
/// one zone an emulated response may never send a client to.
const AWS_DNS_SUFFIX: &str = "amazonaws.com";

/// One row of the placement table: the Amazon EC2 attributes of the placement a cluster is
/// launched into, and what a node in that placement then holds.
struct Row {
    case: &'static str,
    /// The second octet of this row's own VPC range, so no two rows overlap.
    second_octet: u8,
    /// "Indicates whether instances launched in this subnet receive a public IPv4 address"
    /// (`Subnet$MapPublicIpOnLaunch`).
    map_public_ip_on_launch: bool,
    /// "This name is only available if you've enabled DNS hostnames for your VPC"
    /// (`Instance$PublicDnsName`) — the VPC attribute that hands a public address its hostname.
    enable_dns_hostnames: bool,
    /// How many nodes the launch asks for.
    nodes: usize,
    /// Whether a node of this placement holds a public hostname at all.
    names_a_public_hostname: bool,
}

/// The placements an Amazon EC2 instance of a cluster can be launched into, which is what the
/// rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "a subnet that assigns no public address",
        second_octet: 21,
        map_public_ip_on_launch: false,
        enable_dns_hostnames: false,
        nodes: 1,
        names_a_public_hostname: false,
    },
    Row {
        case: "a subnet that assigns a public address, in a VPC that names hostnames",
        second_octet: 22,
        map_public_ip_on_launch: true,
        enable_dns_hostnames: true,
        nodes: 2,
        names_a_public_hostname: true,
    },
    Row {
        case: "a subnet that assigns a public address, in a VPC that names no hostnames",
        second_octet: 23,
        map_public_ip_on_launch: true,
        enable_dns_hostnames: false,
        nodes: 1,
        names_a_public_hostname: false,
    },
];

/// The host THIS EMULATOR is reached at under this harness.
///
/// The announced host is read off the endpoint the process is served at, and this harness
/// serves the router on no port and addresses every call at one of Amazon Web Services' own
/// endpoint hosts — so what a response may announce is the host the router's own base names
/// ([`::smithy_server_runtime::UNSERVED_URL_BASE`]), read through the tree's one reading of an
/// authority's host rather than spelled out here.
fn announced_host() -> String {
    use ::service_common::data_plane_addressing as addressing;

    addressing::host_only(addressing::url_authority(
        ::smithy_server_runtime::UNSERVED_URL_BASE,
    ))
    .to_string()
}

/// The Amazon-provided private hostname of the private address `address` in [`REGION`]:
/// `ip-<the address with dashes for dots>` under the Region's private DNS domain, which is
/// `<region>.compute.internal` outside `us-east-1` (Amazon VPC User Guide, "DHCP option sets";
/// Amazon EC2 User Guide, "Amazon EC2 instance hostname types").
fn amazon_private_hostname(address: &str) -> String {
    format!(
        "ip-{host}.{REGION}.compute.internal",
        host = address.replace('.', "-")
    )
}

/// Whether `name` is an Amazon-provided private hostname of [`REGION`] — the name AWS reports
/// for a node that holds no public address, which is what a cluster on a private subnet names
/// its master node by.
fn is_amazon_private_hostname(name: &str) -> bool {
    let Some(host) = name.strip_suffix(&format!(".{REGION}.compute.internal")) else {
        return false;
    };
    let Some(address) = host.strip_prefix("ip-") else {
        return false;
    };
    let octets: Vec<&str> = address.split('-').collect();
    octets.len() == 4 && octets.iter().all(|octet| octet.parse::<u8>().is_ok())
}

/// Assert `reported` — a name this service announced for a client to resolve and dial — names
/// the host this process is reached at, and nothing else.
///
/// `address` is the node's OWN public address where it holds one: the name must not be composed
/// out of it, that being a name whose resolution leads away from this process.
fn assert_announced_host(case: &str, member: &str, reported: &str, address: Option<&str>) {
    assert!(
        !reported.is_empty(),
        "case {case:?}: {member} must name a host, got {reported:?}"
    );
    assert!(
        !reported.ends_with(AWS_DNS_SUFFIX),
        "case {case:?}: {member} must not name a host in a zone Amazon Web Services serves, got \
         {reported:?}"
    );
    assert!(
        !reported.ends_with(&format!(".{LOOPBACK_ZONE}")),
        "case {case:?}: {member} must not prepend a label to the loopback zone, which a resolver \
         answers for the single label it reserves and not for labels prepended to it, got \
         {reported:?}"
    );
    if let Some(address) = address {
        let dashed = address.replace('.', "-");
        assert!(
            !reported.contains(&dashed),
            "case {case:?}: {member} must name the host this emulator is reached at rather than \
             being composed out of the node's own address {address:?}, got {reported:?}"
        );
    }
    assert_eq!(
        reported,
        announced_host(),
        "case {case:?}: {member} must name the host this emulator is reached at, got {reported:?}"
    );
}

/// A subnet of a VPC Amazon EC2 itself minted, carrying the two Amazon EC2 attributes `row`
/// names — so whether a node of it holds a public endpoint is decided by the service that owns
/// instances rather than assumed here.
async fn placement(emulator: &Emulator, row: &Row) -> String {
    let octet = row.second_octet;
    let vpc = emulator
        .ec2
        .create_vpc()
        .cidr_block(format!("10.{octet}.0.0/16"))
        .send()
        .await
        .expect("EC2 must create the VPC");
    let vpc_id = vpc
        .vpc()
        .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
        .expect("CreateVpc reports the VPC it minted")
        .to_string();
    if row.enable_dns_hostnames {
        emulator
            .ec2
            .modify_vpc_attribute()
            .vpc_id(&vpc_id)
            .enable_dns_hostnames(
                ::aws_sdk_ec2::types::AttributeBooleanValue::builder()
                    .value(true)
                    .build(),
            )
            .send()
            .await
            .expect("EC2 must enable the VPC's DNS hostnames");
    }
    let created = emulator
        .ec2
        .create_subnet()
        .vpc_id(&vpc_id)
        .cidr_block(format!("10.{octet}.1.0/24"))
        .availability_zone(ZONE)
        .send()
        .await
        .expect("EC2 must create the subnet");
    let subnet_id = created
        .subnet()
        .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
        .expect("CreateSubnet reports the subnet it minted")
        .to_string();
    if row.map_public_ip_on_launch {
        emulator
            .ec2
            .modify_subnet_attribute()
            .subnet_id(&subnet_id)
            .map_public_ip_on_launch(
                ::aws_sdk_ec2::types::AttributeBooleanValue::builder()
                    .value(true)
                    .build(),
            )
            .send()
            .await
            .expect("EC2 must map public addresses on launch in the subnet");
    }
    subnet_id
}

/// What a launch asks for: one primary node, and a core node beside it where the row asks for
/// a second — so a row covering more than one node covers two addresses of one placement.
fn capacity(nodes: usize) -> Value {
    if nodes > 1 {
        return json!({
            "InstanceGroups": [
                { "Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1 },
                { "Name": "core", "InstanceRole": "CORE", "InstanceType": "m5.xlarge", "InstanceCount": (nodes - 1) as i64 },
            ],
        });
    }
    json!({ "InstanceCount": 1, "MasterInstanceType": "m5.xlarge" })
}

/// The endpoint Amazon EC2 — the service that OWNS these instances — reports for one of them.
struct Ec2Endpoint {
    public_ip_address: Option<String>,
    public_dns_name: Option<String>,
    private_dns_name: Option<String>,
}

/// What Amazon EC2 reports for each of `ec2_instance_ids`, keyed by instance id — so an id EC2
/// does not hold is simply absent, which makes a missing entry a failed assertion rather than a
/// panic.
async fn endpoints_in_ec2(
    emulator: &Emulator,
    ec2_instance_ids: &[String],
) -> BTreeMap<String, Ec2Endpoint> {
    let answer = emulator
        .ec2
        .describe_instances()
        .set_instance_ids(Some(ec2_instance_ids.to_vec()))
        .send()
        .await
        .expect("EC2 must describe the instances EMR launched");
    let mut held = BTreeMap::new();
    for reservation in answer.reservations() {
        for instance in reservation.instances() {
            let Some(id) = instance.instance_id() else {
                continue;
            };
            held.insert(
                id.to_string(),
                Ec2Endpoint {
                    public_ip_address: instance.public_ip_address().map(str::to_string),
                    public_dns_name: instance.public_dns_name().map(str::to_string),
                    private_dns_name: instance.private_dns_name().map(str::to_string),
                },
            );
        }
    }
    held
}

/// The instances of `cluster_id` once every one of them holds the public endpoint its placement
/// gives it, looked for until a generous deadline passes rather than waited out: Amazon EC2
/// assigns a mapped public address when the launch completes and names the hostname of that
/// address then too, each a due instant of its own.
async fn settled_nodes(emulator: &Emulator, row: &Row, cluster_id: &str) -> Vec<Value> {
    let case = row.case;
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let listed = list_instances(emulator, case, cluster_id, json!({})).await;
        let settled = listed.len() == row.nodes
            && listed.iter().all(|instance| {
                let holds_address = !instance["PublicIpAddress"].is_null();
                let named = instance["PublicDnsName"]
                    .as_str()
                    .is_some_and(|name| !name.is_empty());
                holds_address == row.map_public_ip_on_launch
                    && named == row.names_a_public_hostname
            });
        if settled {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: every node must hold the public endpoint its placement gives it, got \
             {listed:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `MasterPublicDnsName` of `cluster_id` once its master node is up, looked for the same
/// way: a cluster reports the name from the instant the clock brings it out of bring-up.
async fn master_public_dns_name(emulator: &Emulator, case: &str, cluster_id: &str) -> String {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let cluster = emr(
            &emulator.router,
            "DescribeCluster",
            json!({ "ClusterId": cluster_id }),
        )
        .await["Cluster"]
            .clone();
        if let Some(named) = cluster["MasterPublicDnsName"].as_str() {
            return named.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: a cluster whose master node has come up names that node, got {cluster}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE, over the placements a cluster's nodes are launched into.
#[tokio::test]
async fn every_announced_node_dns_name_is_a_host_this_emulator_answers_on() {
    let emulator = emulator();
    // Every row's placement is built and every cluster launched FIRST, so the bring-up spans
    // the clock owes them run together rather than one row after another.
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let subnet_id = placement(&emulator, row).await;
        let cluster_id = launch(&emulator, row.case, &subnet_id, capacity(row.nodes)).await;
        launched.push((row, cluster_id));
    }

    // The public hostname every node that holds one is named by, across every row: a fact of
    // the endpoint this process is reached at rather than of any one node.
    let mut named_by: BTreeMap<String, String> = BTreeMap::new();

    for (row, cluster_id) in &launched {
        let case = row.case;
        instances_in_state(&emulator, case, cluster_id, row.nodes, INSTANCE_RUNNING).await;
        let listed = settled_nodes(&emulator, row, cluster_id).await;
        let ids = ec2_ids(&listed);
        let held = endpoints_in_ec2(&emulator, &ids).await;
        for (instance, id) in listed.iter().zip(&ids) {
            let owned = held.get(id).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: EC2 holds no instance {id:?}, only {:?}",
                    held.keys()
                )
            });
            // Both members of the public endpoint are the answer of the service that OWNS the
            // instance, so the two reports of one node cannot disagree.
            assert_eq!(
                instance["PublicIpAddress"].as_str(),
                owned.public_ip_address.as_deref(),
                "case {case:?}: {id} must report the public address Amazon EC2 gave it, got \
                 {instance}"
            );
            let reported = instance["PublicDnsName"].as_str().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {id} must report PublicDnsName whether or not there is one, \
                     got {instance}"
                )
            });
            assert_eq!(
                Some(reported),
                owned.public_dns_name.as_deref(),
                "case {case:?}: {id} must report the public hostname Amazon EC2 names it by, got \
                 {instance}"
            );
            if row.names_a_public_hostname {
                assert_announced_host(
                    case,
                    "PublicDnsName",
                    reported,
                    instance["PublicIpAddress"].as_str(),
                );
                named_by.insert(id.clone(), reported.to_string());
            } else {
                assert_eq!(
                    reported, "",
                    "case {case:?}: {id} holds no public hostname, so the EMPTY name is what \
                     names it — never one composed out of its address, got {instance}"
                );
            }
            // The PRIVATE name is the Amazon-provided hostname of the address the node itself
            // holds, in the Region's private DNS domain — and Amazon EC2's own answer for it.
            let private_ip = instance["PrivateIpAddress"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {id} must report its private address, got {instance}")
            });
            let expected_private = amazon_private_hostname(private_ip);
            assert_eq!(
                instance["PrivateDnsName"].as_str(),
                owned.private_dns_name.as_deref(),
                "case {case:?}: {id} must report the private hostname Amazon EC2 names it by, got \
                 {instance}"
            );
            assert_eq!(
                instance["PrivateDnsName"].as_str(),
                Some(expected_private.as_str()),
                "case {case:?}: {id} must be named by the Amazon-provided private hostname of its \
                 own address, got {instance}"
            );
        }
    }

    // Across the rows: more than one node holds a public hostname, and every one of them names
    // the SAME host while holding a public address of its OWN — which a name composed out of a
    // node's address could not do.
    assert!(
        named_by.len() > 1,
        "the table must cover more than one node holding a public hostname, got {named_by:?}"
    );
    let distinct: BTreeSet<&str> = named_by.values().map(String::as_str).collect();
    assert_eq!(
        distinct.len(),
        1,
        "every node names the one host this emulator is reached at, got {named_by:?}"
    );

    // The CLUSTER-level name of the master node, on every row: the host this emulator is
    // reached at, or the Amazon-provided private hostname of the address that node holds, which
    // is the name AWS reports for a master node with no public address.
    for (row, cluster_id) in &launched {
        let case = row.case;
        let reported = master_public_dns_name(&emulator, case, cluster_id).await;
        assert!(
            !reported.is_empty(),
            "case {case:?}: a cluster names its master node by a host, got {reported:?}"
        );
        if !is_amazon_private_hostname(&reported) {
            assert_announced_host(case, "MasterPublicDnsName", &reported, None);
        }
    }
}
