// SPDX-License-Identifier: CC0-1.0

//! WHICH SERVERS hold the zone a name of THIS MACHINE lies in, asked of the execution
//! environment's own resolver end to end over the wire: a `python3.x` handler that reads its
//! nameserver out of `/etc/resolv.conf` and exchanges one DNS message with that server itself.
//!
//! RULE: a client handed a name a service of this emulator PUBLISHED — the host a regional
//! custom domain name's endpoint is reached at, say — does more than resolve it: before it
//! points a record of its own at that name it asks which servers hold the zone the name lies
//! in, because those are the servers its own record has to be answerable from. Every name this
//! emulator announces lies in the zone RFC 6761 reserves for the loopback interface the core
//! binds its listeners on, which no server anywhere else answers for, so the environment's own
//! resolver is the server that holds it: an `NS` question about such a zone is answered with a
//! server of that zone and the address it answers at, an `SOA` question with that zone's
//! authority, and both carry the authority of a server answering out of its own zone. A name in
//! any OTHER zone is not this machine's to speak for, so no authority is claimed for one.
//!
//! The rows differ along what the rule generalises over: the ZONE asked about (the apex itself,
//! the sub-zone a published endpoint host's parent is, a deeper one), the QUESTION asked (`NS`,
//! `SOA`, and the `A` of a name in the zone), and the zones that are not this machine's (a name
//! of another zone entirely, and an endpoint host of AWS's own naming). The DNS messages are
//! framed and read by the handler itself, so what is asserted is a real exchange on a socket of
//! the run.
//!
//! This test RUNS a handler, so it takes the one invocation stream the suites that run handlers
//! share ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::io::Write as _;

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::environment_resolver;

use crate::function_lifecycle::{create_function, json_call, make_activation_due, zip_file, ROLE};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::vpc_attachment_interfaces::{emulator, Emulator};

/// The module and attribute the deployment package below carries its handler as.
const HANDLER: &str = "index.probe";

/// The DNS record types a probe asks for and reads back, as RFC 1035 numbers them.
const TYPE_A: u64 = 1;
const TYPE_NS: u64 = 2;
const TYPE_SOA: u64 = 6;

/// The response codes the resolver answers with, as RFC 1035 §4.1.1 numbers them.
const RCODE_NOERROR: u64 = 0;
const RCODE_NXDOMAIN: u64 = 3;

/// The zone this emulator announces its own names in — the one the rule is about
/// (`service_common::data_plane_addressing::LOOPBACK_ZONE`).
const ANNOUNCED_ZONE: &str = service_common::data_plane_addressing::LOOPBACK_ZONE;

/// The handler every row runs: it reads the nameserver out of the environment's own resolver
/// configuration and asks that server each question the event names, reporting the response
/// code, whether the answer carried the server's own authority, and the records of the answer
/// and additional sections.
const HANDLER_SOURCE: &str = r#"
import socket
import struct

# Where a POSIX environment publishes its resolver configuration.
RESOLV_CONF = "/etc/resolv.conf"

# How long one exchange waits for its reply. Generous for an answer served in this same
# process, and no row measures a span: the invocation's own Timeout bounds every wait besides.
WAIT = 10


def _nameserver():
    with open(RESOLV_CONF) as held:
        for line in held.read().splitlines():
            fields = line.split()
            if len(fields) >= 2 and fields[0] == "nameserver":
                return fields[1]
    return None


def _name_bytes(name):
    labels = [label for label in name.rstrip(".").split(".") if label]
    return b"".join(bytes([len(label)]) + label.encode("ascii") for label in labels) + b"\x00"


def _query(name, kind, qid):
    header = struct.pack(">HHHHHH", qid, 0x0100, 1, 0, 0, 0)
    return header + _name_bytes(name) + struct.pack(">HH", kind, 1)


def _skip_name(data, pos):
    while True:
        length = data[pos]
        if length == 0:
            return pos + 1
        if length & 0xC0:
            return pos + 2
        pos += 1 + length


def _read_name(data, pos):
    labels = []
    while True:
        length = data[pos]
        if length == 0:
            return ".".join(labels) + "."
        if length & 0xC0:
            pos = ((length & 0x3F) << 8) | data[pos + 1]
            continue
        labels.append(data[pos + 1 : pos + 1 + length].decode("ascii"))
        pos += 1 + length


def _record(reply, pos):
    """One resource record at `pos`, and the position after it."""
    pos = _skip_name(reply, pos)
    kind = int.from_bytes(reply[pos : pos + 2], "big")
    length = int.from_bytes(reply[pos + 8 : pos + 10], "big")
    start = pos + 10
    end = start + length
    if kind == 1 and length == 4:
        value = ".".join(str(octet) for octet in reply[start:end])
    else:
        value = _read_name(reply, start)
    return {"type": kind, "value": value}, end


def _sections(reply):
    counts = [int.from_bytes(reply[offset : offset + 2], "big") for offset in (4, 6, 8, 10)]
    pos = 12
    for _ in range(counts[0]):
        pos = _skip_name(reply, pos) + 4
    sections = []
    for count in counts[1:]:
        read = []
        for _ in range(count):
            one, pos = _record(reply, pos)
            read.append(one)
        sections.append(read)
    return sections


def _exchange(resolver, name, kind, qid):
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.settimeout(WAIT)
    try:
        sock.sendto(_query(name, kind, qid), (resolver, 53))
        reply, _peer = sock.recvfrom(4096)
    except OSError as failed:
        return {"ok": False, "error": "%s: %s" % (type(failed).__name__, failed)}
    finally:
        sock.close()
    answers, authority, additional = _sections(reply)
    return {
        "ok": True,
        "rcode": reply[3] & 0x0F,
        "authoritative": bool(reply[2] & 0x04),
        "answers": answers,
        "authority": authority,
        "additional": additional,
    }


def probe(event, context):
    resolver = _nameserver()
    results = []
    for index, asked in enumerate(event.get("probes") or []):
        if resolver is None:
            results.append({"ok": False, "error": "the environment published no nameserver"})
            continue
        results.append(_exchange(resolver, asked["name"], int(asked["type"]), 0x900 + index))
    return {"nameserver": resolver, "results": results}
"#;

/// A .zip deployment package holding [`HANDLER_SOURCE`] as `index.py`.
fn package() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("index.py", options)
            .expect("the entry starts");
        writer
            .write_all(HANDLER_SOURCE.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// What one probe expects of the answer: the record type the answer section must carry (and
/// `None` where it must carry none at all), the value of that record, the response code, and
/// whether the answer carries the server's own authority.
struct Row {
    case: &'static str,
    name: String,
    kind: u64,
    rcode: u64,
    authoritative: bool,
    /// The `(type, value)` pairs the answer section must carry, in order.
    answers: Vec<(u64, String)>,
    /// The `(type, value)` pairs the additional section must carry, in order.
    additional: Vec<(u64, String)>,
}

/// Create the probe function and bring its activation forward so it can be invoked — the CLOCK
/// owes that window, so nothing waits.
async fn create_probe_function(emulator: &Emulator, name: &str) {
    let created = create_function(
        &emulator.router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 30,
            "Code": { "ZipFile": zip_file(&package()) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "expected HTTP 201 from CreateFunction for {name}, got {} ({})",
        created.status,
        created.json()
    );
    make_activation_due(&emulator.engine);
}

/// Invoke `name` with `rows` and answer the nameserver the handler read and one result per row.
async fn probed(emulator: &Emulator, name: &str, rows: &[Row]) -> (Option<String>, Vec<Value>) {
    let asked: Vec<Value> = rows
        .iter()
        .map(|row| json!({ "name": row.name, "type": row.kind }))
        .collect();
    let answered = json_call(
        &emulator.router,
        "POST",
        &format!("/2015-03-31/functions/{name}/invocations"),
        &json!({ "probes": asked }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "expected HTTP 200 from Invoke of {name}, got {} ({})",
        answered.status,
        answered.json()
    );
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "the handler of {name} must run to completion, got {}",
        answered.json()
    );
    let reported = answered.json();
    let results = reported
        .get("results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the handler of {name} must report one result per probe"));
    assert_eq!(
        results.len(),
        rows.len(),
        "expected one result per probe, got {results:?}"
    );
    (
        reported
            .get("nameserver")
            .and_then(Value::as_str)
            .map(str::to_string),
        results,
    )
}

/// The `(type, value)` pairs one section of a reported answer carries, in the order the server
/// sent them.
fn section(result: &Value, name: &str) -> Vec<(u64, String)> {
    result
        .get(name)
        .and_then(Value::as_array)
        .map(|records| {
            records
                .iter()
                .filter_map(|record| {
                    let kind = record.get("type").and_then(Value::as_u64)?;
                    let value = record.get("value").and_then(Value::as_str)?;
                    Some((kind, value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Assert what the handler reported for ONE row.
fn assert_row(row: &Row, result: &Value) {
    let case = row.case;
    assert_eq!(
        result.get("ok").and_then(Value::as_bool),
        Some(true),
        "case {case:?}: the exchange must have been made, got {result}"
    );
    assert_eq!(
        result.get("rcode").and_then(Value::as_u64),
        Some(row.rcode),
        "case {case:?}: expected response code {}, got {result}",
        row.rcode
    );
    assert_eq!(
        result.get("authoritative").and_then(Value::as_bool),
        Some(row.authoritative),
        "case {case:?}: expected authoritative={}, got {result}",
        row.authoritative
    );
    assert_eq!(
        section(result, "answers"),
        row.answers,
        "case {case:?}: expected the answer section {:?}, got {result}",
        row.answers
    );
    assert_eq!(
        section(result, "additional"),
        row.additional,
        "case {case:?}: expected the additional section {:?}, got {result}",
        row.additional
    );
}

/// The name server of the zone `zone`, as the resolver names it, and the glue record that
/// carries the address it answers at.
fn server_of(zone: &str) -> (String, Vec<(u64, String)>) {
    let server = format!("ns.{zone}");
    let glue = vec![(
        TYPE_A,
        environment_resolver::RESOLVER_ADDRESS.to_string(),
    )];
    (server, glue)
}

#[tokio::test]
async fn the_zone_a_published_name_lies_in_names_this_machines_own_server() {
    let _stream = one_invocation_stream_at_a_time().await;
    let emulator = emulator();
    let name = "announced-zone-probe";
    create_probe_function(&emulator, name).await;

    // The sub-zone a published regional endpoint host's PARENT is, and a published host in it
    // — the shape API Gateway announces for a custom domain name's regional endpoint
    // (`service_common::regional_custom_domain_host`).
    let endpoint_zone = format!("execute-api.us-west-2.{ANNOUNCED_ZONE}");
    let published_host = format!("d-a1b2c3d4e5.{endpoint_zone}");
    let (apex_server, apex_glue) = server_of(ANNOUNCED_ZONE);
    let (zone_server, zone_glue) = server_of(&endpoint_zone);
    let loopback = environment_resolver::RESOLVER_ADDRESS.to_string();

    let rows: Vec<Row> = vec![
        Row {
            case: "the name servers of the zone this emulator announces in",
            name: ANNOUNCED_ZONE.to_string(),
            kind: TYPE_NS,
            rcode: RCODE_NOERROR,
            authoritative: true,
            answers: vec![(TYPE_NS, format!("{apex_server}."))],
            additional: apex_glue,
        },
        Row {
            case: "the name servers of the zone a published endpoint host lies in",
            name: endpoint_zone.clone(),
            kind: TYPE_NS,
            rcode: RCODE_NOERROR,
            authoritative: true,
            answers: vec![(TYPE_NS, format!("{zone_server}."))],
            additional: zone_glue.clone(),
        },
        Row {
            case: "the authority of that same zone",
            name: endpoint_zone.clone(),
            kind: TYPE_SOA,
            rcode: RCODE_NOERROR,
            authoritative: true,
            answers: vec![(TYPE_SOA, format!("{zone_server}."))],
            additional: zone_glue,
        },
        Row {
            case: "the name server the zone named, which answers at the resolver's address",
            name: zone_server.clone(),
            kind: TYPE_A,
            rcode: RCODE_NOERROR,
            authoritative: true,
            answers: vec![(TYPE_A, loopback.clone())],
            additional: Vec::new(),
        },
        Row {
            case: "the published endpoint host itself",
            name: published_host,
            kind: TYPE_A,
            rcode: RCODE_NOERROR,
            authoritative: true,
            answers: vec![(TYPE_A, loopback)],
            additional: Vec::new(),
        },
        // The boundary: a zone that is NOT this machine's. Nothing of it is answered with this
        // server's authority, whatever this resolver can establish about the name itself.
        Row {
            case: "a zone of somebody else's",
            name: "zone.example.invalid".to_string(),
            kind: TYPE_NS,
            rcode: RCODE_NXDOMAIN,
            authoritative: false,
            answers: Vec::new(),
            additional: Vec::new(),
        },
        Row {
            case: "an endpoint host of AWS's own naming",
            name: "lambda.us-east-1.amazonaws.com".to_string(),
            kind: TYPE_NS,
            rcode: RCODE_NOERROR,
            authoritative: false,
            answers: Vec::new(),
            additional: Vec::new(),
        },
    ];

    let (nameserver, results) = probed(&emulator, name, &rows).await;
    assert_eq!(
        nameserver.as_deref(),
        Some(environment_resolver::RESOLVER_ADDRESS.to_string().as_str()),
        "expected the environment to publish the resolver this crate states, got {nameserver:?}"
    );
    for (row, result) in rows.iter().zip(results.iter()) {
        assert_row(row, result);
    }
}
