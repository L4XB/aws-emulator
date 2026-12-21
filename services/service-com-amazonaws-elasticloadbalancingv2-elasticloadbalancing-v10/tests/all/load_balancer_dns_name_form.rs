// SPDX-License-Identifier: CC0-1.0

//! The value a load balancer publishes as its `DNSName`, over the wire, and the NAME it is
//! given beside it.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load
//! balancer" — the ONE value a client is handed. A load balancer every client of which is one
//! INSIDE the emulated network (`Scheme` `internal`, whose nodes "have only private IP
//! addresses", so it "can route requests only from clients with access to the VPC for the load
//! balancer") publishes the NAME itself, with no port; any other load balancer publishes the
//! `host:port` this emulator SERVES it at, because a client of one sits outside this process and
//! resolves no name this emulator minted. The NAME Elastic Load Balancing DERIVES from its own
//! `Name`, an id generated for the name, the Region it was created in and — for an Application
//! Load Balancer — its `Scheme` is kept either way:
//! `internal-<name>-<id>.<region>.elb.<zone>` for an internal one and the same form without that
//! fixed prefix for an internet-facing one, while a Network or Gateway Load Balancer's name puts
//! the `elb` label ahead of the Region and states no scheme at all.**
//!
//! Two things about the value are this emulator's and are asserted as such. The ADDRESS this
//! emulator serves the load balancer at is the socket's own, since the core assigns the bind
//! interface and the port of every socket it opens, and a host only the resolvers INSIDE this
//! emulator answer leads a client outside this process nowhere. The NAME is the load balancer's
//! ([`service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::LoadBalancerRecord::published_host`]),
//! read here off the one store the control plane writes, and it is written over the zone this
//! emulator may announce a name of its own in — the loopback zone RFC 6761 reserves for the
//! interface the core binds its listeners on, which a resolver answers with that interface — and
//! never the `amazonaws.com` zone Elastic Load Balancing's guides publish, which resolves
//! nowhere near this process or, worse, at genuine AWS infrastructure.
//!
//! The rows span what the rule generalises over: every family the model's
//! `LoadBalancerTypeEnum` names, both schemes its `LoadBalancerSchemeEnum` names for the
//! families that carry one, a request that names no scheme at all (whose documented default is
//! the public one), names of different shapes and lengths, and two Regions — each of which the
//! name has to carry. Every assertion is made on what a later
//! `DescribeLoadBalancers` reports as well as on what the create answered, and no row asserts a
//! literal port or a literal generated id: the core assigns the one and the service mints the
//! other, so what is under test is the FORM of the name, that this emulator SERVES the load
//! balancer at an address a client can dial,
//! that the two reads agree on it, and that no two load balancers publish the same one.
//!
//! The wire harness (`emulator`, `call_in_region`, `action`, `p`) comes from
//! `provisioning_loop`; nothing here restates it. That a published value really ANSWERS — a
//! client dialling it, completing the handshake and being served — is
//! `published_address_by_family_and_scheme.rs`, `published_dns_name_is_dialled_as_it_stands.rs`
//! and `alb_https_listener_tls.rs`.

use std::sync::Arc;

use crate::provisioning_loop::{action, call_in_region, emulator, p, Reply};
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State as ElbState;
use service_common::data_plane_addressing::{
    addressed_port, authority_names_a_bound_socket, host_only, AWS_ENDPOINT_DNS_SUFFIXES,
    LOOPBACK_ZONE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The two Regions the rows run in: the one every other suite signs for, and a second one,
/// so a name that hard-coded a Region would fail a row.
const REGIONS: [&str; 2] = ["us-west-2", "eu-west-1"];

/// The HOST and the PORT a published value spells: the address a client opens a connection to
/// and the port it opens it on, both of which a published value of this emulator carries
/// because the core assigns the port of every socket it opens.
///
/// `pub(crate)` so every suite that reads a published address reads it one way.
pub(crate) fn published_host_and_port(published: &str) -> (&str, Option<u16>) {
    let port = addressed_port(Some(published)).and_then(|port| u16::try_from(port).ok());
    (host_only(published), port)
}

/// Whether `published` is a value a client DIALS as it stands: the tree's one reading of that
/// question ([`authority_names_a_bound_socket`] — a port within the range a TCP port is numbered
/// in, on a host that names the interface this emulator's listeners are BOUND on, which is the
/// only interface a listener of this process is reached at).
///
/// A NAME of this emulator's own is not such a host, whatever zone it sits in: nothing on the
/// machine a client outside this process runs on resolves it. That name is kept beside the
/// address ([`published_host`]) and answered by this emulator's own resolvers.
///
/// `pub(crate)` so every suite that asserts on a published address reads "an address a client
/// can dial" from one definition.
pub(crate) fn is_reachable_authority(published: &str) -> bool {
    authority_names_a_bound_socket(published)
}

/// The port of a published address, which is the port a case dials on loopback.
///
/// `pub(crate)` for the same reason: one reading of a published value for the whole crate.
pub(crate) fn published_port(published: &str) -> u16 {
    let (_host, port) = published_host_and_port(published);
    port.unwrap_or_else(|| {
        panic!("the published address {published:?} carries no port the socket answers on")
    })
}

/// The host NAME Elastic Load Balancing's form gives the load balancer that published
/// `published`, read off the one store the control plane writes — the name every resolver of
/// this emulator answers with that load balancer's nodes, which is the `DNSName` member itself
/// for a load balancer that publishes its name and the value kept beside the address for one
/// that publishes the address this emulator serves it at.
///
/// `pub(crate)` so every suite that reads that name reads it one way.
pub(crate) fn published_host(engine: &Arc<engine::InMemoryEngine>, published: &str) -> String {
    let state = engine.state::<ElbState>();
    let store = state.lock();
    store
        .load_balancers
        .values()
        .find(|record| record.dns_name == published)
        .map(|record| record.published_host.clone())
        .unwrap_or_else(|| panic!("no load balancer of this store is served at {published:?}"))
}

/// Whether a load balancer of `scheme` publishes as its `DNSName` the NAME Elastic Load
/// Balancing's form gives it rather than the address this emulator serves it at.
///
/// `internal` is the value of the model's `LoadBalancerSchemeEnum` whose nodes "have only
/// private IP addresses", so such a load balancer "can route requests only from clients with
/// access to the VPC for the load balancer" (`CreateLoadBalancerInput$Scheme`): every client of
/// one is a client inside the emulated network, and those resolve the names this emulator
/// publishes, so the member carries the name. Written out here rather than read from the
/// service, so the suite asserts the rule and not the implementation.
///
/// `pub(crate)` so every suite reading a published value tells the two apart one way.
pub(crate) fn publishes_its_name(scheme: Option<&str>) -> bool {
    scheme.is_some_and(|scheme| scheme.eq_ignore_ascii_case("internal"))
}

/// The address a client DIALS to reach the load balancer that published `published`: the value
/// itself where that value is an address, and the `host:port` this emulator SERVES the load
/// balancer at where the published value is the NAME it publishes — which is what an internal
/// load balancer publishes, since every client of one is a client inside the emulated network
/// and resolves the names this emulator publishes.
///
/// Read off the one store the control plane writes, so it is the address the create really
/// opened rather than one recomposed here.
///
/// `pub(crate)` so every suite that DIALS a load balancer reaches it one way.
pub(crate) fn dialable_address(engine: &Arc<engine::InMemoryEngine>, published: &str) -> String {
    if is_reachable_authority(published) {
        return published.to_string();
    }
    let state = engine.state::<ElbState>();
    let store = state.lock();
    let served = store
        .load_balancers
        .values()
        .find(|record| record.dns_name == published)
        .map(|record| record.served_authority.clone())
        .unwrap_or_else(|| panic!("no load balancer of this store publishes {published:?}"));
    assert!(
        is_reachable_authority(&served),
        "the load balancer that publishes {published:?} is served at {served:?}, which is no \
         address a client can dial"
    );
    served
}

/// One row: the case name, the load balancer's `Name`, the `Type` it is created with, the
/// `Scheme` it names (`None` for a family that carries none, and for a request that spells
/// none out), and how many subnets it is placed in.
struct Row {
    case: &'static str,
    name: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    subnets: usize,
}

/// Every family against both schemes it can carry, with names of different shapes and
/// lengths — the name is carried into the published host verbatim, so a row with hyphens and
/// digits in it is a different input from a plain one.
const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing application load balancer",
        name: "alb-public",
        lb_type: "application",
        scheme: Some("internet-facing"),
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer",
        name: "alb-private",
        lb_type: "application",
        scheme: Some("internal"),
        subnets: 2,
    },
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`), so this row carries no prefix either.
        case: "an application load balancer naming no scheme",
        name: "alb-default",
        lb_type: "application",
        scheme: None,
        subnets: 2,
    },
    Row {
        case: "an application load balancer with digits and hyphens in its name",
        name: "alb-7-edge-01",
        lb_type: "application",
        scheme: Some("internet-facing"),
        subnets: 3,
    },
    Row {
        case: "an internal application load balancer with a one-character name",
        name: "a",
        lb_type: "application",
        scheme: Some("internal"),
        subnets: 2,
    },
    Row {
        case: "an internet-facing network load balancer",
        name: "nlb-public",
        lb_type: "network",
        scheme: Some("internet-facing"),
        subnets: 1,
    },
    Row {
        case: "an internal network load balancer",
        name: "nlb-private",
        lb_type: "network",
        scheme: Some("internal"),
        subnets: 3,
    },
    Row {
        // A Gateway Load Balancer carries no scheme at all, so neither gateway row names
        // one; what they vary is the name and the placement.
        case: "a gateway load balancer in one subnet",
        name: "gwlb-public",
        lb_type: "gateway",
        scheme: None,
        subnets: 1,
    },
    Row {
        case: "a gateway load balancer in two subnets",
        name: "gwlb-private",
        lb_type: "gateway",
        scheme: None,
        subnets: 2,
    },
];

impl Row {
    /// How many subnets this row places its load balancer in, read where the create needs it.
    fn placed_in(&self) -> usize {
        self.subnets
    }
}

/// The fixed text of the name an INTERNAL Application Load Balancer is given, from the form
/// that family's guide publishes (`internal-my-load-balancer-1234567890.us-west-2.elb.amazonaws.com`).
const INTERNAL_PREFIX: &str = "internal-";

/// The label every Elastic Load Balancing name carries ahead of its zone, from the same forms
/// (`<name>-<id>.<region>.elb.…`, `<name>-<id>.elb.<region>.…`).
const ELB_LABEL: &str = "elb";

/// How many DECIMAL digits the id in an Application Load Balancer's name has, from the form its
/// guide publishes (`my-load-balancer-1234567890.us-west-2.elb.amazonaws.com`).
const APPLICATION_ID_DIGITS: usize = 10;

/// Judge one published value and the name beside it against the rule this suite states,
/// whatever `row` asked for.
///
/// `arn` is the ARN the same create answered: a Network or Gateway Load Balancer's name carries
/// the very id its ARN does, which is what pins that half of the form.
fn assert_published_form(
    case: &str,
    row: &Row,
    region: &str,
    arn: &str,
    published: &str,
    name: &str,
) {
    // What the MEMBER carries: the NAME itself for a load balancer every client of which is
    // one inside the emulated network, and an address a client dials as it stands otherwise.
    match publishes_its_name(row.scheme) {
        true => assert_eq!(
            published, name,
            "case {case:?}: expected the name it publishes, got {published:?}"
        ),
        false => {
            assert!(
                is_reachable_authority(published),
                "case {case:?}: expected an address a client can dial, got {published:?}"
            );
            let (host, _port) = published_host_and_port(published);
            // And its HOST is an interface THIS EMULATOR is reached at — the only interface a
            // listener of this process answers on — never a name that only the resolvers inside
            // this emulator answer, which leads a client outside this process nowhere
            // ([`authority_names_a_bound_socket`], the tree's one reading of such an address).
            assert!(
                authority_names_a_bound_socket(published),
                "case {case:?}: expected an authority a client outside this process reaches as \
                 it stands, got {host:?} in {published:?}"
            );
        }
    }
    let lowered = name.to_ascii_lowercase();
    // And the NAME beside it is never a host AWS publishes its own endpoints at: such a value
    // resolves nowhere near this process, or worse at genuine AWS infrastructure.
    for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !lowered.ends_with(suffix),
            "case {case:?}: expected no host of AWS's own, got one under {suffix:?}: {name:?}"
        );
    }
    assert!(
        addressed_port(Some(name)).is_none(),
        "case {case:?}: expected the name to carry no port, got {name:?}"
    );

    // The name is one LABEL naming the load balancer on the zone its family's form puts it
    // under: the Region ahead of the `elb` label for an Application Load Balancer, and the
    // other way round for a Network or Gateway one.
    let (label, zone) = lowered.split_once('.').unwrap_or_else(|| {
        panic!("case {case:?}: expected a name of several labels, got {name:?}")
    });
    let expected_zone = match row.lb_type {
        "application" => format!("{region}.{ELB_LABEL}.{LOOPBACK_ZONE}"),
        _ => format!("{ELB_LABEL}.{region}.{LOOPBACK_ZONE}"),
    };
    assert_eq!(
        zone, expected_zone,
        "case {case:?}: expected the name to sit under {expected_zone:?}, got {name:?}"
    );

    // The label is the SCHEME's fixed prefix, the load balancer's own Name and the id generated
    // for the name: only an INTERNAL Application Load Balancer's name carries that prefix.
    let internal_application = row.lb_type == "application" && row.scheme == Some("internal");
    assert_eq!(
        label.starts_with(INTERNAL_PREFIX),
        internal_application,
        "case {case:?}: expected the {INTERNAL_PREFIX:?} prefix exactly for an internal \
         application load balancer, got {name:?}"
    );
    let named = match internal_application {
        true => label.trim_start_matches(INTERNAL_PREFIX),
        false => label,
    };
    let id = named
        .strip_prefix(&format!("{}-", row.name.to_ascii_lowercase()))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the load balancer's own name {:?} in the name it \
                 publishes, got {name:?}",
                row.name
            )
        });
    match row.lb_type {
        // An Application Load Balancer's id is a decimal number minted for the name alone,
        // never the hexadecimal id its ARN carries.
        "application" => {
            assert!(
                id.len() == APPLICATION_ID_DIGITS && id.chars().all(|digit| digit.is_ascii_digit()),
                "case {case:?}: expected {APPLICATION_ID_DIGITS} decimal digits beside the \
                 name, got {id:?} in {name:?}"
            );
            assert_ne!(
                Some(id),
                arn.rsplit('/').next(),
                "case {case:?}: expected an id generated for the name rather than the ARN's, \
                 got {name:?} for {arn}"
            );
        }
        // A Network or Gateway Load Balancer's name carries the very id its ARN does.
        _ => assert_eq!(
            Some(id),
            arn.rsplit('/').next(),
            "case {case:?}: expected the id the ARN {arn} carries, got {name:?}"
        ),
    }
}

/// Create the load balancer `row` describes in `region`, and answer what the create replied.
async fn create(router: &MultiServiceRouter, region: &str, row: &Row) -> Reply {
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
    for index in 1..=row.placed_in() {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let reply = call_in_region(router, region, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?} in {region}: expected the create to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
}

/// RULE: see the module docs — every family and scheme is given the name Elastic Load
/// Balancing's form gives it, and publishes as its `DNSName` that name where every client of it
/// is one inside the emulated network and the address this emulator serves it at otherwise; a
/// later read reports the very value the create answered, and no two load balancers publish the
/// same one.
#[tokio::test]
async fn the_published_value_carries_the_name_of_its_family_and_scheme() {
    // Every value seen, so no two load balancers publish the same one.
    let mut seen: Vec<String> = Vec::new();

    for region in REGIONS {
        let (router, engine) = emulator();
        for row in ROWS {
            let case = row.case;
            let created = create(&router, region, row).await;
            let published = created
                .text("DNSName")
                .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", created.body));
            let arn = created
                .text("LoadBalancerArn")
                .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", created.body));

            let name = published_host(&engine, &published);
            assert_published_form(case, row, region, &arn, &published, &name);

            // The read reports the value the create answered: it is stored, not recomposed.
            let mut form = action("DescribeLoadBalancers");
            form.push(p("LoadBalancerArns.member.1", &arn));
            let read = call_in_region(&router, region, &form).await;
            assert_eq!(
                read.status, 200,
                "case {case:?} in {region}: expected 200 from the read, got {} body {}",
                read.status, read.body
            );
            assert_eq!(
                read.text("DNSName").as_deref(),
                Some(published.as_str()),
                "case {case:?} in {region}: a read must report the value the create published, \
                 got body {}",
                read.body
            );

            assert!(
                !seen.contains(&published),
                "case {case:?} in {region}: every load balancer publishes a value of its own, \
                 {published:?} repeated"
            );
            assert!(
                !seen.contains(&name),
                "case {case:?} in {region}: every load balancer is given a name of its own, \
                 {name:?} repeated"
            );
            seen.push(published);
            seen.push(name);
        }
    }
}

/// RULE: the NAME a load balancer is given BEGINS with the fixed prefix an internal
/// Application Load Balancer's name carries ([`INTERNAL_PREFIX`]) and with nothing else: the
/// prefix is part of the name Elastic Load Balancing gives such a load balancer
/// (`internal-my-load-balancer-1234567890.us-west-2.elb.amazonaws.com`), and no load balancer of
/// another scheme or family carries it. The `DNSName` member itself carries that load balancer's
/// ADDRESS, so the prefix is asserted where the name lives.
///
/// Asserted on the NAME the load balancer is given, looked up by the value the create answered
/// AND by the one a later `DescribeLoadBalancers` reports, over every row of the table above —
/// both schemes, all three families, a request naming no scheme, names of several shapes and two
/// Regions — so a name that carried the prefix for a load balancer that is not an internal
/// Application Load Balancer fails a row, and one that dropped it for an internal Application
/// Load Balancer fails another.
#[tokio::test]
async fn the_published_value_opens_with_the_prefix_of_its_scheme_and_family() {
    for region in REGIONS {
        let (router, engine) = emulator();
        for row in ROWS {
            let case = row.case;
            // Only an INTERNAL Application Load Balancer's name carries the prefix: the Network
            // and Gateway forms state no scheme at all, and an internet-facing name carries the
            // load balancer's own name as its first label.
            let internal_application = row.lb_type == "application" && row.scheme == Some("internal");
            let created = create(&router, region, row).await;
            let published = created
                .text("DNSName")
                .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", created.body));
            let arn = created
                .text("LoadBalancerArn")
                .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", created.body));
            let mut form = action("DescribeLoadBalancers");
            form.push(p("LoadBalancerArns.member.1", &arn));
            let read = call_in_region(&router, region, &form).await;
            assert_eq!(
                read.status, 200,
                "case {case:?} in {region}: expected 200 from the read, got {} body {}",
                read.status, read.body
            );
            let reported = read
                .text("DNSName")
                .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body));

            for (stage, value) in [("the create", &published), ("a later read", &reported)] {
                // The MEMBER is the NAME its form gives the load balancer where every client of
                // it is one inside the emulated network, and the address this emulator serves it
                // at otherwise — and the name is kept beside that address either way
                // ([`published_host`]), which is where the prefix and the first label are read.
                assert!(
                    is_reachable_authority(&dialable_address(&engine, value)),
                    "case {case:?} in {region} ({stage}): expected this emulator to serve the \
                     load balancer at an address a client can dial, got {value:?}"
                );
                let lowered = published_host(&engine, value).to_ascii_lowercase();
                assert_eq!(
                    lowered.starts_with(INTERNAL_PREFIX),
                    internal_application,
                    "case {case:?} in {region} ({stage}): expected the {INTERNAL_PREFIX:?} prefix \
                     exactly for an internal application load balancer, got {lowered:?}"
                );
                // And the load balancer's own name is the first label either way, after that
                // prefix where it carries one: the name names THIS load balancer.
                let label = lowered
                    .split('.')
                    .next()
                    .unwrap_or_else(|| panic!("case {case:?} ({stage}): no label in {lowered:?}"));
                let named = match internal_application {
                    true => label.trim_start_matches(INTERNAL_PREFIX),
                    false => label,
                };
                assert!(
                    named.starts_with(&format!("{}-", row.name.to_ascii_lowercase())),
                    "case {case:?} in {region} ({stage}): expected the load balancer's own name \
                     {:?} as the first label of {lowered:?}, got {named:?}",
                    row.name
                );
            }
        }
    }
}
