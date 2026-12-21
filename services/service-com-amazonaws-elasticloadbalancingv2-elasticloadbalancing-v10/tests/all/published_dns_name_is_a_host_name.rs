// SPDX-License-Identifier: CC0-1.0

//! The two values a load balancer has for a client: the host NAME it is GIVEN, and the ADDRESS
//! this emulator serves it at, which is what `LoadBalancer$DNSName` carries.
//!
//! The rule under test: **a member that announces where a client reaches a resource's data plane
//! carries an address the emulator SERVES — here the `host:port` of the socket this emulator
//! opened for that load balancer, which a client dials as it stands. A value no client can reach
//! is the one thing such a member must never be, so it is neither a host in the zone the owning
//! AWS service publishes its own names in (which resolves nowhere near this process, or worse at
//! genuine AWS infrastructure) nor a name of this emulator's own in a zone no resolver on this
//! machine answers — and a `host:port` written over such a name is no host name either, so it is
//! not even a value an alias target or a `Host` field could carry. The host NAME Elastic Load
//! Balancing's own form gives the load balancer is kept beside that address, as a NAME: no port,
//! no address literal, and in a zone of this emulator's own.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`) and
//! `LoadBalancer$Scheme` describes that name as what "is publicly resolvable to the … IP
//! addresses of the nodes": it is the ONE address a client is handed for the load balancer, and
//! what a client does with it is open a connection and send the load balancer its traffic.
//!
//! What this suite adds beside its siblings — `load_balancer_dns_name_form`, which tables the
//! form per family, scheme and Region, and `published_load_balancer_names`, which resolves the
//! name — is the two values read TOGETHER on one load balancer at a time: the member judged as
//! an address this emulator answers on, with a real connection opened to it, the name beside it
//! judged as a name AND as the name this emulator's own resolvers answer with that load
//! balancer's nodes, and BOTH read again after a configuration change, because neither moves
//! while the load balancer lives. WHICH values a resolver of this emulator answers at all is
//! `published_load_balancer_names`' and `dualstack_node_addresses`' subject, and that the
//! published address itself is no name a resolver answers an address for is
//! `a_published_address_is_no_resolvable_name`'s — so the two values are told apart here by
//! their FORM — one is an address with a port, the other a name — and not by what resolves.
//!
//! The rows differ along what the rule generalises over: the FAMILY (every value the model's
//! `LoadBalancerTypeEnum` names), the SCHEME (`internal`, `internet-facing`, a request naming
//! none — whose documented default is the public one — and a family that carries none at all),
//! the shape and length of the caller's `Name`, how many subnets the load balancer is placed
//! across, and the Region it is created in. No row asserts a literal host, port or generated id:
//! the core assigns the address and the service mints the id.
//!
//! The wire harness (`emulator`, `action`, `call_in_region`, `p`) is `provisioning_loop`'s and the
//! readings of a published address and of the name beside it (`is_reachable_authority`,
//! `published_host_and_port`, `published_port`, `published_host`) are
//! `load_balancer_dns_name_form`'s; nothing here restates them.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use service_common::published_resource_names::PublishedResourceNameRegister;
use smithy_server_runtime::MultiServiceRouter;

use crate::load_balancer_dns_name_form::{
    dialable_address, is_reachable_authority, published_host, published_host_and_port,
    published_port,
};
use crate::provisioning_loop::{action, call_in_region, emulator, p};

/// The two Regions the rows run in: the one every other suite signs for, and a second one, so
/// neither value may depend on one Region.
const REGIONS: [&str; 2] = ["us-west-2", "eu-central-1"];

/// How long one dial may take. Generous on purpose: everything waited for happens in this
/// process, so the deadline is here only so a failure is a failure rather than a hang.
const BUDGET: Duration = Duration::from_secs(60);

/// One row: the case, the `Name` the create asks for, the `Type`, the `Scheme` it names (`None`
/// for a request that names none) and how many subnets it is placed across.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    subnets: usize,
}

/// Every family against the schemes it can carry, with names of different shapes.
const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing application load balancer",
        name: "served-alb-public",
        lb_type: "application",
        scheme: Some("internet-facing"),
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer",
        name: "served-alb-private",
        lb_type: "application",
        scheme: Some("internal"),
        subnets: 2,
    },
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`).
        case: "an application load balancer naming no scheme, with a one-character name",
        name: "s",
        lb_type: "application",
        scheme: None,
        subnets: 3,
    },
    Row {
        case: "an internal network load balancer with digits and hyphens in its name",
        name: "served-nlb-7-private-01",
        lb_type: "network",
        scheme: Some("internal"),
        subnets: 1,
    },
    Row {
        case: "an internet-facing network load balancer",
        name: "served-nlb-public",
        lb_type: "network",
        scheme: Some("internet-facing"),
        subnets: 2,
    },
    Row {
        // "You can't specify a scheme for a Gateway Load Balancer", so this row names none at
        // all — the other way a request carries no `Scheme`.
        case: "a gateway load balancer",
        name: "served-gwlb",
        lb_type: "gateway",
        scheme: None,
        subnets: 1,
    },
];

/// Create the load balancer `row` asks for in `region`, and answer its ARN beside the `DNSName`
/// it published.
async fn create(router: &MultiServiceRouter, region: &str, row: &Row) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    if let Some(scheme) = row.scheme {
        form.push(p("Scheme", scheme));
    }
    if row.lb_type == "gateway" {
        // A Gateway Load Balancer carries IPv4 addresses alone.
        form.push(p("IpAddressType", "ipv4"));
    }
    for index in 1..=row.subnets {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let reply = call_in_region(router, region, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected the create to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, reply.body));
    let published = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, reply.body));
    (arn, published)
}

/// The `DNSName` a later `DescribeLoadBalancers` reports for `arn`.
async fn described(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    arn: &str,
) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call_in_region(router, region, &form).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected the read to be served, got {} body {}",
        read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body))
}

/// Judge `published` as the address this emulator answers on, and open a real connection to it.
async fn assert_answers_there(case: &str, published: &str) {
    // An address of this machine on a port the core assigned — the crate's one reading of "an
    // address a client can dial".
    assert!(
        is_reachable_authority(published),
        "case {case:?}: expected an address this emulator answers on, got {published:?}"
    );
    let (host, port) = published_host_and_port(published);
    let port = port.unwrap_or_else(|| {
        panic!("case {case:?}: expected the port the socket answers on in {published:?}")
    });
    // And never a host AWS publishes its own endpoints at: such a value resolves nowhere near
    // this process, or worse at genuine AWS infrastructure.
    assert!(
        !service_common::data_plane_addressing::addresses_an_aws_endpoint(host),
        "case {case:?}: expected no host of AWS's own, got {published:?}"
    );
    // Nor a name in a zone nothing on this machine resolves: the host is one this emulator's own
    // listeners are bound on, which is the defect this suite exists for — a published value whose
    // host no resolver answers, with a port glued on so it is no host name either.
    assert!(
        service_common::data_plane_addressing::names_the_loopback_interface(host),
        "case {case:?}: expected the interface this emulator binds its listeners on, got \
         {published:?}"
    );
    assert_eq!(
        port,
        published_port(published),
        "case {case:?}: expected one reading of the port in {published:?}"
    );
    let dialed = tokio::time::timeout(
        BUDGET,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await;
    assert!(
        matches!(dialed, Ok(Ok(_))),
        "case {case:?}: expected {published:?} to accept a connection, got {dialed:?}"
    );
}

/// Judge the host NAME the load balancer is given, which the member does not carry: a name of
/// several labels, with no port and no address literal in it, in a zone of this emulator's own,
/// and the name the resolvers of this emulator answer with that load balancer's nodes.
fn assert_is_a_host_name(case: &str, engine: &Arc<engine::InMemoryEngine>, published: &str) {
    let name = published_host(engine, published);
    assert!(
        published_host_and_port(&name).1.is_none(),
        "case {case:?}: a host name carries no port, got {name:?}"
    );
    assert!(
        name.parse::<IpAddr>().is_err(),
        "case {case:?}: expected a name rather than an address literal, got {name:?}"
    );
    assert!(
        name.split('.').filter(|label| !label.is_empty()).count() >= 3,
        "case {case:?}: expected a name of several labels, got {name:?}"
    );
    assert!(
        !service_common::data_plane_addressing::addresses_an_aws_endpoint(&name),
        "case {case:?}: expected no host of AWS's own, got {name:?}"
    );
    // The zone this emulator may announce a name of its own in is one a resolver answers with the
    // interface the core binds its listeners on, which is what makes the name reach this process.
    assert!(
        service_common::data_plane_addressing::names_the_loopback_interface(&name),
        "case {case:?}: expected a name in a zone this emulator answers in, got {name:?}"
    );
    // Where the load balancer publishes its NAME, the member IS that name; where it publishes
    // the address this emulator serves it at, the name is kept BESIDE that address and is no
    // part of it — not even as its host, since a name with the socket's port glued on is neither
    // an address a client dials nor a host name anything resolves.
    if name != published {
        assert!(
            !published.contains(&name),
            "case {case:?}: expected the name {name:?} nowhere in the published address, got \
             {published:?}"
        );
    }
    // And the name is the one every resolver of this emulator answers with this load balancer's
    // nodes, which is what makes it a NAME rather than the address beside it. WHICH values a
    // resolver answers is not this suite's subject: `state::published_names::published_names`
    // registers the host NAME alone, and that the published `DNSName` address — port and all —
    // is no name a resolver answers an address for is
    // `a_published_address_is_no_resolvable_name`'s. So the two values are told apart here by
    // their FORM.
    let register = PublishedResourceNameRegister::of(&**engine)
        .expect("the shared engine vends the published-name register");
    let resolved = register.addresses_of(&name);
    assert!(
        !resolved.is_empty(),
        "case {case:?}: expected {name:?} to resolve to this load balancer's nodes, got \
         {resolved:?}"
    );
}

/// RULE: see the module docs — every family and scheme publishes, as its `DNSName`, the NAME
/// Elastic Load Balancing's form gives it where every client of it is one inside the emulated
/// network and the address this emulator serves it at otherwise; this emulator answers at that
/// address as it stands, the host name is a name and resolves to that load balancer's nodes,
/// every read reports the same published value, no two load balancers publish one, and a
/// configuration change moves none of them.
#[tokio::test]
async fn a_published_dns_name_is_an_address_this_emulator_answers_on() {
    // Every value seen, so no two load balancers publish the same one.
    let mut seen: Vec<String> = Vec::new();

    for region in REGIONS {
        let (router, engine) = emulator();
        for row in ROWS {
            let case = row.case;
            let (arn, published) = create(&router, region, row).await;
            assert_answers_there(case, &dialable_address(&engine, &published)).await;
            assert_is_a_host_name(case, &engine, &published);
            assert_eq!(
                described(&router, region, case, &arn).await,
                published,
                "case {case:?} in {region}: a read must report the value the create published"
            );
            assert!(
                !seen.contains(&published),
                "case {case:?} in {region}: every load balancer publishes an address of its own, \
                 {published:?} repeated"
            );
            seen.push(published.clone());

            // A configuration change is not a change of address or of name: a write of an
            // attribute leaves both where they were, and the socket still answers there.
            let mut form = action("ModifyLoadBalancerAttributes");
            form.push(p("LoadBalancerArn", &arn));
            form.push(p("Attributes.member.1.Key", "deletion_protection.enabled"));
            form.push(p("Attributes.member.1.Value", "true"));
            let written = call_in_region(&router, region, &form).await;
            assert_eq!(
                written.status, 200,
                "case {case:?} in {region}: expected the attribute write to be served, got {} \
                 body {}",
                written.status, written.body
            );
            let after = described(&router, region, case, &arn).await;
            assert_eq!(
                after, published,
                "case {case:?} in {region}: expected the published address to survive a \
                 configuration change"
            );
            assert_answers_there(case, &dialable_address(&engine, &after)).await;
            assert_is_a_host_name(case, &engine, &after);
        }
    }
}
