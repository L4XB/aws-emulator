// SPDX-License-Identifier: CC0-1.0

//! What a zone's own name servers answer an IP-BASED (CIDR) routing group with: the location
//! whose blocks HOLD the client subnet the query carries.
//!
//! RULE: a query carrying an EDNS(0) client subnet (RFC 7871 § 6) is answered from the member
//! of the group whose CIDR location holds that subnet — the most specific block that holds it
//! deciding, as any routing table over address blocks is read — while a subnet reaching OUTSIDE
//! every block of a location is not held by it, however much of it the subnet overlaps. A query
//! no location covers, and one that states no client subnet at all, is answered from the group's
//! `*` default member ("a `LocationName` with an asterisk '*' can be used to create a default
//! CIDR record"); a group holding no default answers NODATA — no record, no error, the zone's
//! own `SOA` in the authority section — which is what tells a resolver the name exists and has
//! no data for it (RFC 2308 § 2.2).
//!
//! The rows span what the rule generalises over: the containment direction on both sides of a
//! location's own prefix (a subnet equal to the block, one narrower than it, one wider than it),
//! the location a subnet falls in (two of them), a subnet in no location, a query stating no
//! subnet, both address families, and both groups — one with a default member and one without.
//!
//! Nothing here is canned: the blocks are the ones `ChangeCidrCollection` stored, the record
//! sets are the ones `ChangeResourceRecordSets` wrote, and the answers come back through the
//! name servers `CreateHostedZone` published.

use std::sync::Arc;

use service_common::authoritative_dns::Querier;
use simple_dns::RCODE;
use smithy_server_runtime::MultiServiceRouter;

use crate::cidr_collection_blocks::{change, change_collection, create_collection, PUT};
use crate::hosted_zone_records::{call, change_batch_body, create_zone_body, escape_xml, Reply};
use crate::origin_routed_answers::{
    asked, ipv4, name_servers, served, Answered, ClientSubnet, FAMILY_IPV6, SOA_TYPE_CODE,
};

/// The zone every row below asks inside.
const ZONE: &str = "ipanswers.example.com";

/// The name the group WITH a default member stands at, and the name the group without one
/// stands at.
const WITH_DEFAULT: &str = "span.ipanswers.example.com";
const WITHOUT_DEFAULT: &str = "edge.ipanswers.example.com";

/// The TTL every record set this suite publishes is held for.
const TTL: i64 = 60;

/// The locations the collection holds, as `(location, block)`: two IPv4 blocks far apart in the
/// address space and one IPv6 block, so a row can ask from either family.
const LOCATIONS: &[(&str, &str)] = &[
    ("east", "100.64.10.0/24"),
    ("west", "198.51.100.0/24"),
    ("six", "2001:db8::/32"),
];

/// The member of the group at `WITH_DEFAULT` bound to each location, and the default member:
/// `(location, the address it answers with)`.
const MEMBERS: &[(&str, &str)] = &[
    ("east", "192.0.2.1"),
    ("west", "192.0.2.2"),
    ("six", "192.0.2.3"),
    ("*", "192.0.2.9"),
];

/// Create the collection, the zone and the two groups, and answer the engine the name servers
/// are registered on beside the hosts the zone was delegated to.
async fn published_zone() -> (Arc<engine::InMemoryEngine>, Vec<String>) {
    let (router, engine) = served();
    let collection = create_collection(&router, "ip-based-answers").await;
    for (location, block) in LOCATIONS {
        let applied =
            change_collection(&router, &collection, None, &change(location, PUT, &[block])).await;
        assert_eq!(
            applied.status, 200,
            "putting {block} into {location}: expected 200, got {} with body {}",
            applied.status, applied.body
        );
    }
    let created: Reply = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, "ip-based-answers", ""),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "creating {ZONE}: expected 201, got {} with body {}",
        created.status, created.body
    );
    let zone_id = created
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", created.body))
        .trim_start_matches("/hostedzone/")
        .to_string();
    let hosts: Vec<String> = created
        .all("DelegationSet/NameServers/NameServer")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        !hosts.is_empty(),
        "the create must publish the zone's name servers; body {}",
        created.body
    );
    let member = |name: &str, location: &str, address: &str| {
        format!(
            "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{}</Name><Type>A</Type>\
             <SetIdentifier>{}</SetIdentifier><CidrRoutingConfig><CollectionId>{}</CollectionId>\
             <LocationName>{}</LocationName></CidrRoutingConfig><TTL>{TTL}</TTL>\
             <ResourceRecords><ResourceRecord><Value>{address}</Value></ResourceRecord>\
             </ResourceRecords></ResourceRecordSet></Change>",
            escape_xml(name),
            escape_xml(&format!("at-{}", location.replace('*', "default"))),
            escape_xml(&collection),
            escape_xml(location)
        )
    };
    // The group WITH a default member carries every location; the group WITHOUT one carries
    // just the first location, so a query no location covers has nothing to fall back to.
    let changes: String = MEMBERS
        .iter()
        .map(|(location, address)| member(WITH_DEFAULT, location, address))
        .chain(::std::iter::once(member(
            WITHOUT_DEFAULT,
            LOCATIONS[0].0,
            "192.0.2.21",
        )))
        .collect();
    let written = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&changes, Some("the IP-based groups the rows ask of")),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "publishing the IP-based groups: expected 200, got {} with body {}",
        written.status, written.body
    );
    (engine, hosts)
}

/// An IPv6 client subnet of `prefix_bits` bits over `address`.
const fn ipv6(prefix_bits: u8, address: &'static [u8]) -> Option<ClientSubnet> {
    Some(ClientSubnet {
        family: FAMILY_IPV6,
        prefix_bits,
        address,
    })
}

/// Assert one answer: the code, the authority bit, the addresses, and the `SOA` a NODATA answer
/// carries.
fn assert_answer(case: &str, answered: &Answered, expected: &[&str]) {
    assert_eq!(
        answered.code,
        RCODE::NoError,
        "case {case:?}: a query inside the zone is answered without error, got {answered:?}"
    );
    assert!(
        answered.authoritative,
        "case {case:?}: the zone's own name server answers with authority, got {answered:?}"
    );
    let expected: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
    assert_eq!(
        answered.addresses, expected,
        "case {case:?}: expected {expected:?}, got {answered:?}"
    );
    // A group that selects no member answers NODATA, which carries the zone's own `SOA` so a
    // resolver can cache the absence (RFC 2308 § 2.2).
    let soa: Vec<String> = answered
        .authority
        .iter()
        .filter(|(_name, record_type)| *record_type == SOA_TYPE_CODE)
        .map(|(name, _record_type)| name.clone())
        .collect();
    let expected_soa: Vec<String> = if expected.is_empty() {
        vec![ZONE.to_string()]
    } else {
        Vec::new()
    };
    assert_eq!(
        soa, expected_soa,
        "case {case:?}: expected the authority section to hold {expected_soa:?}, got {answered:?}"
    );
}

#[tokio::test]
async fn an_ip_based_group_answers_the_location_whose_block_holds_the_client_subnet() {
    let (engine, hosts) = published_zone().await;
    let plane = name_servers(&engine);
    let host = &hosts[0];
    // (case, the name asked about, the client subnet the query states, the addresses answered)
    let rows: &[(&str, &str, Option<ClientSubnet>, &[&str])] = &[
        (
            "a client subnet equal to a location's own block",
            WITH_DEFAULT,
            ipv4(24, &[100, 64, 10]),
            &["192.0.2.1"],
        ),
        (
            "a client subnet NARROWER than that block, every address of it inside",
            WITH_DEFAULT,
            ipv4(32, &[100, 64, 10, 77]),
            &["192.0.2.1"],
        ),
        (
            "a client subnet WIDER than the block, reaching outside it",
            WITH_DEFAULT,
            ipv4(16, &[100, 64]),
            &["192.0.2.9"],
        ),
        (
            "a client subnet in the other location",
            WITH_DEFAULT,
            ipv4(25, &[198, 51, 100, 128]),
            &["192.0.2.2"],
        ),
        (
            "a client subnet in no location of the collection",
            WITH_DEFAULT,
            ipv4(24, &[203, 0, 113]),
            &["192.0.2.9"],
        ),
        (
            "a query stating no client subnet at all",
            WITH_DEFAULT,
            None,
            &["192.0.2.9"],
        ),
        (
            "an IPv6 client subnet inside the IPv6 location's block",
            WITH_DEFAULT,
            ipv6(48, &[0x20, 0x01, 0x0d, 0xb8, 0x00, 0x01]),
            &["192.0.2.3"],
        ),
        (
            "an IPv6 client subnet outside every block",
            WITH_DEFAULT,
            ipv6(32, &[0x20, 0x01, 0x0d, 0xb9]),
            &["192.0.2.9"],
        ),
        (
            "the covered location, in the group that holds NO default member",
            WITHOUT_DEFAULT,
            ipv4(24, &[100, 64, 10]),
            &["192.0.2.21"],
        ),
        (
            "a subnet in no location, in the group that holds no default member",
            WITHOUT_DEFAULT,
            ipv4(24, &[203, 0, 113]),
            &[],
        ),
        (
            "a subnet wider than the block, in the group that holds no default member",
            WITHOUT_DEFAULT,
            ipv4(16, &[100, 64]),
            &[],
        ),
        (
            "no client subnet at all, in the group that holds no default member",
            WITHOUT_DEFAULT,
            None,
            &[],
        ),
    ];
    for (case, name, subnet, expected) in rows {
        let answered = asked(&plane, case, host, name, *subnet, &Querier::nowhere());
        assert_answer(case, &answered, expected);
    }
}

/// The record data `TestDNSAnswer` reports for `name` asked from the client subnet
/// `address`/`mask`.
async fn checked(
    router: &MultiServiceRouter,
    zone_id: &str,
    name: &str,
    address: &str,
    mask: &str,
) -> (Reply, Vec<String>) {
    let reply = call(
        router,
        "GET",
        &format!(
            "/2013-04-01/testdnsanswer?hostedzoneid={zone_id}&recordname={name}&recordtype=A\
             &edns0clientsubnetip={address}&edns0clientsubnetmask={mask}"
        ),
        "",
    )
    .await;
    let data = reply
        .all("RecordData/RecordDataEntry")
        .into_iter()
        .map(str::to_string)
        .collect();
    (reply, data)
}

#[tokio::test]
async fn the_checking_tool_reports_the_same_ip_based_answer_as_the_name_servers() {
    // The rule is ONE reading: `TestDNSAnswer` simulates "a request from a specific DNS
    // resolver" on behalf of "a client in the applicable location", so the checking tool and
    // the zone's own name servers cannot disagree about which member answers. The rows span
    // the same containment cases over the same groups.
    let (router, _engine) = served();
    // The suite's own zone, created through this router so the checking tool reads the same
    // store the rows above were published into.
    let collection = create_collection(&router, "ip-based-checked").await;
    for (location, block) in LOCATIONS {
        let applied =
            change_collection(&router, &collection, None, &change(location, PUT, &[block])).await;
        assert_eq!(
            applied.status, 200,
            "putting {block} into {location}: expected 200, got {} with body {}",
            applied.status, applied.body
        );
    }
    let created = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(ZONE, "ip-based-checked", ""),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "creating {ZONE}: expected 201, got {} with body {}",
        created.status, created.body
    );
    let zone_id = created
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", created.body))
        .trim_start_matches("/hostedzone/")
        .to_string();
    let changes: String = MEMBERS
        .iter()
        .map(|(location, address)| {
            format!(
                "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{}</Name><Type>A</Type>\
                 <SetIdentifier>{}</SetIdentifier><CidrRoutingConfig>\
                 <CollectionId>{}</CollectionId><LocationName>{}</LocationName>\
                 </CidrRoutingConfig><TTL>{TTL}</TTL><ResourceRecords>\
                 <ResourceRecord><Value>{address}</Value></ResourceRecord></ResourceRecords>\
                 </ResourceRecordSet></Change>",
                escape_xml(WITH_DEFAULT),
                escape_xml(&format!("at-{}", location.replace('*', "default"))),
                escape_xml(&collection),
                escape_xml(location)
            )
        })
        .collect();
    let written = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&changes, None),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "publishing the IP-based group: expected 200, got {} with body {}",
        written.status, written.body
    );

    // (case, the client subnet address, the mask, the record data reported)
    let rows: &[(&str, &str, &str, &[&str])] = &[
        (
            "a client subnet equal to a location's own block",
            "100.64.10.0",
            "24",
            &["192.0.2.1"],
        ),
        (
            "a client subnet narrower than that block",
            "100.64.10.77",
            "32",
            &["192.0.2.1"],
        ),
        (
            "a client subnet wider than that block",
            "100.64.0.0",
            "16",
            &["192.0.2.9"],
        ),
        (
            "a client subnet in the other location",
            "198.51.100.128",
            "25",
            &["192.0.2.2"],
        ),
        (
            "a client subnet in no location",
            "203.0.113.0",
            "24",
            &["192.0.2.9"],
        ),
        (
            "an IPv6 client subnet inside the IPv6 location's block",
            "2001:db8:1::",
            "48",
            &["192.0.2.3"],
        ),
    ];
    for (case, address, mask, expected) in rows {
        let (reply, data) = checked(&router, &zone_id, WITH_DEFAULT, address, mask).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from TestDNSAnswer, got {} with body {}",
            reply.status, reply.body
        );
        let expected: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            data, expected,
            "case {case:?}: expected the checking tool to report {expected:?}, got {data:?} with \
             body {}",
            reply.body
        );
    }
}
