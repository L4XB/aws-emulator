// SPDX-License-Identifier: CC0-1.0

//! The `DNSName` the CREATE projects, on the first call and on the repeat the operation
//! documents as idempotent.
//!
//! The rule under test: **a member that publishes where a client reaches a resource's data plane
//! carries an address this emulator SERVES that resource at — the `host:port` of the socket its
//! create opened, whose host names an interface the listeners of this process are BOUND on — and
//! never a name only the resolvers inside this emulator answer, nor a host in a zone Amazon Web
//! Services publishes its own endpoints in. Every answer that projects the resource carries that
//! one value, the repeat of the create included: a repeat mints nothing, so it re-publishes the
//! address the first call opened, and that socket still answers there.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`): the ONE value a client
//! is handed for the load balancer, and what a client does with it is open a connection and send
//! the load balancer its traffic. `CreateLoadBalancer` is documented idempotent — "if you attempt
//! to create multiple load balancers with the same settings, each call succeeds" — and a call
//! that mints no second load balancer publishes no second address either: a client that repeats
//! its create holds on to the value it already had.
//!
//! What this suite adds beside its siblings — `published_dns_name_is_a_host_name` and
//! `published_dns_name_across_read_projections`, which judge the member on a first create and on
//! every form of the read, and `load_balancer_dns_name_form`, which tables the form of the NAME
//! kept beside the address per family, scheme and Region — is the create's OWN repeat path: the
//! early return that answers the stored record opens a socket of its own before it reaches the
//! store and drops it again, so it is the one projection of this member where a second, dead
//! address could reach a client. The member is judged there, and the published address is dialled
//! AFTER the repeat, which is what tells the stored address from the dropped one.
//!
//! The rows differ along what the rule generalises over: the FAMILY (every value the model's
//! `LoadBalancerTypeEnum` names), the SCHEME (`internal`, `internet-facing`, a family that
//! carries none at all), how the repeat SPELLS those same settings (the scheme written out, and
//! left to the documented default of `CreateLoadBalancerInput$Scheme` — "if `scheme` is not
//! specified, the default is internet-facing" — which is the same setting spelled differently),
//! the shape and length of the caller's `Name`, how many subnets the load balancer is placed
//! across, and the Region it is created in. No row asserts a literal host, port or generated id:
//! the core assigns the address and the service mints the name's id.
//!
//! The wire harness (`emulator`, `action`, `call_in_region`, `p`) is `provisioning_loop`'s, the
//! readings of a published address and of the name beside it (`is_reachable_authority`,
//! `published_host`, `published_host_and_port`) are `load_balancer_dns_name_form`'s, and the
//! address the store itself serves a load balancer at (`served_authority`) is
//! `published_dns_name_across_read_projections`'; nothing here restates them.

use std::sync::Arc;
use std::time::Duration;

use service_common::data_plane_addressing::{
    addresses_an_aws_endpoint, host_only, names_the_loopback_interface,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::load_balancer_dns_name_form::{
    dialable_address, is_reachable_authority, published_host, published_host_and_port,
};
use crate::published_dns_name_across_read_projections::served_authority;
use crate::provisioning_loop::{action, call_in_region, emulator, p};

/// The two Regions the rows run in: the one every other suite signs for, and a second one, so a
/// published address that depended on one Region fails a row.
const REGIONS: [&str; 2] = ["us-west-2", "eu-west-1"];

/// How long one dial may take. Generous on purpose: everything waited for happens in this
/// process, so the deadline is here only so a failure is a failure rather than a hang.
const BUDGET: Duration = Duration::from_secs(60);

/// One row: the case, the `Name` the create asks for, the `Type`, the `Scheme` the FIRST create
/// names, the `Scheme` the REPEAT names for those same settings, and how many subnets the load
/// balancer is placed across.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    repeat_scheme: Option<&'static str>,
    subnets: usize,
}

/// Every family against the schemes it can carry, with the repeat spelling those settings both
/// ways a request can spell them.
const ROWS: &[Row] = &[
    Row {
        // The repeat names no scheme at all: the documented default is the public one, so it is
        // the same setting spelled differently and is the idempotent repeat rather than a
        // duplicate.
        case: "an internet-facing application load balancer repeated without its scheme",
        name: "repeat-alb-public",
        lb_type: "application",
        scheme: Some("internet-facing"),
        repeat_scheme: None,
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer with a one-character name",
        name: "r",
        lb_type: "application",
        scheme: Some("internal"),
        repeat_scheme: Some("internal"),
        subnets: 2,
    },
    Row {
        case: "an internal network load balancer with digits and hyphens in its name",
        name: "repeat-nlb-7-private-01",
        lb_type: "network",
        scheme: Some("internal"),
        repeat_scheme: Some("internal"),
        subnets: 1,
    },
    Row {
        // "You can't specify a scheme for a Gateway Load Balancer", so neither call names one.
        case: "a gateway load balancer",
        name: "repeat-gwlb",
        lb_type: "gateway",
        scheme: None,
        repeat_scheme: None,
        subnets: 3,
    },
];

/// The `CreateLoadBalancer` request `row` describes, with `scheme` spelled as the call under way
/// spells it.
fn create_request(row: &Row, scheme: Option<&str>) -> Vec<(String, String)> {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    if let Some(scheme) = scheme {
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
    form
}

/// Send one create and answer the ARN it reports beside the `DNSName` it published.
async fn created(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stage: &str,
    form: &[(String, String)],
) -> (String, String) {
    let reply = call_in_region(router, region, form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?} in {region} ({stage}): expected the create to be served, got {} body {}",
        reply.status, reply.body
    );
    let arn = reply.text("LoadBalancerArn").unwrap_or_else(|| {
        panic!("case {case:?} ({stage}): no LoadBalancerArn in {}", reply.body)
    });
    let published = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?} ({stage}): no DNSName in {}", reply.body));
    (arn, published)
}

/// The `DNSName` a later `DescribeLoadBalancers` reports for `arn`.
async fn described(router: &MultiServiceRouter, region: &str, case: &str, arn: &str) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call_in_region(router, region, &form).await;
    assert_eq!(
        read.status, 200,
        "case {case:?} in {region}: expected the read to be served, got {} body {}",
        read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body))
}

/// Judge one projection's `DNSName` against the rule: the ONE value this load balancer
/// publishes — the NAME Elastic Load Balancing's form gives it where every client of it is one
/// inside the emulated network, and otherwise the address the store serves it at, on a host this
/// emulator's listeners are bound on and carrying nothing of that name.
fn assert_is_the_published_value(
    case: &str,
    stage: &str,
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
    published: &str,
) {
    let name = published_host(engine, published);
    assert!(
        published_host_and_port(&name).1.is_none(),
        "case {case:?} ({stage}): a host name carries no port, got {name:?}"
    );
    let host = host_only(published);
    // Never a host Amazon Web Services publishes its own endpoints at: such a value resolves
    // nowhere near this process or, worse, at genuine infrastructure of its own.
    assert!(
        !addresses_an_aws_endpoint(host),
        "case {case:?} ({stage}): expected no host of AWS's own, got {published:?}"
    );
    if published == name {
        // The NAME it publishes: this emulator serves that load balancer at an address of its
        // own, which is where the name is answered.
        assert!(
            is_reachable_authority(&served_authority(engine, case, arn)),
            "case {case:?} ({stage}): expected this emulator to serve the load balancer at an \
             address a client can dial"
        );
        return;
    }
    // An address a client dials as it stands — the crate's one reading of that question.
    assert!(
        is_reachable_authority(published),
        "case {case:?} ({stage}): expected an address a client can dial, got {published:?}"
    );
    // And an interface the listeners of THIS process are bound on, never a name only the
    // resolvers inside this emulator answer — which is the defect this suite guards: a published
    // value whose host nothing on a client's machine resolves, with a port glued on so it is no
    // host name either.
    assert!(
        names_the_loopback_interface(host),
        "case {case:?} ({stage}): expected the interface this emulator binds its listeners on, \
         got {published:?}"
    );
    // The very address the store holds for THIS load balancer, not merely some address of this
    // machine: the socket its own create opened is where it answers.
    assert_eq!(
        published,
        served_authority(engine, case, arn),
        "case {case:?} ({stage}): expected the address the store serves this load balancer at, \
         got {published:?}"
    );
    // The NAME Elastic Load Balancing's form gives the load balancer is kept BESIDE the address
    // and is no part of this member, not even as its host.
    assert!(
        !published.contains(&name),
        "case {case:?} ({stage}): expected the name {name:?} nowhere in the published address, \
         got {published:?}"
    );
}

/// Open a real connection to the address this emulator serves the load balancer that published
/// `published` at, which is what says the address a projection answered is the socket that is
/// still open rather than one some call opened and dropped.
async fn assert_answers_there(
    case: &str,
    stage: &str,
    engine: &Arc<engine::InMemoryEngine>,
    published: &str,
) {
    let served = dialable_address(engine, published);
    let (_host, port) = published_host_and_port(&served);
    let port = port.unwrap_or_else(|| {
        panic!("case {case:?} ({stage}): expected the port the socket answers on in {served:?}")
    });
    let dialed = tokio::time::timeout(
        BUDGET,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await;
    assert!(
        matches!(dialed, Ok(Ok(_))),
        "case {case:?} ({stage}): expected {served:?} to accept a connection, got {dialed:?}"
    );
}

/// RULE: see the module docs — the create publishes, as its `DNSName`, the address this emulator
/// serves the load balancer at, and the repeat the operation documents as idempotent answers the
/// stored load balancer with that very address, which still answers there.
#[tokio::test]
async fn a_repeat_create_republishes_the_address_the_first_create_opened() {
    for region in REGIONS {
        let (router, engine) = emulator();
        for row in ROWS {
            let case = row.case;
            let (arn, published) = created(
                &router,
                region,
                case,
                "the create",
                &create_request(row, row.scheme),
            )
            .await;
            assert_is_the_published_value(case, "the create", &engine, &arn, &published);
            assert_answers_there(case, "the create", &engine, &published).await;

            // "This operation is idempotent … if you attempt to create multiple load balancers
            // with the same settings, each call succeeds": the repeat answers the SAME load
            // balancer, and so the same address — the socket the first call opened, not the one
            // the repeat opened on its way to the store and dropped again.
            let (repeated_arn, republished) = created(
                &router,
                region,
                case,
                "the idempotent repeat",
                &create_request(row, row.repeat_scheme),
            )
            .await;
            assert_eq!(
                repeated_arn, arn,
                "case {case:?} in {region}: the repeat must answer the stored load balancer"
            );
            assert_eq!(
                republished, published,
                "case {case:?} in {region}: the repeat must re-publish the address the create \
                 published"
            );
            assert_is_the_published_value(
                case,
                "the idempotent repeat",
                &engine,
                &arn,
                &republished,
            );
            assert_answers_there(case, "the idempotent repeat", &engine, &republished).await;

            // And the read after the repeat reports that one value too: a repeat changes neither
            // the address nor the name kept beside it.
            let reported = described(&router, region, case, &arn).await;
            assert_eq!(
                reported, published,
                "case {case:?} in {region}: a read after the repeat must report the published \
                 address"
            );
            assert_is_the_published_value(
                case,
                "a read after the repeat",
                &engine,
                &arn,
                &reported,
            );
        }
    }
}
