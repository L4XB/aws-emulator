// SPDX-License-Identifier: CC0-1.0

//! What a change batch may WRITE into a routing group and into a record's data, over three
//! rules this service holds every batch to.
//!
//! 1. A field a record type's syntax writes in HEXADECIMAL spells octets, so a value whose
//!    hexadecimal field is not hexadecimal — a digit outside the alphabet, or a count of
//!    digits leaving an octet half written — is refused `InvalidChangeBatch` (HTTP 400) and
//!    nothing is published; the same record with hexadecimal data is published and read back
//!    byte for byte. The type the service publishes this fault for is `TLSA`, whose fourth
//!    field is "the certificate association data to be matched".
//! 2. At most 30 GEOPROXIMITY record sets share one name and type ("Maximum number of
//!    geoproximity records that you can create for the same name and type: 30"): the thirtieth
//!    is accepted, a thirty-first — added later or carried in the same batch — is refused and
//!    nothing is written, and freeing a slot admits it.
//! 3. Every IP-based record set at one name and type maps the address space through ONE CIDR
//!    collection, so a sibling naming a second collection is refused and not written while the
//!    same sibling on the first collection is served.
//!
//! The rows span what each rule generalises over rather than one recorded case: for the
//! hexadecimal rule the digit count, the alphabet's case, grouped digits and each way a field
//! can fail to spell octets, on a value the suite also serves; for the group bounds the side
//! of the boundary, whether the batch carries the members together or one at a time, and
//! whether a freed slot admits the refused member.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! record-set suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client
//! sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::ops::change_resource_record_sets::MAX_GEO_PROXIMITY_RECORDS_PER_GROUP;
use service_common::authoritative_dns::{Querier, DNS_PORT};
use simple_dns::{Name, Packet, Question, QCLASS, QTYPE, TYPE};

use crate::cidr_collection_blocks::{change, change_collection, create_collection, PUT};
use crate::hosted_zone_records::{
    call, change_batch_body, create_zone_body, create_zone_ok, escape_xml, router, Reply,
};
use crate::origin_routed_answers::{name_servers, served};

/// The type code a `TLSA` record travels under (RFC 6698 § 7.1), which is also the code a
/// question about it names, the message layer carrying no record form of the type.
const TLSA_TYPE_CODE: u16 = 52;

/// The wire error code of a refused change batch, the shape name the model declares.
const INVALID_CHANGE_BATCH: &str = "InvalidChangeBatch";

/// The TTL every record set below is held for.
const TTL: i64 = 300;

/// Submit one change batch of already-rendered `<Change>` elements against `zone_id`.
async fn submit(router: &MultiServiceRouter, zone_id: &str, changes: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(changes, None),
    )
    .await
}

/// A `<Change>` carrying one record set of a routing group: the name, its identifier, the
/// routing element and one value.
fn routed_change(
    action: &str,
    name: &str,
    identifier: &str,
    routing: &str,
    value: &str,
) -> String {
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{}</Name><Type>A</Type>\
         <SetIdentifier>{}</SetIdentifier>{routing}<TTL>{TTL}</TTL><ResourceRecords>\
         <ResourceRecord><Value>{value}</Value></ResourceRecord></ResourceRecords>\
         </ResourceRecordSet></Change>",
        escape_xml(name),
        escape_xml(identifier)
    )
}

/// Every record data value the zone holds at `name` and `rr_type`, as
/// `ListResourceRecordSets` reports it.
async fn served_values(
    router: &MultiServiceRouter,
    zone_id: &str,
    name: &str,
    rr_type: &str,
) -> Vec<String> {
    let listed = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset?name={name}&type={rr_type}&maxitems=1"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListResourceRecordSets, got {} with body {}",
        listed.status, listed.body
    );
    // The listing starts AT the asked-for name and type and this page carries one record set,
    // so the values it reports are that record set's — and none at all when the zone holds no
    // record set at that name, where the page opens at whatever name follows it.
    let names = listed.all("ResourceRecordSet/Name");
    if names.first().map(|first| first.trim_end_matches('.')) != Some(name.trim_end_matches('.')) {
        return Vec::new();
    }
    listed
        .all("ResourceRecord/Value")
        .into_iter()
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// 1. A hexadecimal field of a record's data spells octets
// ---------------------------------------------------------------------------

/// RULE: a record type whose syntax writes one field in hexadecimal is refused when that field
/// does not spell octets, and served when it does.
///
/// The rows span the digit count (a SHA-1 and a SHA-256 digest, and one octet), the alphabet's
/// case, digits laid out in groups, and each way a field fails to spell octets: a digit outside
/// the alphabet, a letter past `f`, a count that leaves an octet half written, and a field that
/// is only a separator.
#[tokio::test]
async fn a_hexadecimal_record_field_is_refused_unless_it_spells_octets() {
    let router = router();
    let zone_id = create_zone_ok(&router, "hexfields.example.com", "hex-fields").await;
    // (case, the TLSA record data, whether the data spells octets)
    let rows: &[(&str, &str, bool)] = &[
        (
            "a SHA-256 association digest",
            "3 1 1 D4B7D520E7BB5F0F67674A0CCEB1E3E0614B93C4F9E99B8383F6A1E4469DA50A",
            true,
        ),
        (
            "the same digest in lower case",
            "3 1 1 d4b7d520e7bb5f0f67674a0cceb1e3e0614b93c4f9e99b8383f6a1e4469da50a",
            true,
        ),
        (
            "a SHA-1 association digest, half as many digits",
            "3 0 1 2BB183AF5F22588179A53B0A98631FAD1A292118",
            true,
        ),
        ("one octet of association data", "2 0 0 AB", true),
        (
            "digits laid out in groups, which spell one string of octets together",
            "3 1 1 D4B7D520 E7BB5F0F 67674A0C CEB1E3E0",
            true,
        ),
        (
            "a digit outside the hexadecimal alphabet",
            "3 1 1 zz0102030405060708090a0b0c0d0e0f",
            false,
        ),
        (
            "a letter past the alphabet's last",
            "3 1 1 D4B7D520E7BB5F0F67674A0CCEB1E3E0614B93C4F9E99B8383F6A1E4469DA5GG",
            false,
        ),
        (
            "a count of digits that leaves an octet half written",
            "3 1 1 ABC",
            false,
        ),
        ("a field that is only a separator", "3 1 1 --", false),
    ];
    for (index, (case, value, spells_octets)) in rows.iter().enumerate() {
        let name = format!("_443._tcp.row{index}.hexfields.example.com");
        let changes = format!(
            "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{}</Name><Type>TLSA</Type>\
             <TTL>{TTL}</TTL><ResourceRecords><ResourceRecord><Value>{}</Value></ResourceRecord>\
             </ResourceRecords></ResourceRecordSet></Change>",
            escape_xml(&name),
            escape_xml(value)
        );
        let reply = submit(&router, &zone_id, &changes).await;
        let served = served_values(&router, &zone_id, &name, "TLSA").await;
        if *spells_octets {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected 200 for data that spells octets, got {} with body {}",
                reply.status, reply.body
            );
            // Served BYTE FOR BYTE: the value read back is the value the change carried.
            assert_eq!(
                served,
                vec![(*value).to_string()],
                "case {case:?}: expected the published record to carry {value:?}, got {served:?}"
            );
            continue;
        }
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected 400 for data that spells no octets, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            INVALID_CHANGE_BATCH,
            "case {case:?}: expected {INVALID_CHANGE_BATCH}, got {} with body {}",
            reply.error_code(),
            reply.body
        );
        // The refusal names the fault the field broke and the data it was encountered with:
        // the digits of the field, which is what the caller has to put right.
        let digits: String = value.split_whitespace().skip(3).collect();
        let expected = format!(
            "[Invalid Resource Record: 'FATAL problem: TLSAInvalidValue (Invalid value for field \
             \"Certificate Association Data\") encountered with 'Invalid hex string found: \
             {digits}'']"
        );
        assert_eq!(
            reply.first("Error/Message"),
            Some(expected.as_str()),
            "case {case:?}: expected the refusal {expected:?}, got {:?} with body {}",
            reply.first("Error/Message"),
            reply.body
        );
        // And NOTHING was published: the name answers as a name the zone holds nothing at.
        assert!(
            served.is_empty(),
            "case {case:?}: a refused change publishes nothing, got {served:?}"
        );
    }
}

/// RULE (the other half of the hexadecimal rule): a record set the service ACCEPTED is served
/// by the zone's own name servers, carrying the octets its data spells — so a published record
/// and the answer a resolver reads are the same record.
#[tokio::test]
async fn a_published_hexadecimal_record_is_served_by_the_zones_name_servers() {
    let (router, engine) = served();
    let created: Reply = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body("servedhex.example.com", "served-hex", ""),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "creating the zone: expected 201, got {} with body {}",
        created.status, created.body
    );
    let zone_id = created
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", created.body))
        .trim_start_matches("/hostedzone/")
        .to_string();
    let host = created
        .all("DelegationSet/NameServers/NameServer")
        .first()
        .unwrap_or_else(|| panic!("the create must publish name servers; body {}", created.body))
        .to_string();
    let name = "_443._tcp.servedhex.example.com";
    // (case, the record data, the octets its data spells: the three fixed fields and the digits)
    let rows: &[(&str, &str, &[u8])] = &[(
        "a SHA-256 association digest",
        "3 1 1 D4B7D520E7BB5F0F67674A0CCEB1E3E0614B93C4F9E99B8383F6A1E4469DA50A",
        &[
            3, 1, 1, 0xD4, 0xB7, 0xD5, 0x20, 0xE7, 0xBB, 0x5F, 0x0F, 0x67, 0x67, 0x4A, 0x0C,
            0xCE, 0xB1, 0xE3, 0xE0, 0x61, 0x4B, 0x93, 0xC4, 0xF9, 0xE9, 0x9B, 0x83, 0x83, 0xF6,
            0xA1, 0xE4, 0x46, 0x9D, 0xA5, 0x0A,
        ],
    )];
    for (case, value, octets) in rows {
        let changes = format!(
            "<Change><Action>UPSERT</Action><ResourceRecordSet><Name>{}</Name><Type>TLSA</Type>\
             <TTL>{TTL}</TTL><ResourceRecords><ResourceRecord><Value>{}</Value></ResourceRecord>\
             </ResourceRecords></ResourceRecordSet></Change>",
            escape_xml(name),
            escape_xml(value)
        );
        let written = submit(&router, &zone_id, &changes).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: publishing the record: expected 200, got {} with body {}",
            written.status, written.body
        );
        let plane = name_servers(&engine);
        let address = *plane
            .name_server_addresses(&host)
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: {host:?} must resolve to an address"));
        let mut packet = Packet::new_query(0x5e3f);
        packet.questions.push(Question::new(
            Name::new(name).expect("a test name"),
            QTYPE::TYPE(TYPE::Unknown(TLSA_TYPE_CODE)),
            QCLASS::CLASS(simple_dns::CLASS::IN),
            false,
        ));
        let query = packet.build_bytes_vec().expect("the query encodes");
        let reply = plane
            .reply(address, DNS_PORT, &query, &Querier::nowhere())
            .unwrap_or_else(|| {
                panic!("case {case:?}: the server at {address} must answer the query for {name:?}")
            });
        // The reply is read off its OCTETS: the message crate this suite frames queries with
        // models no `QTYPE` for this type, so a resolver that asks about it reads the header
        // and the records itself (RFC 1035 § 4.1.1).
        let header = reply.get(..12).unwrap_or_else(|| {
            panic!("case {case:?}: the reply must carry a header, got {reply:?}")
        });
        assert_eq!(
            header[3] & 0x0F,
            0,
            "case {case:?}: expected NOERROR, got the header {header:?}"
        );
        assert_ne!(
            header[2] & 0x04,
            0,
            "case {case:?}: the zone's own name server answers with authority, got the header \
             {header:?}"
        );
        assert_eq!(
            u16::from_be_bytes([header[6], header[7]]),
            1,
            "case {case:?}: expected one answer record, got the header {header:?}"
        );
        // The record travels under its type's own code, and carries the octets its data
        // spells — both asserted on the octets that travelled rather than read back through
        // the reading that wrote them.
        let mut answered = TLSA_TYPE_CODE.to_be_bytes().to_vec();
        // The class, the TTL and the length of the data stand between the type and the data
        // itself (RFC 1035 § 4.1.3).
        answered.extend_from_slice(&1u16.to_be_bytes());
        answered.extend_from_slice(&u32::try_from(TTL).expect("a positive TTL").to_be_bytes());
        answered.extend_from_slice(
            &u16::try_from(octets.len())
                .expect("short record data")
                .to_be_bytes(),
        );
        answered.extend_from_slice(octets);
        assert!(
            reply
                .windows(answered.len())
                .any(|window| window == answered),
            "case {case:?}: the answer must carry {value:?} under its own type code as \
             {answered:?}, got {reply:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. At most thirty geoproximity record sets share one name and type
// ---------------------------------------------------------------------------
/// The geoproximity cap this suite is about, named by the handler's own constant so the test
/// and the rule it drives cannot drift apart.
const GEO_PROXIMITY_CAP: usize = MAX_GEO_PROXIMITY_RECORDS_PER_GROUP;

/// A `<GeoProximityLocation>` naming coordinates, which is the form that gives each member of a
/// large group a place of its own: one degree of latitude apart, so no two members route from
/// the same place.
fn place(index: usize) -> String {
    #[allow(clippy::cast_precision_loss)]
    let latitude = -80.0 + index as f64;
    format!(
        "<GeoProximityLocation><Coordinates><Latitude>{latitude:.2}</Latitude>\
         <Longitude>10.00</Longitude></Coordinates></GeoProximityLocation>"
    )
}

/// How many record sets the zone holds at `name` and type `A`.
async fn members_at(router: &MultiServiceRouter, zone_id: &str, name: &str) -> usize {
    let listed = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset?name={name}&type=A"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListResourceRecordSets, got {} with body {}",
        listed.status, listed.body
    );
    listed
        .all("ResourceRecordSet/Name")
        .into_iter()
        .filter(|listed| listed.trim_end_matches('.') == name.trim_end_matches('.'))
        .count()
}

#[tokio::test]
async fn a_geoproximity_group_holds_at_most_the_documented_number_of_members() {
    // The rule: the documented cap is on the geoproximity record sets sharing one name and
    // type. The cases span both sides of that boundary and both ways a batch can cross it —
    // one change at a time and the whole group in one batch — plus the slot a delete frees.
    let router = router();
    let zone_id = create_zone_ok(&router, "proximity.example.com", "proximity-cap").await;
    let name = "span.proximity.example.com";

    // The cap itself, written one member at a time: every one of them is accepted.
    for index in 0..GEO_PROXIMITY_CAP {
        let change = routed_change(
            "CREATE",
            name,
            &format!("place-{index}"),
            &place(index),
            "192.0.2.1",
        );
        let reply = submit(&router, &zone_id, &change).await;
        assert_eq!(
            reply.status, 200,
            "member {index} of {GEO_PROXIMITY_CAP}: expected 200, got {} with body {}",
            reply.status, reply.body
        );
    }
    assert_eq!(
        members_at(&router, &zone_id, name).await,
        GEO_PROXIMITY_CAP,
        "the zone must hold the whole group the cap admits"
    );

    // One more, added later: refused, and nothing written.
    let over = submit(
        &router,
        &zone_id,
        &routed_change(
            "CREATE",
            name,
            "place-one-too-many",
            &place(GEO_PROXIMITY_CAP),
            "192.0.2.2",
        ),
    )
    .await;
    assert_eq!(
        over.status, 400,
        "a member past the cap is refused, got {} with body {}",
        over.status, over.body
    );
    assert_eq!(
        over.error_code(),
        INVALID_CHANGE_BATCH,
        "expected {INVALID_CHANGE_BATCH}, got {} with body {}",
        over.error_code(),
        over.body
    );
    let expected = format!(
        "[Exceeded limit on number of geo-proximity RRSets for {name}., type A in this zone.]"
    );
    assert_eq!(
        over.first("Error/Message"),
        Some(expected.as_str()),
        "expected the refusal {expected:?}, got {:?} with body {}",
        over.first("Error/Message"),
        over.body
    );
    assert_eq!(
        members_at(&router, &zone_id, name).await,
        GEO_PROXIMITY_CAP,
        "a refused change writes nothing"
    );

    // Freeing a slot admits exactly that member.
    let freed = submit(
        &router,
        &zone_id,
        &routed_change("DELETE", name, "place-0", &place(0), "192.0.2.1"),
    )
    .await;
    assert_eq!(
        freed.status, 200,
        "deleting one member of the group: expected 200, got {} with body {}",
        freed.status, freed.body
    );
    let admitted = submit(
        &router,
        &zone_id,
        &routed_change(
            "CREATE",
            name,
            "place-one-too-many",
            &place(GEO_PROXIMITY_CAP),
            "192.0.2.2",
        ),
    )
    .await;
    assert_eq!(
        admitted.status, 200,
        "a freed slot admits the refused member, got {} with body {}",
        admitted.status, admitted.body
    );

    // And the whole group plus one, carried in ONE batch against a fresh name: refused, with
    // nothing of the batch written.
    let together = "together.proximity.example.com";
    let changes: String = (0..=GEO_PROXIMITY_CAP)
        .map(|index| {
            routed_change(
                "CREATE",
                together,
                &format!("place-{index}"),
                &place(index),
                "192.0.2.3",
            )
        })
        .collect();
    let batched = submit(&router, &zone_id, &changes).await;
    assert_eq!(
        batched.status, 400,
        "a batch carrying one member too many is refused, got {} with body {}",
        batched.status, batched.body
    );
    assert_eq!(
        members_at(&router, &zone_id, together).await,
        0,
        "a refused batch writes none of its changes"
    );

    // The same batch one member short is served, so it is the BOUNDARY that refuses it.
    let within: String = (0..GEO_PROXIMITY_CAP)
        .map(|index| {
            routed_change(
                "CREATE",
                together,
                &format!("place-{index}"),
                &place(index),
                "192.0.2.3",
            )
        })
        .collect();
    let served = submit(&router, &zone_id, &within).await;
    assert_eq!(
        served.status, 200,
        "a batch filling the group to the cap is served, got {} with body {}",
        served.status, served.body
    );
    assert_eq!(
        members_at(&router, &zone_id, together).await,
        GEO_PROXIMITY_CAP,
        "the served batch wrote the whole group"
    );
}

// ---------------------------------------------------------------------------
// 3. One name and type map the address space through one CIDR collection
// ---------------------------------------------------------------------------

/// A `<CidrRoutingConfig>` naming one location of one collection.
fn cidr_routing(collection: &str, location: &str) -> String {
    format!(
        "<CidrRoutingConfig><CollectionId>{}</CollectionId><LocationName>{}</LocationName>\
         </CidrRoutingConfig>",
        escape_xml(collection),
        escape_xml(location)
    )
}

#[tokio::test]
async fn ip_based_siblings_must_reference_one_cidr_collection() {
    // The rule: every IP-based record set at one name and type references the same CIDR
    // collection. The cases span the sibling naming a second collection (refused, nothing
    // written), the same sibling on the first collection (served), the DEFAULT member on a
    // second collection (refused on the same rule), and a batch that moves the whole group to
    // the second collection at once (served, because the state it leaves names one).
    let router = router();
    let zone_id = create_zone_ok(&router, "ipbased.example.com", "ipbased-collections").await;
    let first = create_collection(&router, "first-collection").await;
    let second = create_collection(&router, "second-collection").await;
    for (collection, location, block) in [
        (&first, "east", "100.64.10.0/24"),
        (&first, "west", "198.51.100.0/24"),
        (&second, "east", "203.0.113.0/24"),
    ] {
        let applied = change_collection(
            &router,
            collection,
            None,
            &change(location, PUT, &[block]),
        )
        .await;
        assert_eq!(
            applied.status, 200,
            "putting {block} into {location}: expected 200, got {} with body {}",
            applied.status, applied.body
        );
    }
    let name = "span.ipbased.example.com";
    let created = submit(
        &router,
        &zone_id,
        &routed_change(
            "CREATE",
            name,
            "east",
            &cidr_routing(&first, "east"),
            "192.0.2.1",
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the first IP-based member: expected 200, got {} with body {}",
        created.status, created.body
    );

    // (case, the location the sibling names in the SECOND collection)
    let rows: &[(&str, &str)] = &[
        ("a sibling naming a second collection", "east"),
        ("the default member on a second collection", "*"),
    ];
    for (case, location) in rows {
        let identifier = format!("second-{}", location.replace('*', "default"));
        let reply = submit(
            &router,
            &zone_id,
            &routed_change(
                "CREATE",
                name,
                &identifier,
                &cidr_routing(&second, location),
                "192.0.2.2",
            ),
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected 400, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            INVALID_CHANGE_BATCH,
            "case {case:?}: expected {INVALID_CHANGE_BATCH}, got {} with body {}",
            reply.error_code(),
            reply.body
        );
        let expected = format!(
            "[RRSet with DNS name {name}., type A, SetIdentifier {identifier}, and routing to \
             CidrCollectionId={second} CidrLocationId={location} cannot be created because a CIDR \
             RRSet with the same name and type already exists with a different CidrCollectionId.]"
        );
        assert_eq!(
            reply.first("Error/Message"),
            Some(expected.as_str()),
            "case {case:?}: expected the refusal {expected:?}, got {:?} with body {}",
            reply.first("Error/Message"),
            reply.body
        );
        assert_eq!(
            members_at(&router, &zone_id, name).await,
            1,
            "case {case:?}: a refused change writes nothing"
        );
    }

    // The same sibling on the FIRST collection is served.
    let sibling = submit(
        &router,
        &zone_id,
        &routed_change(
            "CREATE",
            name,
            "west",
            &cidr_routing(&first, "west"),
            "192.0.2.3",
        ),
    )
    .await;
    assert_eq!(
        sibling.status, 200,
        "a sibling on the group's own collection: expected 200, got {} with body {}",
        sibling.status, sibling.body
    );
    assert_eq!(
        members_at(&router, &zone_id, name).await,
        2,
        "the served sibling joined the group"
    );

    // And a batch that moves the WHOLE group to the second collection at once is served: the
    // state it leaves names one collection.
    let moved = format!(
        "{}{}{}",
        routed_change(
            "DELETE",
            name,
            "west",
            &cidr_routing(&first, "west"),
            "192.0.2.3"
        ),
        routed_change(
            "UPSERT",
            name,
            "east",
            &cidr_routing(&second, "east"),
            "192.0.2.1"
        ),
        routed_change(
            "CREATE",
            name,
            "moved",
            &cidr_routing(&second, "east"),
            "192.0.2.4"
        ),
    );
    let reply = submit(&router, &zone_id, &moved).await;
    assert_eq!(
        reply.status, 200,
        "moving the whole group to one other collection: expected 200, got {} with body {}",
        reply.status, reply.body
    );
}
