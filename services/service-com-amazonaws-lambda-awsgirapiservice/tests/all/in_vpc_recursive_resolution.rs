// SPDX-License-Identifier: CC0-1.0

//! What the Amazon-provided resolver of a VPC answers a query it has to RECURSE for, observed the
//! only way one can be: from inside the VPC, by a handler that frames the DNS message itself.
//!
//! RULE (the recursion): a name NO zone reaching the VPC holds is one that resolver recurses for,
//! so a name a PUBLIC hosted zone of the account is delegated is answered out of that zone's own
//! records — `NOERROR` with what it holds, the answer NOT authoritative because the authority for
//! the name is the zone's — a name that zone holds nothing at is answered as the name that does not
//! exist the zone says it is, a host naming one of this emulator's own SERVICE ENDPOINTS is
//! answered with the address that endpoint is served at, and only a name under a zone nothing of
//! this account publishes is left as a query this resolver could not answer.
//!
//! RULE (recursion is all it serves): that resolver serves its VPC's clients' RECURSIVE queries, so
//! a query asking for NO recursion is one it will not perform: it is answered with the response
//! code for a refused query, carrying no record in any section, whatever the name asked about and
//! whichever zone holds it.
//!
//! RULE (the question section): every reply echoes the question VERBATIM — the name and the type
//! as the client wrote them — on every one of those paths, which is what lets a client match a
//! reply to the query it sent.
//!
//! The rows differ along what the rules generalise over: the record type asked for, whether the
//! name stands at an alias, whether the account's zone holds the name, whether any zone of the
//! account covers it, whether this emulator serves the host itself, the transport carrying the
//! query (a datagram, a connection on the DNS port), and whether the query asks for recursion at
//! all.
//!
//! Three crates have to agree: Amazon EC2 owns the VPC and the interface Lambda attaches the
//! function through, Route 53 owns the public hosted zone and its records, and Lambda runs the
//! handler whose query reaches the resolver — with Route 53 Resolver mounted beside them because it
//! OWNS the in-VPC DNS data plane. Every VPC, subnet, group, zone and record set below was minted
//! by the service that owns it, through that service's own API.
//!
//! The probe handler, the emulator and the network are the ones the sibling in-VPC suite builds
//! ([`crate::private_zone_in_vpc_resolution`]), so one handler and one harness serve both.
//!
//! This test RUNS a handler, so it takes the one invocation stream the suites that run handlers
//! share ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use serde_json::{json, Value};

use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::private_zone_in_vpc_resolution::{
    create_probe_function, emulator, network, probed, query, record_change, Emulator,
    RCODE_NOERROR, RCODE_NXDOMAIN, RCODE_SERVFAIL, TYPE_A, TYPE_CNAME,
};

/// The response code for a query the server WILL NOT PERFORM, as RFC 1035 §4.1.1 numbers one.
const RCODE_REFUSED: u64 = 5;

/// The PUBLIC hosted zone the account publishes, and the names it holds: one standing at an
/// address, one standing at an alias of that name, and one the zone holds nothing at.
const ZONE: &str = "orders-inventory.com";
const HELD_NAME: &str = "api.orders-inventory.com";
const ALIAS_NAME: &str = "shop.orders-inventory.com";
const ABSENT_NAME: &str = "nothing.orders-inventory.com";

/// A name under a zone NOTHING of this account publishes — one a recursion out on the network
/// would have followed to somebody else's name servers, which nothing in this process can read.
const UNPUBLISHED_NAME: &str = "broker.nowhere-published.com";

/// The host an AWS SDK resolves for a service's own ENDPOINT, in the form AWS names one
/// (`<prefix>.<region>.<zone>`) — a name this emulator itself serves, so the resolver answers it
/// with the address it is served at.
const SERVICE_ENDPOINT_NAME: &str = "lambda.us-east-1.amazonaws.com";

/// The address this emulator serves its whole surface at, which is the machine's own loopback
/// address: the address a client inside the VPC really reaches an endpoint of it at.
const SERVED_ADDRESS: &str = "127.0.0.1";

/// The address the zone's own record set holds, from the block RFC 5737 §3 reserves for
/// documentation (TEST-NET-3), so nothing routable is published here.
const HELD_ADDRESS: &str = "203.0.113.9";

/// One row: the question asked, how it is asked, and the answer the resolver must come back with.
struct Row {
    case: &'static str,
    /// `"udp"` for a query carried as a datagram, `"tcp"` for one carried on a connection.
    transport: &'static str,
    /// Whether the query asks for RECURSION — the one bit that decides whether this resolver
    /// serves it at all.
    recursion: bool,
    name: &'static str,
    qtype: u16,
    rcode: u64,
    /// The records of the answer section, as `(type, value)`.
    records: Vec<(u16, String)>,
}

fn rows() -> Vec<Row> {
    let held = vec![(TYPE_A, HELD_ADDRESS.to_string())];
    vec![
        Row {
            case: "a name the account's public zone holds an address at",
            transport: "udp",
            recursion: true,
            name: HELD_NAME,
            qtype: TYPE_A,
            rcode: RCODE_NOERROR,
            records: held.clone(),
        },
        Row {
            case: "the same name over a connection to the DNS port",
            transport: "tcp",
            recursion: true,
            name: HELD_NAME,
            qtype: TYPE_A,
            rcode: RCODE_NOERROR,
            records: held.clone(),
        },
        Row {
            case: "an alias of that zone, asked for an address",
            transport: "udp",
            recursion: true,
            name: ALIAS_NAME,
            qtype: TYPE_A,
            rcode: RCODE_NOERROR,
            records: vec![
                (TYPE_CNAME, format!("{HELD_NAME}.")),
                (TYPE_A, HELD_ADDRESS.to_string()),
            ],
        },
        Row {
            case: "the same alias, asked about itself",
            transport: "udp",
            recursion: true,
            name: ALIAS_NAME,
            qtype: TYPE_CNAME,
            rcode: RCODE_NOERROR,
            records: vec![(TYPE_CNAME, format!("{HELD_NAME}."))],
        },
        Row {
            case: "a name of that zone the zone holds nothing at",
            transport: "udp",
            recursion: true,
            name: ABSENT_NAME,
            qtype: TYPE_A,
            rcode: RCODE_NXDOMAIN,
            records: Vec::new(),
        },
        Row {
            case: "a name under a zone nothing of this account publishes",
            transport: "udp",
            recursion: true,
            name: UNPUBLISHED_NAME,
            qtype: TYPE_A,
            rcode: RCODE_SERVFAIL,
            records: Vec::new(),
        },
        Row {
            case: "the endpoint host of a service this emulator serves",
            transport: "udp",
            recursion: true,
            name: SERVICE_ENDPOINT_NAME,
            qtype: TYPE_A,
            rcode: RCODE_NOERROR,
            records: vec![(TYPE_A, SERVED_ADDRESS.to_string())],
        },
        Row {
            case: "the zone's own name, asked without recursion",
            transport: "udp",
            recursion: false,
            name: HELD_NAME,
            qtype: TYPE_A,
            rcode: RCODE_REFUSED,
            records: Vec::new(),
        },
        Row {
            case: "the same question without recursion, carried on a connection",
            transport: "tcp",
            recursion: false,
            name: HELD_NAME,
            qtype: TYPE_A,
            rcode: RCODE_REFUSED,
            records: Vec::new(),
        },
        Row {
            case: "a name no zone of the account holds, asked without recursion",
            transport: "udp",
            recursion: false,
            name: UNPUBLISHED_NAME,
            qtype: TYPE_A,
            rcode: RCODE_REFUSED,
            records: Vec::new(),
        },
    ]
}

/// RULE: see the module doc.
#[tokio::test]
async fn the_vpc_resolver_recurses_for_a_public_name_and_refuses_a_non_recursive_query() {
    let _stream = one_invocation_stream_at_a_time().await;
    let emulator = emulator();
    let inside = network(
        &emulator.ec2,
        "inside the VPC the query is asked from",
        "10.61.0.0/16",
        "10.61.2.0/24",
        "recursive-resolution-inside",
    )
    .await;
    public_zone(&emulator).await;
    create_probe_function(&emulator, "recursive-resolution-probe", &inside).await;

    let table = rows();
    let probes: Vec<Value> = table
        .iter()
        .map(|row| asked(row, &inside.resolver))
        .collect();
    let results = probed(&emulator, "recursive-resolution-probe", &probes).await;
    assert_eq!(
        results.len(),
        probes.len(),
        "expected one result per probe, got {results:?}"
    );

    for (row, result) in table.iter().zip(results.iter()) {
        let rcode = result.get("rcode").and_then(Value::as_u64).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a reply from the resolver, got {result}",
                row.case
            )
        });
        assert_eq!(
            rcode, row.rcode,
            "case {:?}: expected response code {}, got {rcode} ({result})",
            row.case, row.rcode
        );
        // The question is echoed verbatim, which is how a client attributes a reply to its own
        // query — on the refused path as much as on the answered one.
        assert_eq!(
            question(result),
            vec![(format!("{}.", row.name), u64::from(row.qtype))],
            "case {:?}: expected the question echoed as asked, got {result}",
            row.case
        );
        let expected: Vec<(u64, String)> = row
            .records
            .iter()
            .map(|(kind, value)| (u64::from(*kind), value.clone()))
            .collect();
        assert_eq!(
            records(result),
            expected,
            "case {:?}: expected the answer {expected:?}, got {result}",
            row.case
        );
        // RECURSION AVAILABLE is set because the resolver recurses for its clients, the client's
        // own RECURSION DESIRED bit is echoed, and an answer that came out of a recursion is not
        // this resolver's own authority's.
        for (flag, expected) in [
            ("ra", true),
            ("rd", row.recursion),
            ("aa", false),
            ("qr", true),
        ] {
            let held = result.get(flag).and_then(Value::as_bool);
            assert_eq!(
                held,
                Some(expected),
                "case {:?}: expected the {flag} bit {expected}, got {result}",
                row.case
            );
        }
        // A refused query resolved nothing, so the reply carries no authority record either.
        if row.rcode == RCODE_REFUSED {
            assert_eq!(
                result.get("nscount").and_then(Value::as_u64),
                Some(0),
                "case {:?}: expected no authority record, got {result}",
                row.case
            );
        }
    }
}

/// The probe one row asks: its own transport, its own resolver address, and the RECURSION DESIRED
/// bit the row asks with.
fn asked(row: &Row, resolver: &str) -> Value {
    let mut probe = query(row.transport, resolver, row.name, row.qtype);
    if !row.recursion {
        // The header with every flag clear, which is how a client asks a server for its own zones
        // and for no recursion (RFC 1035 §4.1.1).
        probe["flags"] = json!(0);
    }
    probe
}

/// The question section one reply echoed, as `(name, type)`.
fn question(result: &Value) -> Vec<(String, u64)> {
    result
        .get("question")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|asked| {
            (
                asked
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                asked.get("type").and_then(Value::as_u64).unwrap_or_default(),
            )
        })
        .collect()
}

/// The `(type, value)` records one reply carried in its answer section.
fn records(result: &Value) -> Vec<(u64, String)> {
    result
        .get("records")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|record| {
            (
                record.get("type").and_then(Value::as_u64).unwrap_or_default(),
                record
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The account's own PUBLIC hosted zone, holding one `A` record set and one `CNAME` record set
/// pointing at it — created through Route 53's own API, with no VPC association of any kind, so
/// nothing about it reaches the VPC except by recursion.
async fn public_zone(emulator: &Emulator) {
    let created = emulator
        .route53
        .create_hosted_zone()
        .name(ZONE)
        .caller_reference("public-zone-recursed-into-from-a-vpc")
        .send()
        .await
        .unwrap_or_else(|error| panic!("Route 53 must create the public zone: {error:?}"));
    let zone_id = created
        .hosted_zone()
        .map(|zone| zone.id().to_string())
        .expect("CreateHostedZone must report the zone it minted");
    let changes = aws_sdk_route53::types::ChangeBatch::builder()
        .changes(record_change(HELD_NAME, "A", HELD_ADDRESS))
        .changes(record_change(ALIAS_NAME, "CNAME", HELD_NAME))
        .build()
        .expect("the change batch must build");
    emulator
        .route53
        .change_resource_record_sets()
        .hosted_zone_id(&zone_id)
        .change_batch(changes)
        .send()
        .await
        .unwrap_or_else(|error| panic!("Route 53 must write the zone's records: {error:?}"));
}
