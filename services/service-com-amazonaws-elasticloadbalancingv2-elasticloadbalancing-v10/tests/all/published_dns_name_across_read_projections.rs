// SPDX-License-Identifier: CC0-1.0

//! The `DNSName` every PROJECTION of a load balancer carries, read off the wire.
//!
//! The rule under test: **`LoadBalancer$DNSName` carries the ONE address this emulator SERVES
//! that load balancer at — the `host:port` of the socket its create opened for it, held on the
//! record as its served authority — and every projection of that load balancer reports that one
//! value: the one `CreateLoadBalancer` answers and the one each form of `DescribeLoadBalancers`
//! reports, selected by ARN, selected by `Name`, or listed unfiltered. The host NAME Elastic
//! Load Balancing's own form gives the load balancer is kept BESIDE that address and appears in
//! no projection of this member, and the member names no host in a zone AWS publishes its own
//! endpoints in.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`): the one value a client
//! is handed for the load balancer, which it then opens a connection to. A value whose host this
//! emulator answers at no socket reaches nothing, and a value only ONE projection agrees on is a
//! value a client cannot hold on to: a client reads the member back through whichever read it
//! has — by ARN, by name, or off the whole list — and a load balancer has one address, not one
//! per read.
//!
//! What this suite adds beside its siblings — `published_dns_name_is_a_host_name`, which judges
//! the member and the name beside it on a create and a read by ARN and dials the address, and
//! `load_balancer_dns_name_form`, which tables the NAME's form per family, scheme and Region — is
//! the member read through EVERY projection of the stored record, each compared against the
//! address the store itself holds for that load balancer: the two projections this crate serves
//! a `LoadBalancer` shape from are separate walks over one record, so each is asserted, and the
//! selection forms of the read are separate paths through the same handler.
//!
//! The rows differ along what the rule generalises over: the FAMILY (every value the model's
//! `LoadBalancerTypeEnum` names), the SCHEME (`internal`, `internet-facing`, a request naming
//! none, and a family carrying none at all), the shape of the caller's `Name`, and how many
//! subnets the load balancer is placed across. No row asserts a literal host, port or generated
//! id: the core assigns the address and the service mints the name's id.
//!
//! The wire harness (`emulator`, `action`, `call`, `p`, `first_text`, `members`) is
//! `provisioning_loop`'s and the reading of the NAME kept beside the address (`published_host`)
//! is `load_balancer_dns_name_form`'s; nothing here restates them.

use std::sync::Arc;

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State as ElbState;
use service_common::data_plane_addressing::{
    addressed_port, addresses_an_aws_endpoint, authority_names_a_bound_socket, host_only,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::load_balancer_dns_name_form::published_host;
use crate::provisioning_loop::{action, call, emulator, first_text, members, p};

/// One row: the case, the `Name` the create asks for, the `Type`, the `Scheme` it names (`None`
/// for a request that names none) and how many subnets it is placed across.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    subnets: usize,
}

/// Every family against the schemes it can carry, with names of different shapes and lengths.
const ROWS: &[Row] = &[
    Row {
        case: "an internal application load balancer",
        name: "projected-alb-private",
        lb_type: "application",
        scheme: Some("internal"),
        subnets: 2,
    },
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`), so this row names none at all.
        case: "an application load balancer naming no scheme, with a one-character name",
        name: "p",
        lb_type: "application",
        scheme: None,
        subnets: 3,
    },
    Row {
        case: "an internet-facing network load balancer with digits and hyphens in its name",
        name: "projected-nlb-7-edge-01",
        lb_type: "network",
        scheme: Some("internet-facing"),
        subnets: 1,
    },
    Row {
        // "You can't specify a scheme for a Gateway Load Balancer", so this row carries none.
        case: "a gateway load balancer",
        name: "projected-gwlb",
        lb_type: "gateway",
        scheme: None,
        subnets: 1,
    },
];

/// Create the load balancer `row` asks for, and answer its ARN beside the `DNSName` the create
/// published.
async fn create(router: &MultiServiceRouter, row: &Row) -> (String, String) {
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
    let reply = call(router, &form).await;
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

/// The address the STORE holds as the one this emulator serves the load balancer `arn` names at
/// — the socket its create opened for it, which is what the published member has to be.
///
/// `pub(crate)` so every suite that judges a published member against the store reads that
/// address one way.
pub(crate) fn served_authority(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
) -> String {
    let state = engine.state::<ElbState>();
    let store = state.lock();
    store
        .load_balancers
        .get(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds no load balancer at {arn}"))
        .served_authority
        .clone()
}

/// Judge one projection's `DNSName`: the ONE value this load balancer publishes — the NAME
/// Elastic Load Balancing's own form gives it where every client of it is one inside the
/// emulated network, and the address this emulator serves it at otherwise — and never the two
/// mixed into one value.
fn assert_is_the_published_value(
    case: &str,
    projection: &str,
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
    published: &str,
) {
    let name = published_host(engine, published);
    // Never a host AWS publishes its own endpoints at: such a value resolves nowhere near this
    // process, or worse at genuine AWS infrastructure.
    assert!(
        !addresses_an_aws_endpoint(host_only(published)),
        "case {case:?} ({projection}): expected no host of AWS's own, got {published:?}"
    );
    if published == name {
        // The NAME it publishes: a host name with no port, served at the address the store
        // holds for it.
        assert!(
            addressed_port(Some(published)).is_none(),
            "case {case:?} ({projection}): expected the name to carry no port, got {published:?}"
        );
        assert!(
            authority_names_a_bound_socket(&served_authority(engine, case, arn)),
            "case {case:?} ({projection}): expected this emulator to serve the load balancer at \
             an address it answers on, got {:?}",
            served_authority(engine, case, arn)
        );
        return;
    }
    // The address of a socket of this machine on a port the core assigned — the tree's one
    // reading of "an address a client dials as it stands".
    assert!(
        authority_names_a_bound_socket(published),
        "case {case:?} ({projection}): expected an address this emulator answers on, got \
         {published:?}"
    );
    // It is the very address the store holds for this load balancer, not merely some address of
    // this machine: the socket its create opened is the one it answers on.
    assert_eq!(
        published,
        served_authority(engine, case, arn),
        "case {case:?} ({projection}): expected the address the store serves this load balancer \
         at, got {published:?}"
    );
    // And the NAME this service minted for the load balancer is kept BESIDE that address: it is
    // no part of this member, not even as its host — a minted name with the socket's port glued
    // on is neither an address a client dials nor a host name anything resolves.
    assert_ne!(
        host_only(published),
        name,
        "case {case:?} ({projection}): expected the served address rather than the name \
         {name:?}, got {published:?}"
    );
    assert!(
        !published.contains(&name),
        "case {case:?} ({projection}): expected the name {name:?} nowhere in the published \
         address, got {published:?}"
    );
}

/// The `DNSName` a `DescribeLoadBalancers` carrying `selector` reports for one load balancer.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    selector: (&str, &str),
) -> String {
    let mut form = action("DescribeLoadBalancers");
    let (key, value) = selector;
    form.push(p(key, value));
    let read = call(router, &form).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected the read by {key} to be served, got {} body {}",
        read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body))
}

/// RULE: see the module docs — every projection of a load balancer reports, as its `DNSName`,
/// the ONE value that load balancer publishes, and the two values it could carry never mix.
#[tokio::test]
async fn every_read_projection_reports_the_served_address_as_the_dns_name() {
    let (router, engine) = emulator();
    // Every load balancer created, so the unfiltered list can be judged for all of them at once.
    let mut created: Vec<(&Row, String, String)> = Vec::new();

    for row in ROWS {
        let case = row.case;
        let (arn, published) = create(&router, row).await;
        assert_is_the_published_value(case, "the create", &engine, &arn, &published);

        // The read by ARN and the read by name are two selections through the one describe
        // projection, and a load balancer has one address however it is selected.
        let by_arn = described(&router, case, ("LoadBalancerArns.member.1", &arn)).await;
        assert_eq!(
            by_arn, published,
            "case {case:?}: a read by ARN must report the value the create published"
        );
        assert_is_the_published_value(case, "a read by ARN", &engine, &arn, &by_arn);

        let by_name = described(&router, case, ("Names.member.1", row.name)).await;
        assert_eq!(
            by_name, published,
            "case {case:?}: a read by name must report the value the create published"
        );
        assert_is_the_published_value(case, "a read by name", &engine, &arn, &by_name);

        created.push((row, arn, published));
    }

    // And the unfiltered list, which projects every stored record in one answer: each member
    // carries its own load balancer's served address.
    let listed = call(&router, &action("DescribeLoadBalancers")).await;
    assert_eq!(
        listed.status, 200,
        "expected the unfiltered read to be served, got {} body {}",
        listed.status, listed.body
    );
    let entries = members(&listed.body, "LoadBalancers");
    assert_eq!(
        entries.len(),
        ROWS.len(),
        "expected every stored load balancer in the unfiltered read, got body {}",
        listed.body
    );
    for (row, arn, published) in &created {
        let case = row.case;
        let entry = entries
            .iter()
            .find(|entry| first_text(entry, "LoadBalancerArn").as_deref() == Some(arn.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: {arn} is in no member of {}", listed.body)
            });
        let listed_name = first_text(entry, "DNSName")
            .unwrap_or_else(|| panic!("case {case:?}: no DNSName in the member {entry}"));
        assert_eq!(
            &listed_name, published,
            "case {case:?}: the unfiltered read must report the value the create published"
        );
        assert_is_the_published_value(case, "the unfiltered read", &engine, arn, &listed_name);
    }
}
