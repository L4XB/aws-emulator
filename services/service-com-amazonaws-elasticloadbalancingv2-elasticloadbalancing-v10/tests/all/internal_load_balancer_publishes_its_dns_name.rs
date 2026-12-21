// SPDX-License-Identifier: CC0-1.0

//! What a load balancer every client of which is INSIDE the emulated network publishes as its
//! `DNSName`, and what that value is then good for.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer",
//! and a load balancer whose `Scheme` is `internal` — whose nodes "have only private IP
//! addresses", so it "can route requests only from clients with access to the VPC for the load
//! balancer" — publishes that NAME itself: the host name Elastic Load Balancing's own form gives
//! it, carrying the load balancer's own `Name` AS THE CALLER WROTE IT, with no port written into
//! it and no address literal anywhere in it. Every client of such a load balancer resolves the
//! names this emulator publishes, so the name is what a client is handed, what every resolver of
//! this emulator answers with that load balancer's nodes, and what its listeners answer a request
//! addressed to. A load balancer whose clients sit OUTSIDE this process publishes the `host:port`
//! this emulator serves it at instead, because nothing on such a client's machine resolves a name
//! this emulator minted.**
//!
//! Why the shape matters beyond the member itself: a value with a port in it is no DNS name at
//! all, so it cannot be stored as a Route 53 alias target, cannot be prefixed (`dualstack.` ahead
//! of the name, the per-Availability-Zone `<az>.` ahead of it) and lies inside no hosted zone —
//! which is exactly what a client that puts a name of its own in front of a load balancer does
//! with the value.
//!
//! What this suite adds beside its siblings: `load_balancer_dns_name_form` tables the FORM of the
//! name for every family, scheme and Region, and `published_dns_name_is_a_host_name` judges the
//! two values read together. This one pins WHICH of them each scheme publishes, that the `Name`
//! travels into the name with its letters as written, and that the published name is a name a
//! caller can build a longer one from and still be answered.
//!
//! The rows differ along what the rule generalises over: the `Scheme` (`internal`,
//! `internet-facing`, and a family that carries none), the FAMILY (the Application form puts the
//! Region ahead of the `elb` label and carries the reserved prefix; the Network form puts them
//! the other way round and states no scheme), the shape and LETTER CASE of the caller's `Name`,
//! and how many subnets the load balancer is placed across. No row asserts a literal port or a
//! literal generated id: the core assigns the one and the service mints the other.
//!
//! The wire harness (`emulator`, `action`, `call_in_region`, `p`) is `provisioning_loop`'s, the
//! readings of a published value (`publishes_its_name`, `dialable_address`,
//! `is_reachable_authority`, `published_host`) are `load_balancer_dns_name_form`'s and the
//! data-plane request is `alb_data_plane`'s `send`; nothing here restates them.

use std::net::IpAddr;

use service_common::data_plane_addressing::{addressed_port, LOOPBACK_ZONE};
use service_common::published_resource_names::PublishedResourceNameRegister;
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{send, settle};
use crate::load_balancer_dns_name_form::{
    dialable_address, is_reachable_authority, published_host, publishes_its_name,
};
use crate::provisioning_loop::{action, call_in_region, emulator, p};

/// The fixed text an INTERNAL Application Load Balancer's name carries ahead of the load
/// balancer's own `Name`, from the form that family's guide publishes
/// (`internal-my-load-balancer-1234567890.us-west-2.elb.amazonaws.com`) — the prefix a client
/// tells an internal load balancer from an internet-facing one by, and the reason
/// `CreateLoadBalancerInput$Name` reserves it ("must not begin with \"internal-\"").
const INTERNAL_PREFIX: &str = "internal-";

/// The label every Elastic Load Balancing name carries ahead of its zone, from the same published
/// forms.
const ELB_LABEL: &str = "elb";

/// The body the listener of every row answers with, so an answer says the request reached THAT
/// load balancer's own configuration.
const SERVED_BODY: &str = "served-by-its-own-listener";

/// One row: the case, the `Name` the create asks for, the `Type`, the `Scheme` it names (`None`
/// for a family that carries none), the Region it is created in and how many subnets it is placed
/// across.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    region: &'static str,
    subnets: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "an internal application load balancer",
        name: "inside-alb-private",
        lb_type: "application",
        scheme: Some("internal"),
        region: "us-west-2",
        subnets: 2,
    },
    Row {
        // The `Name` travels into the published name as the caller wrote it: a DNS name is
        // compared without regard to case (RFC 4343), and the value names the load balancer the
        // account holds under THAT name.
        case: "an internal application load balancer whose name carries capitals",
        name: "Inside-ALB-Mixed2Case",
        lb_type: "application",
        scheme: Some("internal"),
        region: "eu-west-1",
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer with a one-character name",
        name: "i",
        lb_type: "application",
        scheme: Some("internal"),
        region: "us-west-2",
        subnets: 2,
    },
    Row {
        case: "an internal network load balancer across three subnets",
        name: "inside-nlb-7-private-01",
        lb_type: "network",
        scheme: Some("internal"),
        region: "eu-west-1",
        subnets: 3,
    },
    Row {
        case: "an internet-facing application load balancer",
        name: "outside-alb-public",
        lb_type: "application",
        scheme: Some("internet-facing"),
        region: "us-west-2",
        subnets: 2,
    },
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`), so this row publishes an address too.
        case: "an application load balancer naming no scheme",
        name: "outside-alb-default",
        lb_type: "application",
        scheme: None,
        region: "eu-west-1",
        subnets: 2,
    },
    Row {
        // "You can't specify a scheme for a Gateway Load Balancer", so this row names none.
        case: "a gateway load balancer",
        name: "outside-gwlb",
        lb_type: "gateway",
        scheme: None,
        region: "us-west-2",
        subnets: 1,
    },
];

/// The zone the name of a load balancer of `row`'s family sits in: the Region ahead of the `elb`
/// label for an Application Load Balancer, the other way round for a Network or Gateway one, over
/// the zone this emulator may announce a name of its own in.
fn expected_zone(row: &Row) -> String {
    match row.lb_type {
        "application" => format!("{}.{ELB_LABEL}.{LOOPBACK_ZONE}", row.region),
        _ => format!("{ELB_LABEL}.{}.{LOOPBACK_ZONE}", row.region),
    }
}

/// Create the load balancer `row` describes, and answer its ARN beside the value it published.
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
    let reply = call_in_region(router, row.region, &form).await;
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
async fn described(router: &MultiServiceRouter, row: &Row, arn: &str) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call_in_region(router, row.region, &form).await;
    assert_eq!(
        read.status, 200,
        "case {:?}: expected the read to be served, got {} body {}",
        row.case, read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, read.body))
}

/// Create an HTTP listener whose default action answers [`SERVED_BODY`], so a request addressed
/// to the published name is answered out of that load balancer's own configuration.
///
/// A Network or Gateway Load Balancer takes no HTTP listener, so only an Application row gets
/// one: those families hand the connection they accept to what their target group selects, and
/// an answer of their own would be no listener's.
async fn create_listener(router: &MultiServiceRouter, row: &Row, lb_arn: &str) {
    if row.lb_type != "application" {
        return;
    }
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", lb_arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("DefaultActions.member.1.Type", "fixed-response"));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.StatusCode",
        "200",
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.ContentType",
        "text/plain",
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.MessageBody",
        SERVED_BODY,
    ));
    let reply = call_in_region(router, row.region, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected CreateListener to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// Hold `published` to being the host NAME Elastic Load Balancing's form gives `row`'s load
/// balancer: one label naming the load balancer, carrying the scheme's reserved prefix exactly
/// where the form does and the caller's own `Name` as written, on the zone its family's form puts
/// it under — with no port and no address literal anywhere in it.
fn assert_is_its_published_name(row: &Row, published: &str) {
    let case = row.case;
    assert!(
        addressed_port(Some(published)).is_none(),
        "case {case:?}: expected a name with no port written into it, got {published:?}"
    );
    assert!(
        published.parse::<IpAddr>().is_err(),
        "case {case:?}: expected a name rather than an address literal, got {published:?}"
    );
    let (label, zone) = published
        .split_once('.')
        .unwrap_or_else(|| panic!("case {case:?}: expected a name of several labels, got {published:?}"));
    assert_eq!(
        zone,
        expected_zone(row),
        "case {case:?}: expected the name to sit under the zone its family's form puts it in, got \
         {published:?}"
    );
    // Only an INTERNAL Application Load Balancer's name carries the reserved prefix: the Network
    // form states no scheme at all.
    let carries_prefix = row.lb_type == "application" && row.scheme == Some("internal");
    assert_eq!(
        label.starts_with(INTERNAL_PREFIX),
        carries_prefix,
        "case {case:?}: expected the {INTERNAL_PREFIX:?} prefix exactly for an internal \
         application load balancer, got {published:?}"
    );
    let named = match carries_prefix {
        true => label.trim_start_matches(INTERNAL_PREFIX),
        false => label,
    };
    // The caller's own `Name` travels into the label AS WRITTEN, with the id minted for the name
    // behind it.
    let id = named.strip_prefix(&format!("{}-", row.name)).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the load balancer's own name {:?} as written in {published:?}",
            row.name
        )
    });
    assert!(
        !id.is_empty() && id.chars().all(|digit| digit.is_ascii_alphanumeric()),
        "case {case:?}: expected an id beside the name, got {id:?} in {published:?}"
    );
}

/// RULE: see the module docs — the value each scheme publishes, the form of a published name, and
/// what that name is then good for: it resolves to that load balancer's nodes, a request carrying
/// it as its `Host` is answered by its own listener, and so is a request carrying a name built on
/// top of it.
#[tokio::test]
async fn an_internal_load_balancer_publishes_the_name_it_is_reached_by() {
    let (router, engine) = emulator();
    let register = PublishedResourceNameRegister::of(&*engine)
        .expect("the shared engine vends the published-name register");
    // Every value published, so no two load balancers publish the same one.
    let mut seen: Vec<String> = Vec::new();

    for row in ROWS {
        let case = row.case;
        let (arn, published) = create(&router, row).await;
        create_listener(&router, row, &arn).await;
        // The move to `active` the clock owes the load balancer, placed rather than slept for.
        settle(&engine, &arn, std::time::SystemTime::now() - std::time::Duration::from_secs(1));
        let name = published_host(&engine, &published);

        // WHICH of the two values the load balancer publishes follows from who its clients are.
        match publishes_its_name(row.scheme) {
            true => {
                assert_eq!(
                    published, name,
                    "case {case:?}: expected the name it publishes as its DNSName"
                );
                assert_is_its_published_name(row, &published);
            }
            false => {
                assert!(
                    is_reachable_authority(&published),
                    "case {case:?}: expected the address this emulator serves it at, got \
                     {published:?}"
                );
                assert_ne!(
                    published, name,
                    "case {case:?}: expected the address rather than the name it is given"
                );
                // The name is still minted for it, in the same form.
                assert_is_its_published_name(row, &name);
            }
        }

        // Whichever value it published, a later read reports that one.
        assert_eq!(
            described(&router, row, &arn).await,
            published,
            "case {case:?}: a read must report the value the create published"
        );
        assert!(
            !seen.contains(&published),
            "case {case:?}: every load balancer publishes a value of its own, {published:?} \
             repeated"
        );
        seen.push(published.clone());

        // This emulator serves every one of them at an address of its own.
        assert!(
            is_reachable_authority(&dialable_address(&engine, &published)),
            "case {case:?}: expected this emulator to serve the load balancer at an address a \
             client can dial"
        );

        // The NAME resolves to that load balancer's nodes, which is what a client inside the
        // emulated network does with the value before it sends anything.
        let resolved = register.addresses_of(&name);
        assert!(
            !resolved.is_empty(),
            "case {case:?}: expected the name {name:?} to resolve to this load balancer's nodes, \
             got {resolved:?}"
        );

        // A name BUILT ON TOP of the published one — `dualstack.` ahead of it, as a Route 53
        // alias target to a load balancer is written — lies in that load balancer's own zone,
        // which is what a value with a port in it could never do.
        let built_on_top = format!("dualstack.{name}");
        assert!(
            register.answer(&built_on_top).is_some(),
            "case {case:?}: expected {built_on_top:?} to lie in the zone this load balancer's \
             name sits in"
        );

        // And a request addressed to the name — as the client that resolved it writes it, in any
        // case, since a name is compared without regard to case — is answered by that load
        // balancer's own listener. An Application listener answers the client's own request; a
        // Network or Gateway one hands the connection it accepts to what its target group
        // selects, so an answer of its own would be no listener's and those rows rest on the
        // readings above.
        if row.lb_type != "application" {
            continue;
        }
        for addressed in [name.clone(), name.to_ascii_uppercase()] {
            let answered = send(&router, "GET", &addressed, "/", &[]).await;
            assert_eq!(
                (answered.status, answered.body.as_str()),
                (200, SERVED_BODY),
                "case {case:?}: expected the listener's own answer for a request addressed to \
                 {addressed:?}, got {} body {:?}",
                answered.status,
                answered.body
            );
        }
    }
}
