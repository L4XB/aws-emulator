// SPDX-License-Identifier: CC0-1.0

//! WHAT THE ANSWER ITSELF CARRIES when an inbound Route 53 Resolver endpoint answers a query out of
//! a private hosted zone of its VPC — the reply's own header and the TTL of every record in it — as
//! a program inside the VPC reads it off a socket, delivered to that program's machine by Systems
//! Manager Run Command.
//!
//! RULE under test: a resolver of a VPC answers a query out of the private hosted zones associated
//! with that VPC AUTHORITATIVELY, so the reply is the CLIENT'S OWN message answered: it echoes the
//! transaction id the client chose and the question the client asked, and its answer section holds
//! exactly the records the matching record set holds — each under the owner name and type asked
//! about, and each carried for that record set's own `TTL` — while a name under the zone that holds
//! no record of the type asked about is answered with no record and no error, and a name the zone
//! holds nothing at is answered with the name-error code and no answer records at all.
//!
//! Only the assembled emulator can pin it, and only from inside the VPC: the addresses that answer
//! are Route 53 Resolver's records of the endpoint's interfaces, what the answer holds and how long
//! it may be cached for are Route 53's record sets, the machine that asks is an Amazon EC2 instance
//! running as an IAM role, and what delivers the asking program to that machine is Systems Manager
//! Run Command. The program frames and reads real DNS messages on its own sockets — a datagram, and
//! a connection carrying the two-byte length prefix RFC 1035 §4.2.2 fixes — and reports the header
//! fields and the record fields it read, so what is asserted here is an exchange on the wire.
//!
//! The suites beside it pin WHICH queries are answered and WHAT VALUES come back
//! (`resolver_endpoint_socket_query_from_a_managed_node`, whose estate this one reads rather than
//! restating); what this one owns is the rest of the message: the id, the question, the record
//! count, the owner name and type of each record, and its TTL.
//!
//! The rows differ along what the rule generalises over: the record set's `TTL` (both bounds of the
//! modelled range and three values inside it), the TRANSACTION ID the client chose (both ends of
//! the 16-bit id space and values between, with one name asked twice under two different ids),
//! WHICH address the query goes to (each of the endpoint's published addresses and the VPC's own
//! link-local resolver), WHICH transport carries it (a datagram and a connection), and WHICH name
//! and type is asked about (a record the zone holds of that type, a name it holds another type at,
//! and a name it holds nothing at).
//!
//! Nothing here waits a fixed time: every span crossed is a stored due instant, so each wait LOOKS
//! AGAIN until its condition holds, and no assertion is made about elapsed time.

use serde_json::{json, Value};

use crate::resolver_endpoint_socket_query_from_a_managed_node::{
    estate, ran_in_guest, resolver, route53, Estate, ATTACHED, ENDPOINT_IPS, HEREDOC_TAG,
    LINK_LOCAL_RESOLVER, OVER_TCP, OVER_UDP, PROBE_PATH, RCODE_NOERROR, RCODE_NXDOMAIN,
    RESULT_PREFIX, SUCCESS_STATUS, TYPE_A, TYPE_AAAA, TYPE_TXT, ZONE,
};

/// The TTLs the record sets below are written with: the two bounds of the range the API declares
/// for a record set's TTL (`ResourceRecordSet$TTL`, range 0..2147483647) and three values inside
/// it, one of them the minute a client that wants a record followed quickly writes.
const TTL_BOTTOM: i64 = 0;
const TTL_ONE: i64 = 1;
const TTL_MINUTE: i64 = 60;
const TTL_DAY: i64 = 86_400;
const TTL_TOP: i64 = 2_147_483_647;

/// The record sets this suite writes into the estate's private hosted zone: the label under
/// [`ZONE`], the type, the TTL it is cached for, and the value the zone holds.
///
/// The addresses and the text come from the ranges RFC 5737 and RFC 3849 reserve for documentation
/// and a text value of the form a zone holds one in, so none of them names a host of anything.
const RECORD_SETS: [(&str, &str, i64, &str); 5] = [
    ("bottom", "A", TTL_BOTTOM, "192.0.2.21"),
    ("one", "A", TTL_ONE, "192.0.2.22"),
    ("minute", "A", TTL_MINUTE, "192.0.2.23"),
    ("day", "AAAA", TTL_DAY, "2001:db8::21"),
    ("top", "TXT", TTL_TOP, "ttl=the-top-of-the-range"),
];

/// The `AAAA` value as the PROBE writes it: it reads the sixteen bytes of the record as eight
/// groups and writes every one of them, without the `::` shorthand for the run of zero groups.
const DAY_VALUE_AS_READ: &str = "2001:db8:0:0:0:0:0:21";

/// The program the script delivers to the guest: for each probe its arguments name, it sends ONE
/// DNS query — under the transaction id the probe names — on a socket it opens itself, and prints
/// one line carrying the WHOLE message that came back: the header's id, its response and
/// authoritative bits and its response code, the question section as the reply echoed it, and every
/// record of the answer section with its owner name, type, TTL and value.
const PROBE_SOURCE: &str = r#"
import json
import socket
import sys

PORT = 53
WAIT = 5


def _name_bytes(name):
    labels = [label for label in name.rstrip(".").split(".") if label]
    return b"".join(bytes([len(label)]) + label.encode("ascii") for label in labels) + b"\x00"


def _query(name, kind, qid):
    header = qid.to_bytes(2, "big") + b"\x01\x00" + b"\x00\x01" + b"\x00\x00" * 3
    return header + _name_bytes(name) + kind.to_bytes(2, "big") + b"\x00\x01"


def _read_name(data, pos):
    labels = []
    after = None
    while True:
        length = data[pos]
        if length == 0:
            pos += 1
            break
        if length & 0xC0:
            if after is None:
                after = pos + 2
            pos = ((length & 0x3F) << 8) | data[pos + 1]
            continue
        labels.append(data[pos + 1 : pos + 1 + length].decode("ascii"))
        pos += 1 + length
    if after is not None:
        pos = after
    return ".".join(labels) + ".", pos


def _value(kind, data, reply, start):
    if kind == 1 and len(data) == 4:
        return ".".join(str(octet) for octet in data)
    if kind == 28 and len(data) == 16:
        groups = [data[index : index + 2].hex() for index in range(0, 16, 2)]
        return ":".join(group.lstrip("0") or "0" for group in groups)
    if kind == 5:
        read, _after = _read_name(reply, start)
        return read
    if kind == 16:
        return data[1 : 1 + data[0]].decode("ascii")
    return data.hex()


def _message(reply):
    pos = 12
    questions = []
    for _ in range(int.from_bytes(reply[4:6], "big")):
        name, pos = _read_name(reply, pos)
        questions.append({"name": name, "type": int.from_bytes(reply[pos : pos + 2], "big")})
        pos += 4
    answers = []
    for _ in range(int.from_bytes(reply[6:8], "big")):
        name, pos = _read_name(reply, pos)
        kind = int.from_bytes(reply[pos : pos + 2], "big")
        ttl = int.from_bytes(reply[pos + 4 : pos + 8], "big")
        length = int.from_bytes(reply[pos + 8 : pos + 10], "big")
        start = pos + 10
        pos = start + length
        answers.append(
            {
                "name": name,
                "type": kind,
                "ttl": ttl,
                "value": _value(kind, reply[start:pos], reply, start),
            }
        )
    flags = int.from_bytes(reply[2:4], "big")
    return {
        "id": int.from_bytes(reply[0:2], "big"),
        "qr": 1 if flags & 0x8000 else 0,
        "aa": 1 if flags & 0x0400 else 0,
        "rcode": flags & 0x000F,
        "questions": questions,
        "answers": answers,
        "error": "",
    }


def _exactly(opened, count):
    held = b""
    while len(held) < count:
        piece = opened.recv(count - len(held))
        if not piece:
            raise OSError("the connection ended before the whole message was read")
        held += piece
    return held


def _over_udp(server, message):
    opened = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    opened.settimeout(WAIT)
    try:
        opened.sendto(message, (server, PORT))
        reply, _peer = opened.recvfrom(4096)
    finally:
        opened.close()
    return reply


def _over_tcp(server, message):
    opened = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    opened.settimeout(WAIT)
    try:
        opened.connect((server, PORT))
        opened.sendall(len(message).to_bytes(2, "big") + message)
        prefix = _exactly(opened, 2)
        reply = _exactly(opened, int.from_bytes(prefix, "big"))
    finally:
        opened.close()
    return reply


def _asked(protocol, server, name, kind, qid):
    message = _query(name, kind, qid)
    try:
        if protocol == "tcp":
            reply = _over_tcp(server, message)
        else:
            reply = _over_udp(server, message)
    except OSError as failed:
        return {
            "id": None,
            "qr": 0,
            "aa": 0,
            "rcode": None,
            "questions": [],
            "answers": [],
            "error": str(failed) or "nothing came back",
        }
    return _message(reply)


def main():
    for spec in sys.argv[1:]:
        protocol, server, name, kind, qid = spec.split(",")
        read = _asked(protocol, server, name, int(kind), int(qid))
        print("RESULT " + spec + " " + json.dumps(read))


main()
"#;

/// One probe: the transport it is carried over, the address it is sent to, the name and type it
/// asks about, and the transaction id the client puts in its own header.
#[derive(Debug, Clone)]
struct Probe {
    case: &'static str,
    protocol: &'static str,
    server: String,
    name: String,
    record_type: u64,
    id: u64,
}

impl Probe {
    /// The one word the program reads this probe as.
    fn spec(&self) -> String {
        format!(
            "{},{},{},{},{}",
            self.protocol, self.server, self.name, self.record_type, self.id
        )
    }
}

/// One record of an answer section as the program read it off the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    name: String,
    record_type: u64,
    ttl: u64,
    value: String,
}

/// The whole message the program read for one probe.
#[derive(Debug)]
struct Reported {
    id: Option<u64>,
    response: u64,
    authoritative: u64,
    rcode: Option<u64>,
    questions: Vec<(String, u64)>,
    answers: Vec<Record>,
    /// What the socket raised where nothing came back, and empty for a query that was answered.
    error: String,
}

/// A fully qualified name, the form a message carries one in and the form the program reads back.
fn qualified(name: &str) -> String {
    format!("{name}.")
}

/// The name the label `label` of the estate's zone stands at.
fn under_zone(label: &str) -> String {
    format!("{label}.{ZONE}")
}

/// Write [`RECORD_SETS`] into the estate's private hosted zone, in one change batch.
async fn write_record_sets(estate: &Estate, case: &str) {
    let changes = RECORD_SETS
        .iter()
        .map(|(label, record_type, ttl, value)| {
            // A text record set holds its value as the quoted character string the API takes.
            let held = if *record_type == "TXT" {
                format!("\"{value}\"")
            } else {
                (*value).to_string()
            };
            format!(
                "<Change><Action>CREATE</Action><ResourceRecordSet>\
                 <Name>{}</Name><Type>{record_type}</Type><TTL>{ttl}</TTL>\
                 <ResourceRecords><ResourceRecord><Value>{held}</Value></ResourceRecord>\
                 </ResourceRecords></ResourceRecordSet></Change>",
                under_zone(label)
            )
        })
        .collect::<String>();
    route53(
        &estate.router,
        case,
        "POST",
        &format!("/2013-04-01/hostedzone/{}/rrset", estate.zone),
        &format!(
            "<ChangeResourceRecordSetsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <ChangeBatch><Comment>the record sets this suite reads the TTL of</Comment>\
             <Changes>{changes}</Changes></ChangeBatch></ChangeResourceRecordSetsRequest>"
        ),
        200,
    )
    .await;
}

/// Send `probes` from inside the VPC — as the program the script writes and runs in the node's
/// guest — and answer the message it read for each.
async fn probed(estate: &Estate, case: &str, probes: &[Probe]) -> Vec<Reported> {
    let mut commands = vec![format!("cat > {PROBE_PATH} <<'{HEREDOC_TAG}'")];
    commands.extend(PROBE_SOURCE.lines().map(str::to_string));
    commands.push(HEREDOC_TAG.to_string());
    let specs: Vec<String> = probes.iter().map(Probe::spec).collect();
    commands.push(format!("python3 {PROBE_PATH} {}", specs.join(" ")));

    let report = ran_in_guest(&estate.router, case, &estate.instance, &commands).await;
    assert_eq!(
        report["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {case:?}: the probe must run to completion in the guest, got {report}"
    );
    let written = report["StandardOutputContent"].as_str().unwrap_or_default();
    specs
        .iter()
        .map(|spec| {
            let prefix = format!("{RESULT_PREFIX}{spec} ");
            let line = written
                .lines()
                .find_map(|line| line.strip_prefix(prefix.as_str()))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the program to report {spec:?}, got {written:?} \
                         with {report}"
                    )
                });
            let read: Value = serde_json::from_str(line).unwrap_or_else(|error| {
                panic!("case {case:?}: expected a document for {spec:?}, got {line:?}: {error}")
            });
            Reported {
                id: read["id"].as_u64(),
                response: read["qr"].as_u64().unwrap_or_default(),
                authoritative: read["aa"].as_u64().unwrap_or_default(),
                rcode: read["rcode"].as_u64(),
                questions: read["questions"]
                    .as_array()
                    .map(|asked| {
                        asked
                            .iter()
                            .map(|question| {
                                (
                                    question["name"].as_str().unwrap_or_default().to_string(),
                                    question["type"].as_u64().unwrap_or_default(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                answers: read["answers"]
                    .as_array()
                    .map(|records| {
                        records
                            .iter()
                            .map(|record| Record {
                                name: record["name"].as_str().unwrap_or_default().to_string(),
                                record_type: record["type"].as_u64().unwrap_or_default(),
                                ttl: record["ttl"].as_u64().unwrap_or_default(),
                                value: record["value"].as_str().unwrap_or_default().to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                error: read["error"].as_str().unwrap_or_default().to_string(),
            }
        })
        .collect()
}

/// One row of the table: the probe, the response code its reply must carry, and the records its
/// answer section must hold, in order.
struct Row {
    probe: Probe,
    rcode: u64,
    answers: Vec<Record>,
}

/// A probe for `name` of `record_type` asked of `server` over `protocol` under the transaction id
/// `id`.
fn probe(
    case: &'static str,
    protocol: &'static str,
    server: &str,
    name: &str,
    record_type: u64,
    id: u64,
) -> Probe {
    Probe {
        case,
        protocol,
        server: server.to_string(),
        name: name.to_string(),
        record_type,
        id,
    }
}

/// The record a record set of [`RECORD_SETS`] is carried in: the owner name asked about, the type
/// asked about, the record set's own TTL, and the value as the program writes it.
fn record(label: &str, record_type: u64, ttl: i64, value: &str) -> Record {
    Record {
        name: qualified(&under_zone(label)),
        record_type,
        ttl: u64::try_from(ttl).unwrap_or_default(),
        value: value.to_string(),
    }
}

/// Assert that every row's reply was the client's own message answered: its id and its question
/// echoed, the answer section the row states, and the response code the row states.
fn answered_as(rows: &[Row], reported: &[Reported]) {
    assert_eq!(
        reported.len(),
        rows.len(),
        "expected one message per row, got {reported:?} for {} rows",
        rows.len()
    );
    for (row, read) in rows.iter().zip(reported) {
        let case = row.probe.case;
        assert!(
            read.error.is_empty(),
            "case {case:?}: the query must be answered, got {read:?}"
        );
        assert_eq!(
            read.id,
            Some(row.probe.id),
            "case {case:?}: expected the client's own transaction id {}, got {read:?}",
            row.probe.id
        );
        assert_eq!(
            (read.response, read.authoritative),
            (1, 1),
            "case {case:?}: expected a response the zone's own authority answered, got {read:?}"
        );
        assert_eq!(
            read.rcode,
            Some(row.rcode),
            "case {case:?}: expected response code {}, got {read:?}",
            row.rcode
        );
        assert_eq!(
            read.questions,
            vec![(qualified(&row.probe.name), row.probe.record_type)],
            "case {case:?}: expected the question asked to be echoed, got {read:?}"
        );
        assert_eq!(
            read.answers, row.answers,
            "case {case:?}: expected the answer section {:?}, got {read:?}",
            row.answers
        );
    }
}

/// RULE: a reply a resolver of the VPC answers out of a private hosted zone associated with it is
/// the client's own message answered — its transaction id and its question echoed, authoritatively
/// — and every record in it is carried under the owner name and type asked about for the TTL of the
/// record set it was read off; a name the zone holds no record of that type at carries no record
/// and no error, and a name it holds nothing at carries the name-error code and nothing at all.
#[tokio::test]
async fn the_endpoints_answer_echoes_the_asking_clients_header_and_the_record_sets_ttl() {
    let case = "the answer's header and TTLs";
    let estate = estate(case).await;
    write_record_sets(&estate, case).await;

    let rows = vec![
        Row {
            probe: probe(
                "a record set at the bottom of the TTL range, over a datagram",
                OVER_UDP,
                ENDPOINT_IPS[0],
                &under_zone("bottom"),
                TYPE_A,
                // The lowest id a client can choose.
                0x0000,
            ),
            rcode: RCODE_NOERROR,
            answers: vec![record("bottom", TYPE_A, TTL_BOTTOM, "192.0.2.21")],
        },
        Row {
            probe: probe(
                "a record set cached for one second, at the endpoint's other address",
                OVER_UDP,
                ENDPOINT_IPS[1],
                &under_zone("one"),
                TYPE_A,
                0x0001,
            ),
            rcode: RCODE_NOERROR,
            answers: vec![record("one", TYPE_A, TTL_ONE, "192.0.2.22")],
        },
        Row {
            probe: probe(
                "a record set cached for a minute, over a connection",
                OVER_TCP,
                ENDPOINT_IPS[0],
                &under_zone("minute"),
                TYPE_A,
                0x1234,
            ),
            rcode: RCODE_NOERROR,
            answers: vec![record("minute", TYPE_A, TTL_MINUTE, "192.0.2.23")],
        },
        Row {
            probe: probe(
                "the same name asked again under another id",
                OVER_UDP,
                ENDPOINT_IPS[0],
                &under_zone("minute"),
                TYPE_A,
                0x7ffe,
            ),
            rcode: RCODE_NOERROR,
            answers: vec![record("minute", TYPE_A, TTL_MINUTE, "192.0.2.23")],
        },
        Row {
            probe: probe(
                "an address record set cached for a day",
                OVER_UDP,
                ENDPOINT_IPS[1],
                &under_zone("day"),
                TYPE_AAAA,
                0x04d2,
            ),
            rcode: RCODE_NOERROR,
            answers: vec![record("day", TYPE_AAAA, TTL_DAY, DAY_VALUE_AS_READ)],
        },
        Row {
            probe: probe(
                "a text record set at the top of the TTL range, over a connection",
                OVER_TCP,
                ENDPOINT_IPS[1],
                &under_zone("top"),
                TYPE_TXT,
                // The highest id a client can choose.
                0xffff,
            ),
            rcode: RCODE_NOERROR,
            answers: vec![record("top", TYPE_TXT, TTL_TOP, "ttl=the-top-of-the-range")],
        },
        Row {
            probe: probe(
                "the same record set read through the VPC's own resolver",
                OVER_UDP,
                LINK_LOCAL_RESOLVER,
                &under_zone("minute"),
                TYPE_A,
                0x8001,
            ),
            rcode: RCODE_NOERROR,
            answers: vec![record("minute", TYPE_A, TTL_MINUTE, "192.0.2.23")],
        },
        Row {
            probe: probe(
                "a name the zone holds another type at",
                OVER_UDP,
                ENDPOINT_IPS[0],
                &under_zone("top"),
                TYPE_A,
                0x0abc,
            ),
            rcode: RCODE_NOERROR,
            answers: Vec::new(),
        },
        Row {
            probe: probe(
                "a name under the zone it holds nothing at",
                OVER_UDP,
                ENDPOINT_IPS[0],
                &under_zone("nosuch"),
                TYPE_A,
                0xfffe,
            ),
            rcode: RCODE_NXDOMAIN,
            answers: Vec::new(),
        },
    ];
    let probes: Vec<Probe> = rows.iter().map(|row| row.probe.clone()).collect();
    let reported = probed(&estate, case, &probes).await;
    answered_as(&rows, &reported);
}

/// RULE: an inbound endpoint publishes ONE answering address per interface it was built over — one
/// per subnet it was created in, each attached and naming the subnet it sits in, listed a page at a
/// time — and every address it publishes is an address that answers the VPC's zones.
#[tokio::test]
async fn the_endpoint_publishes_one_answering_address_per_subnet_it_was_built_over() {
    let case = "the published addresses";
    let estate = estate(case).await;
    write_record_sets(&estate, case).await;

    // Listed a page at a time, which is the walk a client makes over a paginated collection: one
    // address per page, following the token until the answer carries none.
    let mut published: Vec<(String, String, String)> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "ResolverEndpointId": estate.endpoint, "MaxResults": 1 });
        if let Some(cursor) = token.clone() {
            body["NextToken"] = Value::String(cursor);
        }
        let listed = resolver(
            &estate.router,
            case,
            "ListResolverEndpointIpAddresses",
            &body,
        )
        .await;
        assert_eq!(
            listed["MaxResults"].as_u64(),
            Some(1),
            "case {case:?}: the page size the request named must be reported back, got {listed}"
        );
        let page = listed["IpAddresses"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            page.len(),
            1,
            "case {case:?}: a page of one must carry one address, got {listed}"
        );
        for address in &page {
            published.push((
                address["Ip"].as_str().unwrap_or_default().to_string(),
                address["SubnetId"].as_str().unwrap_or_default().to_string(),
                address["Status"].as_str().unwrap_or_default().to_string(),
            ));
        }
        token = listed["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            published.len() <= ENDPOINT_IPS.len(),
            "case {case:?}: the walk must end at the addresses the endpoint has, got {published:?}"
        );
    }

    assert_eq!(
        published.len(),
        ENDPOINT_IPS.len(),
        "case {case:?}: expected one address per subnet the endpoint was built over, got \
         {published:?}"
    );
    let mut subnets: Vec<&str> = published
        .iter()
        .map(|(_, subnet, _)| subnet.as_str())
        .collect();
    subnets.sort_unstable();
    subnets.dedup();
    assert_eq!(
        subnets.len(),
        ENDPOINT_IPS.len(),
        "case {case:?}: each published address sits in a subnet of its own, got {published:?}"
    );
    for expected in ENDPOINT_IPS {
        let found = published
            .iter()
            .find(|(ip, _, _)| ip == expected)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the address {expected} to be published, got \
                     {published:?}"
                )
            });
        assert_eq!(
            found.2, ATTACHED,
            "case {case:?}: an address the endpoint answers at is attached, got {found:?}"
        );
        assert!(
            found.1.starts_with("subnet-"),
            "case {case:?}: an address names the subnet its interface sits in, got {found:?}"
        );
    }

    // Every address the LIST published answers the zone, read off that list rather than off the
    // addresses the create was given.
    let rows: Vec<Row> = published
        .iter()
        .enumerate()
        .map(|(index, (ip, _, _))| Row {
            probe: probe(
                "an address read off the published list",
                OVER_UDP,
                ip,
                &under_zone("minute"),
                TYPE_A,
                0x2000 + u64::try_from(index).unwrap_or_default(),
            ),
            rcode: RCODE_NOERROR,
            answers: vec![record("minute", TYPE_A, TTL_MINUTE, "192.0.2.23")],
        })
        .collect();
    let probes: Vec<Probe> = rows.iter().map(|row| row.probe.clone()).collect();
    let reported = probed(&estate, case, &probes).await;
    answered_as(&rows, &reported);
}
