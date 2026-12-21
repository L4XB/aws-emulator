// SPDX-License-Identifier: CC0-1.0

//! What the in-VPC Resolver data plane answers for a name NO zone of the VPC holds: the query it
//! RECURSES for.
//!
//! RULE: the Amazon-provided Resolver of a VPC recurses for a name outside the zones reaching that
//! VPC, so a name a PUBLIC hosted zone of the account is delegated is answered out of that zone's
//! own records — `NOERROR` with the records it holds, carrying the zone's own TTL and NOT
//! authoritative, because the authority for the name is the zone's and not the Resolver's — a name
//! that zone holds nothing at is answered as the name that does not exist the zone says it is, and
//! only a name under a zone nothing of this account publishes is left as a query this resolver
//! could not answer.
//!
//! The rows differ along what the rule generalises over: the record type asked for (`A`, `AAAA`,
//! `CNAME`), whether the name stands at an alias or at the records themselves, whether the zone
//! holds the name at all, and whether any zone of the account covers it.
//!
//! Both halves come from the services that OWN them: the hosted zone is created through Route 53's
//! own API, over the wire exactly as an account creates one, and its records are published through
//! that service's own publication seam — so nothing here passes off a record of its own as one the
//! account holds, and what the Resolver answers is read off Route 53's single copy of them at the
//! instant it is asked.

use std::net::Ipv4Addr;
use std::sync::Arc;

use service_com_amazonaws_route53_awsdnsv20130401 as route53;
use service_com_amazonaws_route53resolver_route53resolver::state::{
    Answer, Resolution, ResponseCode, StoredVpcDns, PROTOCOL_UDP, TYPE_A, TYPE_AAAA, TYPE_CNAME,
    VPC_RESOLVER_LINK_LOCAL_OCTETS,
};
use service_com_amazonaws_route53resolver_route53resolver::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use super::harness::emulator_on;

/// The public hosted zone the account publishes, and the names it holds.
const ZONE: &str = "widgets-inventory.com";
/// A name of that zone standing at an address record.
const HELD_NAME: &str = "api.widgets-inventory.com";
/// A name of it standing at an address record of the other family.
const HELD_V6_NAME: &str = "ipv6.widgets-inventory.com";
/// A name of it standing at an ALIAS of [`HELD_NAME`].
const ALIAS_NAME: &str = "www.widgets-inventory.com";
/// A name of it the zone holds no record set at all at.
const ABSENT_NAME: &str = "nothing.widgets-inventory.com";
/// A name under a zone NOTHING of this account publishes, which a recursion out on the network
/// would have followed to somebody else's name servers.
const UNPUBLISHED_NAME: &str = "broker.nowhere-published.com";

/// The addresses those names stand for: addresses the standards reserve for documentation (RFC
/// 5737 §3 TEST-NET-3, RFC 3849 §2), so nothing routable is named here.
const HELD_ADDRESS: &str = "203.0.113.9";
const HELD_V6_ADDRESS: &str = "2001:db8::9";

/// The TTL the zone's record sets carry, inside `ResourceRecordSet$TTL`'s modelled 0..=172800 —
/// and NOT the TTL this plane answers a record of its own with, so a row proves the recursed answer
/// carries the zone's TTL rather than a default of the resolver's.
const RECORD_TTL: i64 = 300;

/// The address the client asking these questions holds inside the VPC it is in, which is the
/// SOURCE of its queries.
const SOURCE_IP: &str = "10.0.3.44";

/// One row: the question asked, and the answer the Resolver must come back with.
struct Row {
    case: &'static str,
    name: &'static str,
    record_type: &'static str,
    code: ResponseCode,
    /// The answer section, as `(owner name, TTL, record type, value)`.
    records: Vec<(String, i64, &'static str, String)>,
}

/// A name as this emulator's DNS canonicalises one: lower-cased and terminated by the root dot
/// (`ResourceRecordSet$Name`, "Route 53 treats www.example.com and www.example.com. as
/// identical"), which is the form every record of an answer carries.
fn fully_qualified(name: &str) -> String {
    format!("{name}.")
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a name the account's public zone holds an address at",
            name: HELD_NAME,
            record_type: TYPE_A,
            code: ResponseCode::NoError,
            records: vec![(
                fully_qualified(HELD_NAME),
                RECORD_TTL,
                TYPE_A,
                HELD_ADDRESS.to_string(),
            )],
        },
        Row {
            case: "a name of that zone asked for an address of the other family",
            name: HELD_V6_NAME,
            record_type: TYPE_AAAA,
            code: ResponseCode::NoError,
            records: vec![(
                fully_qualified(HELD_V6_NAME),
                RECORD_TTL,
                TYPE_AAAA,
                HELD_V6_ADDRESS.to_string(),
            )],
        },
        Row {
            case: "an alias of that zone, asked for an address",
            name: ALIAS_NAME,
            record_type: TYPE_A,
            code: ResponseCode::NoError,
            records: vec![
                (
                    fully_qualified(ALIAS_NAME),
                    RECORD_TTL,
                    TYPE_CNAME,
                    fully_qualified(HELD_NAME),
                ),
                (
                    fully_qualified(HELD_NAME),
                    RECORD_TTL,
                    TYPE_A,
                    HELD_ADDRESS.to_string(),
                ),
            ],
        },
        Row {
            case: "the same alias, asked about itself",
            name: ALIAS_NAME,
            record_type: TYPE_CNAME,
            code: ResponseCode::NoError,
            records: vec![(
                fully_qualified(ALIAS_NAME),
                RECORD_TTL,
                TYPE_CNAME,
                fully_qualified(HELD_NAME),
            )],
        },
        Row {
            case: "a name of that zone the zone holds nothing at",
            name: ABSENT_NAME,
            record_type: TYPE_A,
            code: ResponseCode::NxDomain,
            records: Vec::new(),
        },
        Row {
            case: "a name under a zone nothing of this account publishes",
            name: UNPUBLISHED_NAME,
            record_type: TYPE_A,
            code: ResponseCode::ServFail,
            records: Vec::new(),
        },
        Row {
            case: "the same name in upper case, which names the same record",
            name: "API.Widgets-Inventory.COM",
            record_type: TYPE_A,
            code: ResponseCode::NoError,
            records: vec![(
                fully_qualified(HELD_NAME),
                RECORD_TTL,
                TYPE_A,
                HELD_ADDRESS.to_string(),
            )],
        },
    ]
}

/// RULE: see the module doc — a name of the account's own public hosted zone resolves inside a VPC,
/// out of that zone's records, and a name under nobody's zone here stays a query the resolver could
/// not answer.
#[tokio::test]
async fn the_vpc_resolver_recurses_into_the_accounts_own_public_hosted_zones() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Pinned off so the suite does not depend on how the emulator process was started: what is
    // asserted here is what the Resolver answers, not the emulator's SigV4 check.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(route53::EmulatedService::new(Arc::clone(&engine)));
    // The VPC the client sits in is a record of the account's own Amazon EC2 inventory, which is
    // what decides that a resolver answers in it at all, so it is held there the way every suite
    // of this crate holds one.
    let vpc = emulator_on(Arc::clone(&engine)).hold_vpc();

    create_public_zone(&router, ZONE).await;
    publish(&engine, HELD_NAME, TYPE_A, HELD_ADDRESS);
    publish(&engine, HELD_V6_NAME, TYPE_AAAA, HELD_V6_ADDRESS);
    publish(&engine, ALIAS_NAME, TYPE_CNAME, HELD_NAME);

    let plane = StoredVpcDns::of(&*engine).expect("the engine carries this service's own store");
    let view = plane.view_for_client(&vpc, SOURCE_IP, &[]);
    let resolver = Ipv4Addr::from(VPC_RESOLVER_LINK_LOCAL_OCTETS).to_string();

    for row in rows() {
        let answer = match view.answer(&resolver, row.name, row.record_type, PROTOCOL_UDP) {
            Resolution::Answered(answer) => answer,
            other => panic!(
                "case {:?}: expected the VPC's resolver at {resolver} to answer {} {}, got \
                 {other:?}",
                row.case, row.name, row.record_type
            ),
        };
        assert_eq!(
            answer.code, row.code,
            "case {:?}: expected response code {:?}, got {:?} ({answer:?})",
            row.case, row.code, answer.code
        );
        assert!(
            !answer.authoritative,
            "case {:?}: a recursed answer is not this resolver's own authority's, got \
             {answer:?}",
            row.case
        );
        let answered = reported(&answer);
        let expected: Vec<(String, i64, String, String)> = row
            .records
            .iter()
            .map(|(name, ttl, record_type, value)| {
                (
                    name.clone(),
                    *ttl,
                    (*record_type).to_string(),
                    value.clone(),
                )
            })
            .collect();
        assert_eq!(
            answered, expected,
            "case {:?}: expected the answer section {expected:?}, got {answered:?}",
            row.case
        );
    }
}

/// The answer section as a row states one.
fn reported(answer: &Answer) -> Vec<(String, i64, String, String)> {
    answer
        .records
        .iter()
        .map(|record| {
            (
                record.name.clone(),
                record.ttl,
                record.record_type.clone(),
                record.value.clone(),
            )
        })
        .collect()
}

/// Create the PUBLIC hosted zone `name` through Route 53's own API — one REST-XML
/// `POST /2013-04-01/hostedzone`, the request that service really serves.
async fn create_public_zone(router: &MultiServiceRouter, name: &str) {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <CreateHostedZoneRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
         <Name>{name}</Name>\
         <CallerReference>in-vpc-recursion-to-public-dns</CallerReference>\
         </CreateHostedZoneRequest>"
    );
    let request = ::http::Request::builder()
        .method("POST")
        .uri("https://route53.amazonaws.com/2013-04-01/hostedzone")
        .header("content-type", "application/xml")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20261021/us-east-1/route53/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=not-verified-in-this-test",
        )
        .body(::bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    assert_eq!(
        status,
        201,
        "Route 53 must create the public hosted zone {name}, got {status}: {}",
        String::from_utf8_lossy(response.body())
    );
}

/// Publish one record set into the zone of the account that answers for `name`, through Route 53's
/// own publication seam — the same write a service of this emulator publishing a name for one of
/// its own resources makes.
fn publish(engine: &Arc<engine::InMemoryEngine>, name: &str, record_type: &str, value: &str) {
    let published = route53::state::service_record_publication::publish_service_record(
        &**engine,
        name,
        record_type,
        value,
        RECORD_TTL,
    );
    assert!(
        published.is_some(),
        "Route 53 must publish {record_type} {name} into the account's own zone"
    );
}
