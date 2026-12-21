// SPDX-License-Identifier: CC0-1.0

//! What an ALIAS record set whose target names a RESOURCE OF ANOTHER SERVICE is answered with,
//! and the health such an alias inherits from it.
//!
//! RULE: **an alias target names "the Amazon Web Services resource … that you want to route
//! traffic to" by the name that resource's own control plane published, so a query for the alias
//! is answered with the ADDRESSES that service reports the resource is reached at — the addresses
//! of its own network interfaces — in the family the query asks about; and where
//! `EvaluateTargetHealth` is true the alias "inherits the health of the referenced Amazon Web
//! Services resource, such as an ELB load balancer", so it answers only while that service
//! reports the resource is serving, and the name falls to the other resources standing at it
//! while it is not.**
//!
//! Neither fact is this service's: the resource is the owning service's record and the addresses
//! are the ones its nodes hold, so both are read out of the register that service records them in
//! (`service_common::published_resource_names`) at the instant the query is answered. This suite
//! registers one publisher of its own on the engine — a service publishing two names, each
//! standing for a set of addresses, whose serving condition the suite can move — which is exactly
//! the shape a load balancer's own service records, and then drives the answers through the
//! service's HTTP surface.
//!
//! The rows span what the rule generalises over: how many addresses the resource holds (one,
//! several), which families they are in (IPv4 only, IPv4 and IPv6 together), the family the query
//! asks about, the spelling of the target (as published, fully qualified, upper case), a target
//! no service published anything for, and — for the health half — a simple alias beside a
//! failover pair over the same resource, before and after it starts serving.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::dns_answers::{ask_for, record_data, response_code};
use crate::hosted_zone_records::{call, create_zone_body, Reply};
use crate::record_set_validation::{change, submit, Rrset};

/// The zone every row below is queried inside.
const ZONE: &str = "published-alias.example.com";

/// The hosted zone id the rows name in their `AliasTarget`: one a publishing service hands a
/// caller for its own resource — an API Gateway regional domain name's `regionalHostedZoneId`,
/// "the region-specific Amazon Route 53 Hosted Zone ID of the regional endpoint" — which is no
/// zone of this account and whose contents this store cannot decide, so what the rows turn on is
/// the target itself rather than the zone it was declared under.
const FOREIGN_ZONE_ID: &str = "Z1UJRXOUMOOFQ8";

/// The response code of a query the zone answers, record data or not.
const NOERROR: &str = "NOERROR";

/// The name the publisher below publishes for a resource reached over IPv4 alone, at two
/// addresses — one per node, which is what a load balancer attached to two subnets holds.
const IPV4_RESOURCE: &str = "internal-probe-one-1a2b3c.us-west-2.elb.localhost";

/// The name it publishes for a resource reached at one IPv4 and one IPv6 address.
const DUAL_RESOURCE: &str = "probe-two-4d5e6f.us-west-2.elb.localhost";

/// A name no service of this emulator published anything for: the register says nothing about it,
/// so the alias is answered as it was before any register existed.
const UNPUBLISHED_RESOURCE: &str = "d111111abcdef8.cloudfront.net";

/// The addresses [`IPV4_RESOURCE`] is reached at.
const IPV4_ADDRESSES: &[&str] = &["10.0.1.37", "10.0.2.84"];

/// The addresses [`DUAL_RESOURCE`] is reached at.
const DUAL_ADDRESSES: &[&str] = &["10.0.3.11", "2001:db8::7"];

/// One service's published resources, as the service that owns them answers for them: a name
/// stands for a set of addresses, and whether the resource behind it is SERVING is a condition
/// the owner can move — which is what makes the health an alias inherits a reading of the live
/// record rather than of a copy.
struct ProbePublisher {
    /// Whether the resources this publisher owns are serving right now.
    serving: Arc<AtomicBool>,
}

impl PublishedResourceNames for ProbePublisher {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
        let addresses = match asked.as_str() {
            IPV4_RESOURCE => IPV4_ADDRESSES,
            DUAL_RESOURCE => DUAL_ADDRESSES,
            _ => return None,
        };
        Some(PublishedNameAnswer::Addresses(
            addresses
                .iter()
                .map(|address| address.parse::<IpAddr>().expect("a published address"))
                .collect(),
        ))
    }

    fn published_name_health(&self, name: &str) -> Option<bool> {
        let asked = name.trim().trim_end_matches('.').to_ascii_lowercase();
        match asked.as_str() {
            IPV4_RESOURCE | DUAL_RESOURCE => Some(self.serving.load(Ordering::SeqCst)),
            _ => None,
        }
    }
}

/// A router with just this service mounted, beside the register a service that owns resources
/// records its published names in — the register this service's answer path reads.
fn published(serving: bool) -> (MultiServiceRouter, Arc<AtomicBool>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_route53_awsdnsv20130401::EmulatedService::new(Arc::clone(&engine)),
    );
    let serving = Arc::new(AtomicBool::new(serving));
    PublishedResourceNameRegister::of(&*engine)
        .expect("the engine vends the register")
        .registering(
            "probe-balancing",
            Arc::new(ProbePublisher {
                serving: Arc::clone(&serving),
            }),
        );
    (router, serving)
}

/// Create [`ZONE`] and answer its bare id.
async fn create_zone(router: &MultiServiceRouter, reference: &str) -> String {
    let reply: Reply = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, reference, ""),
    )
    .await;
    assert_eq!(
        reply.status, 201,
        "creating {ZONE}: expected 201, got {} with body {}",
        reply.status, reply.body
    );
    reply
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", reply.body))
        .trim_start_matches("/hostedzone/")
        .to_string()
}

/// Seed one record set and assert the batch was accepted.
async fn seed(router: &MultiServiceRouter, zone_id: &str, record: &Rrset) {
    let reply = submit(router, zone_id, &change("CREATE", record)).await;
    assert_eq!(
        reply.status, 200,
        "seeding {record:?}: expected 200, got {} with body {}",
        reply.status, reply.body
    );
}

/// One row: the alias to seed, the query to ask of it, and the record data the answer carries.
struct Row {
    case: &'static str,
    /// The name the alias record set stands at, inside [`ZONE`].
    name: &'static str,
    /// The record set's own type, which is also the type queried.
    rr_type: &'static str,
    /// The `AliasTarget.DNSName` the record set routes to.
    target: &'static str,
    /// The record data the query must be answered with.
    answer: &'static [&'static str],
}

/// The rows, crossing how many addresses a published resource holds and in which families with
/// the family the query asks about, and the spellings a target may be written in.
const ROWS: &[Row] = &[
    Row {
        case: "an A query for a resource reached at two IPv4 addresses",
        name: "four.published-alias.example.com",
        rr_type: "A",
        target: IPV4_RESOURCE,
        answer: IPV4_ADDRESSES,
    },
    Row {
        case: "an AAAA query for that same IPv4-only resource: the name exists, the type does not",
        name: "four.published-alias.example.com",
        rr_type: "AAAA",
        target: IPV4_RESOURCE,
        answer: &[],
    },
    Row {
        case: "an A query for a resource reached in both families",
        name: "dual.published-alias.example.com",
        rr_type: "A",
        target: DUAL_RESOURCE,
        answer: &["10.0.3.11"],
    },
    Row {
        case: "an AAAA query for that same resource",
        name: "dual.published-alias.example.com",
        rr_type: "AAAA",
        target: DUAL_RESOURCE,
        answer: &["2001:db8::7"],
    },
    Row {
        case: "a target written fully qualified",
        name: "dotted.published-alias.example.com",
        rr_type: "A",
        target: "internal-probe-one-1a2b3c.us-west-2.elb.localhost.",
        answer: IPV4_ADDRESSES,
    },
    Row {
        case: "a target written in upper case",
        name: "shouted.published-alias.example.com",
        rr_type: "A",
        target: "INTERNAL-PROBE-ONE-1A2B3C.US-WEST-2.ELB.LOCALHOST",
        answer: IPV4_ADDRESSES,
    },
    Row {
        case: "a target no service of this emulator published anything for",
        name: "foreign.published-alias.example.com",
        rr_type: "A",
        target: UNPUBLISHED_RESOURCE,
        answer: &["d111111abcdef8.cloudfront.net."],
    },
];

#[tokio::test]
async fn an_alias_answers_the_addresses_its_targets_own_service_publishes() {
    let (router, _serving) = published(true);
    let zone_id = create_zone(&router, "published-alias-addresses").await;
    for row in ROWS {
        seed(
            &router,
            &zone_id,
            &Rrset::new(row.name, row.rr_type).alias(FOREIGN_ZONE_ID, row.target),
        )
        .await;
    }
    for row in ROWS {
        let reply = ask_for(&router, &zone_id, row.name, row.rr_type).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected 200, got {} with body {}",
            row.case, reply.status, reply.body
        );
        let code = response_code(&reply);
        assert_eq!(
            code, NOERROR,
            "case {:?}: expected {NOERROR}, got {code:?}",
            row.case
        );
        let answered = record_data(&reply);
        assert_eq!(
            answered, row.answer,
            "case {:?}: expected the record data {:?}, got {answered:?}",
            row.case, row.answer
        );
        // Whatever the resource is reached at, the addresses are of the family the query asked
        // about: nothing is answered that is not record data of the queried type.
        for value in &answered {
            if let Ok(address) = value.parse::<IpAddr>() {
                let wanted = match row.rr_type {
                    "A" => address.is_ipv4(),
                    _ => address.is_ipv6(),
                };
                assert!(
                    wanted,
                    "case {:?}: {address} is no record data of type {}",
                    row.case, row.rr_type
                );
            }
        }
    }
}

/// The address the SECONDARY of the failover pair below answers with, which is a record set of
/// the zone's own rather than a resource of another service.
const STANDBY: &str = "192.0.2.77";

#[tokio::test]
async fn a_failover_alias_inherits_whether_its_target_is_serving() {
    // The health half of the rule: an alias that evaluates its target's health answers only
    // while the service owning that target reports it serving, and a simple alias beside it —
    // which evaluates nothing — answers the resource's addresses throughout.
    let (router, serving) = published(false);
    let zone_id = create_zone(&router, "published-alias-health").await;
    let ignored = format!("ignored.{ZONE}");
    let failover = format!("failover.{ZONE}");
    seed(
        &router,
        &zone_id,
        &Rrset::new(&ignored, "A").alias(FOREIGN_ZONE_ID, IPV4_RESOURCE),
    )
    .await;
    // The failover pair: a PRIMARY alias evaluating its target beside a SECONDARY of the zone's
    // own. The alias is written with `EvaluateTargetHealth` true, which is what a failover
    // primary must carry.
    let primary = Rrset::new(&failover, "A")
        .set_identifier("primary")
        .routing("<Failover>PRIMARY</Failover>")
        .alias(FOREIGN_ZONE_ID, IPV4_RESOURCE);
    let evaluating = change("CREATE", &primary).replace(
        "<EvaluateTargetHealth>false</EvaluateTargetHealth>",
        "<EvaluateTargetHealth>true</EvaluateTargetHealth>",
    );
    let accepted = submit(&router, &zone_id, &evaluating).await;
    assert_eq!(
        accepted.status, 200,
        "seeding the primary alias: expected 200, got {} with body {}",
        accepted.status, accepted.body
    );
    seed(
        &router,
        &zone_id,
        &Rrset::new(&failover, "A")
            .set_identifier("secondary")
            .routing("<Failover>SECONDARY</Failover>")
            .ttl(60)
            .values(&[STANDBY]),
    )
    .await;

    // (what the resource's own service reports, what the failover name answers)
    let rows: &[(&str, bool, Vec<String>)] = &[
        (
            "while nothing behind the resource is serving",
            false,
            vec![STANDBY.to_string()],
        ),
        (
            "once it is serving",
            true,
            IPV4_ADDRESSES.iter().map(|held| held.to_string()).collect(),
        ),
        (
            "and again once it stops",
            false,
            vec![STANDBY.to_string()],
        ),
    ];
    for (case, reports_serving, expected) in rows {
        serving.store(*reports_serving, Ordering::SeqCst);
        let reply = ask_for(&router, &zone_id, &failover, "A").await;
        let answered = record_data(&reply);
        assert_eq!(
            answered, *expected,
            "case {case:?}: expected the failover name to answer {expected:?}, got {answered:?}"
        );
        // The simple alias evaluates nothing, so it answers the resource's addresses whatever
        // condition its service reports.
        let ignored_reply = ask_for(&router, &zone_id, &ignored, "A").await;
        let ignored_answer = record_data(&ignored_reply);
        assert_eq!(
            ignored_answer, IPV4_ADDRESSES,
            "case {case:?}: expected the alias that evaluates nothing to answer \
             {IPV4_ADDRESSES:?}, got {ignored_answer:?}"
        );
    }
}

#[test]
fn the_register_answers_only_for_the_names_its_own_service_publishes() {
    // The register's own contract, which the two suites above stand on: a name no registered
    // service publishes is one the register decides nothing about, so an alias to it is
    // answered the way it was before any service published a name at all.
    let engine = engine::InMemoryEngine::new();
    let register =
        PublishedResourceNameRegister::of(&engine).expect("the engine vends the register");
    assert_eq!(
        register.addresses_of(UNPUBLISHED_RESOURCE),
        Vec::<IpAddr>::new(),
        "an engine with nothing registered must publish no address"
    );
    assert_eq!(
        register.health_of(UNPUBLISHED_RESOURCE),
        None,
        "an engine with nothing registered must assess no resource"
    );
    register.registering(
        "probe-balancing",
        Arc::new(ProbePublisher {
            serving: Arc::new(AtomicBool::new(true)),
        }),
    );
    assert_eq!(
        register.addresses_of(IPV4_RESOURCE),
        vec![
            IpAddr::V4(Ipv4Addr::new(10, 0, 1, 37)),
            IpAddr::V4(Ipv4Addr::new(10, 0, 2, 84)),
        ],
        "a published name must resolve to what its own service answers"
    );
    assert_eq!(
        register.addresses_of(DUAL_RESOURCE),
        vec![
            IpAddr::V4(Ipv4Addr::new(10, 0, 3, 11)),
            IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 7)),
        ],
        "a resource reached in both families must publish both addresses"
    );
    assert_eq!(
        register.health_of(UNPUBLISHED_RESOURCE),
        None,
        "a name this service publishes nothing for must be assessed by nothing"
    );
}
