// SPDX-License-Identifier: CC0-1.0

//! What the ACCOUNT-WIDE listing and a zone's OWN read say about the same hosted zone.
//!
//! RULE: `ListHostedZones` reports one `HostedZone` entry per zone of the account and
//! `GetHostedZone` reports one zone's `HostedZone`, and both are projections of the SAME
//! stored zone — so on every member the two projections share they agree, whatever the zone
//! holds: its id, its name, the caller reference it was created with, the private flag and
//! comment of its `Config`, and the `ResourceRecordSetCount` of the record sets it holds right
//! now.
//!
//! The rows span what the rule generalises over: a public zone holding an added record beside
//! public zones holding only the records Route 53 created for them, private zones (one VPC,
//! another Region, a name with more labels), and zones differing in how many record sets they
//! hold — so the count is read off the zone rather than assumed.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client
//! sees.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, change_batch_body, create_zone_body, escape_xml, router};

/// One zone of the table: how it is created, whether it is private, and how many record sets
/// are ADDED to it after the create.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The comment every row carries, so a `Config` the two projections both report carries
    /// the same two members on every row.
    comment: &'static str,
    /// The `VPC` block a private zone is created with, and `""` for a public zone.
    vpc: &'static str,
    /// The names of the `A` record sets added to the zone after it is created.
    added: &'static [&'static str],
}

/// The zones the table spans.
fn zone_rows() -> [ZoneRow; 5] {
    [
        ZoneRow {
            case: "a public zone holding one added record",
            name: "parity-public.example.com",
            comment: "the public zone with a record",
            vpc: "",
            added: &["one.parity-public.example.com"],
        },
        ZoneRow {
            case: "a public zone holding several added records",
            name: "parity-busy.example.com",
            comment: "the public zone with several records",
            vpc: "",
            added: &[
                "one.parity-busy.example.com",
                "two.parity-busy.example.com",
                "three.parity-busy.example.com",
            ],
        },
        ZoneRow {
            case: "a public zone holding only the records Route 53 created for it",
            name: "parity-bare.example.com",
            comment: "the untouched public zone",
            vpc: "",
            added: &[],
        },
        ZoneRow {
            case: "a private zone with one VPC",
            name: "parity-private.example.com",
            comment: "the private zone",
            vpc: "<VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>",
            added: &["inside.parity-private.example.com"],
        },
        ZoneRow {
            case: "a private zone in another Region, named with more labels",
            name: "zone.sub.parity-private.example.co.uk",
            comment: "the other private zone",
            vpc: "<VPC><VPCRegion>eu-west-1</VPCRegion><VPCId>vpc-9f8e7d6c</VPCId></VPC>",
            added: &[],
        },
    ]
}

/// The members the two projections SHARE, read off one reply: the zone's identity and the
/// members of its `Config` both of them report.
#[derive(Debug, PartialEq, Eq)]
struct Shared {
    id: Option<String>,
    name: Option<String>,
    caller_reference: Option<String>,
    private_zone: Option<String>,
    comment: Option<String>,
    record_set_count: Option<String>,
}

/// The TTL every added record set is held for.
const TTL: i64 = 60;

/// Create one row's zone and add its record sets; answer the zone's bare id.
async fn publish(router: &MultiServiceRouter, row: &ZoneRow, reference: &str) -> String {
    let created = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(
            row.name,
            reference,
            &format!(
                "<HostedZoneConfig><Comment>{}</Comment>{}</HostedZoneConfig>{}",
                escape_xml(row.comment),
                if row.vpc.is_empty() {
                    ""
                } else {
                    "<PrivateZone>true</PrivateZone>"
                },
                row.vpc
            ),
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
        row.case, created.status, created.body
    );
    let zone_id = created
        .first("HostedZone/Id")
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the create must answer the zone's Id; body {}",
                row.case, created.body
            )
        })
        .trim_start_matches("/hostedzone/")
        .to_string();
    if row.added.is_empty() {
        return zone_id;
    }
    let changes: String = row
        .added
        .iter()
        .enumerate()
        .map(|(index, name)| {
            format!(
                "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{}</Name><Type>A</Type>\
                 <TTL>{TTL}</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.{}</Value>\
                 </ResourceRecord></ResourceRecords></ResourceRecordSet></Change>",
                escape_xml(name),
                index + 1
            )
        })
        .collect();
    let written = call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&changes, None),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case {:?}: adding the record sets: expected 200, got {} with body {}",
        row.case, written.status, written.body
    );
    zone_id
}

#[tokio::test]
async fn a_listed_hosted_zone_agrees_with_its_own_read_on_every_shared_member() {
    let router = router();
    let rows = zone_rows();
    let mut zone_ids = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        zone_ids.push(publish(&router, row, &format!("parity-{index}")).await);
    }

    let listed = call(&router, "GET", "/2013-04-01/hostedzone", "").await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListHostedZones, got {} with body {}",
        listed.status, listed.body
    );
    // Every row of the listing, member by member. Each zone of this suite carries a comment,
    // so the per-member lists stand one entry per zone and align with the ids.
    let ids = listed.all("HostedZone/Id");
    let names = listed.all("HostedZone/Name");
    let references = listed.all("HostedZone/CallerReference");
    let private_flags = listed.all("Config/PrivateZone");
    let comments = listed.all("Config/Comment");
    let counts = listed.all("HostedZone/ResourceRecordSetCount");
    for (member, length) in [
        ("Name", names.len()),
        ("CallerReference", references.len()),
        ("Config/PrivateZone", private_flags.len()),
        ("Config/Comment", comments.len()),
        ("ResourceRecordSetCount", counts.len()),
    ] {
        assert_eq!(
            length,
            ids.len(),
            "the listing must report {member} once per zone ({} zones), got {length}; body {}",
            ids.len(),
            listed.body
        );
    }
    assert_eq!(
        ids.len(),
        rows.len(),
        "the listing must report every zone of the account; body {}",
        listed.body
    );

    for (row, zone_id) in rows.iter().zip(&zone_ids) {
        let at = ids
            .iter()
            .position(|listed_id| listed_id.trim_start_matches("/hostedzone/") == zone_id)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the listing must carry the zone {zone_id}; body {}",
                    row.case, listed.body
                )
            });
        let entry = Shared {
            id: Some(ids[at].to_string()),
            name: Some(names[at].to_string()),
            caller_reference: Some(references[at].to_string()),
            private_zone: Some(private_flags[at].to_string()),
            comment: Some(comments[at].to_string()),
            record_set_count: Some(counts[at].to_string()),
        };

        let read = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzone/{zone_id}"),
            "",
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        let got = Shared {
            id: read.first("HostedZone/Id").map(str::to_string),
            name: read.first("HostedZone/Name").map(str::to_string),
            caller_reference: read.first("HostedZone/CallerReference").map(str::to_string),
            private_zone: read.first("Config/PrivateZone").map(str::to_string),
            comment: read.first("Config/Comment").map(str::to_string),
            record_set_count: read
                .first("HostedZone/ResourceRecordSetCount")
                .map(str::to_string),
        };
        assert_eq!(
            entry, got,
            "case {:?}: the listing entry and the zone's own read must agree on every member \
             they share, got the entry {entry:?} against the read {got:?}; listing body {} and \
             read body {}",
            row.case, listed.body, read.body
        );
        // The count is the zone's OWN: the records Route 53 created for it plus the ones this
        // row added, so a row that added none reports fewer than one that added several.
        let expected_count = 2 + row.added.len();
        assert_eq!(
            got.record_set_count.as_deref(),
            Some(expected_count.to_string().as_str()),
            "case {:?}: expected the zone's own record-set count {expected_count}, got {:?}; \
             body {}",
            row.case,
            got.record_set_count,
            read.body
        );
    }
}
