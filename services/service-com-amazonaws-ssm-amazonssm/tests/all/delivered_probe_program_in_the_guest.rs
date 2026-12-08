// SPDX-License-Identifier: CC0-1.0

//! The PROGRAM a Run Command script DELIVERS into a managed node's guest — written to a file
//! with a here-document and then run by the guest's interpreter with its argument on the
//! command line — driven end to end with Systems Manager, Amazon EC2, IAM, Route 53 and Route
//! 53 Resolver on one engine.
//!
//! RULE under test: AN `AWS-RunShellScript` INVOCATION PERFORMS THE DELIVERED LINES AS ONE
//! SCRIPT IN THE GUEST, so a script that ships a program — a here-document redirected to a
//! path of the machine, then the interpreter run on that path with a word of its own after it
//! — runs that program and reports `Status` `Success`, `ResponseCode` 0 and the program's own
//! line in `StandardOutputContent`; and a script that ends NON-ZERO reports `Status` and
//! `StatusDetails` `Failed` with the status it ended on in `ResponseCode` and the diagnostic
//! the guest wrote in `StandardErrorContent`, never an empty failure.
//!
//! That shipped program is the only observation point a client has inside a VPC — a data plane
//! that answers in-VPC sources only is observable from nothing else — so the program these
//! cases ship is one of those: a DNS client built on the sockets of the guest, which asks the
//! VPC's own resolver and the addresses of an inbound Resolver endpoint and prints one JSON
//! line of what came back.
//!
//! Every case goes through the front door: the VPC, its subnets, its security group and the
//! launch over EC2's `ec2Query` wire, the role and instance profile over IAM's `awsQuery`
//! wire, the private hosted zone and its records over Route 53's `restXml` wire, the inbound
//! endpoint over Route 53 Resolver's `awsJson1_1` wire, and the script itself as
//! `AmazonSSM.SendCommand` delivers it, read back with `AmazonSSM.GetCommandInvocation`. The
//! estate is the shared one the sibling DNS suite builds
//! (`tests/all/resolver_endpoint_dns_in_the_guest.rs`).
//!
//! The rows span what the rule generalises over: WHICH address the shipped program asks (the
//! VPC's link-local resolver, its range plus two, each of the endpoint's two addresses, and an
//! address of the VPC nothing answers DNS at), WHICH protocol it carries the query on, WHICH
//! name and type it asks for (a name the zone holds, an alias chased to its address, a name the
//! zone holds nothing at, a name under no zone of the VPC), what the security group admits, and
//! — for the failures — WHAT ended the script non-zero (a program the guest has none of, a
//! status the script named itself, a shipped program's own diagnostic, and one that raised).

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::Emulator;
use super::guest_program_machine_files::{last_line, node};
use super::resolver_endpoint_dns_in_the_guest::{
    estate, revoke, Estate, ENDPOINT_IPS, LINK_LOCAL_RESOLVER, RECORD_ADDRESS,
    VPC_RANGE_RESOLVER, ZONE,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// Where the script writes the program it ships, which is the directory a script keeps its
/// working files in.
const PROBE_PATH: &str = "/tmp/s2r-dns-probe.py";

/// The status a shell answers for a utility it could not find (POSIX, and
/// `service_common::posix_shell_session::Statuses::could_not_run`).
const COULD_NOT_RUN: i64 = 127;

/// The status CPython exits with for a program that ended on an uncaught exception.
const RAISED: i64 = 1;

/// The program the script SHIPS: a DNS client built on the guest's own sockets, which asks each
/// query of the JSON document it is handed as its argument and prints one JSON line of what
/// came back. Lines of ordinary Python, delivered verbatim by the here-document below.
///
/// The wire format is RFC 1035's: a query header and one question (§4.1), a name as
/// length-prefixed labels (§3.1) which an answer may carry as a pointer (§4.1.4), and a
/// message carried on a connection prefixed by its own two-byte length (§4.2.2).
const PROBE_PROGRAM: &[&str] = &[
    "import json, socket, struct, sys",
    "",
    "# How long the client waits for an answer before it reports none.",
    "WAIT = 5",
    "# The record types this client asks for (RFC 1035 section 3.2.2, RFC 3596 section 2.1).",
    "TYPES = {'A': 1, 'AAAA': 28, 'CNAME': 5, 'TXT': 16}",
    "# The response codes it reports by name (RFC 1035 section 4.1.1).",
    "RCODES = {0: 'NOERROR', 1: 'FORMERR', 2: 'SERVFAIL', 3: 'NXDOMAIN'}",
    "",
    "",
    "def wire_name(name):",
    "    labels = [label for label in name.rstrip('.').split('.') if label]",
    "    joined = b''.join(bytes([len(label)]) + label.encode('ascii') for label in labels)",
    "    return joined + b'\\x00'",
    "",
    "",
    "def question(name, kind):",
    "    header = struct.pack('>HHHHHH', 0x2b2b, 0x0100, 1, 0, 0, 0)",
    "    return header + wire_name(name) + struct.pack('>HH', kind, 1)",
    "",
    "",
    "def past_name(data, pos):",
    "    while True:",
    "        length = data[pos]",
    "        if length == 0:",
    "            return pos + 1",
    "        if length & 0xC0:",
    "            return pos + 2",
    "        pos += 1 + length",
    "",
    "",
    "def label_text(data, pos):",
    "    labels = []",
    "    while True:",
    "        length = data[pos]",
    "        if length == 0:",
    "            return '.'.join(labels)",
    "        if length & 0xC0:",
    "            pos = ((length & 0x3F) << 8) | data[pos + 1]",
    "            continue",
    "        labels.append(data[pos + 1:pos + 1 + length].decode('ascii'))",
    "        pos += 1 + length",
    "",
    "",
    "def records(reply):",
    "    pos = 12",
    "    for _ in range(int.from_bytes(reply[4:6], 'big')):",
    "        pos = past_name(reply, pos) + 4",
    "    found = []",
    "    for _ in range(int.from_bytes(reply[6:8], 'big')):",
    "        pos = past_name(reply, pos)",
    "        kind = int.from_bytes(reply[pos:pos + 2], 'big')",
    "        length = int.from_bytes(reply[pos + 8:pos + 10], 'big')",
    "        start = pos + 10",
    "        pos = start + length",
    "        if kind == 1 and length == 4:",
    "            found.append('.'.join(str(octet) for octet in reply[start:pos]))",
    "        else:",
    "            found.append(label_text(reply, start))",
    "    return found",
    "",
    "",
    "def over_udp(server, name, kind):",
    "    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)",
    "    sock.settimeout(WAIT)",
    "    try:",
    "        sock.sendto(question(name, kind), (server, 53))",
    "        reply, _peer = sock.recvfrom(4096)",
    "        return reply",
    "    except OSError:",
    "        return None",
    "    finally:",
    "        sock.close()",
    "",
    "",
    "def over_tcp(server, name, kind):",
    "    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)",
    "    sock.settimeout(WAIT)",
    "    try:",
    "        sock.connect((server, 53))",
    "        asked = question(name, kind)",
    "        sock.sendall(struct.pack('>H', len(asked)) + asked)",
    "        held = b''",
    "        while len(held) < 2:",
    "            more = sock.recv(2 - len(held))",
    "            if not more:",
    "                return None",
    "            held += more",
    "        expected = struct.unpack('>H', held)[0]",
    "        reply = b''",
    "        while len(reply) < expected:",
    "            more = sock.recv(expected - len(reply))",
    "            if not more:",
    "                return None",
    "            reply += more",
    "        return reply",
    "    except OSError:",
    "        return None",
    "    finally:",
    "        sock.close()",
    "",
    "",
    "results = []",
    "for asked in json.loads(sys.argv[1])['queries']:",
    "    kind = TYPES[asked.get('type') or 'A']",
    "    carry = over_tcp if asked.get('protocol') == 'tcp' else over_udp",
    "    reply = carry(asked['server'], asked['name'], kind)",
    "    if reply is None:",
    "        results.append({'query': asked['name'], 'rcode': 'TIMEOUT', 'answers': []})",
    "    else:",
    "        code = reply[3] & 0x0F",
    "        results.append({",
    "            'query': asked['name'],",
    "            'rcode': RCODES.get(code, 'RCODE%d' % code),",
    "            'answers': records(reply),",
    "        })",
    "print(json.dumps({'results': results}))",
];

/// One query the shipped program is asked to make, and what the VPC's DNS answers it.
struct Query {
    case: &'static str,
    server: String,
    protocol: &'static str,
    name: String,
    record_type: &'static str,
    rcode: &'static str,
    answers: Vec<String>,
}

/// The script that SHIPS [`PROBE_PROGRAM`] and runs it over `queries`: the option line a script
/// of this shape opens with, the here-document that writes the program to the machine, and the
/// interpreter invoked on that path with the query document as its own argument.
fn probe_script(queries: &[&Query]) -> Vec<String> {
    let asked: Vec<Value> = queries
        .iter()
        .map(|query| {
            json!({
                "server": query.server,
                "protocol": query.protocol,
                "name": query.name,
                "type": query.record_type,
            })
        })
        .collect();
    let document = json!({"queries": asked}).to_string();
    let mut script = vec![
        "set -uo pipefail".to_string(),
        format!("cat > {PROBE_PATH} <<'S2R_PROBE_EOF'"),
    ];
    script.extend(PROBE_PROGRAM.iter().map(|line| (*line).to_string()));
    script.push("S2R_PROBE_EOF".to_string());
    script.push(format!("python3 {PROBE_PATH} '{document}'"));
    script
}

/// Send `commands` to the node of `estate` and answer the finished invocation.
async fn ran(estate: &Estate, case: &str, commands: &[String]) -> Value {
    let lines: Vec<&str> = commands.iter().map(String::as_str).collect();
    let command_id = send(&estate.emulator, case, &estate.instance, &lines).await;
    finish_due(&estate.emulator, &command_id);
    finished(&estate.emulator, case, &command_id, &estate.instance).await
}

/// The `results` the shipped program printed, keyed by the case each query belongs to — read
/// the way a client reads such an invocation: the last non-blank line of the output is the
/// program's own JSON document.
async fn probed(estate: &Estate, case: &str, queries: &[&Query]) -> Vec<Value> {
    let answered = ran(estate, case, &probe_script(queries)).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64()
        ),
        (Some("Success"), Some(0)),
        "case {case:?}: expected the shipped program to run to its end, got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let line = last_line(written);
    let document: Value = serde_json::from_str(line).unwrap_or_else(|failed| {
        panic!("case {case:?}: expected one JSON line from the program, got {written:?}: {failed}")
    });
    let results = document["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a result per query, got {document}"))
        .clone();
    assert_eq!(
        results.len(),
        queries.len(),
        "case {case:?}: expected a result per query, got {document}"
    );
    results
}

/// Check one query's result against what the VPC's DNS holds for it.
fn answered_as(query: &Query, result: &Value) {
    assert_eq!(
        result["rcode"].as_str(),
        Some(query.rcode),
        "case {:?}: expected rcode {:?}, got {result}",
        query.case,
        query.rcode
    );
    let answers: Vec<String> = result["answers"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|value| value.as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        answers, query.answers,
        "case {:?}: expected the zone's own records {:?}, got {result}",
        query.case, query.answers
    );
}

/// RULE: the script's here-document writes the shipped program to the machine and the
/// interpreter runs it from there with the argument the script gave it — so the invocation
/// reports `Success`, exit 0 and the one JSON line that program computed out of the DNS of the
/// VPC the node stands in.
#[tokio::test]
async fn a_shipped_program_runs_and_reports_the_line_it_computed() {
    let case = "the shipped-probe table";
    let estate = estate(case, true).await;
    let held = format!("app.{ZONE}");
    let queries = [
        Query {
            case: "the endpoint's address in the first subnet, over a datagram",
            server: ENDPOINT_IPS[0].to_string(),
            protocol: "udp",
            name: held.clone(),
            record_type: "A",
            rcode: "NOERROR",
            answers: vec![RECORD_ADDRESS.to_string()],
        },
        Query {
            case: "the endpoint's address in the second subnet, on a connection",
            server: ENDPOINT_IPS[1].to_string(),
            protocol: "tcp",
            name: held.clone(),
            record_type: "A",
            rcode: "NOERROR",
            answers: vec![RECORD_ADDRESS.to_string()],
        },
        Query {
            case: "the link-local resolver of the VPC",
            server: LINK_LOCAL_RESOLVER.to_string(),
            protocol: "udp",
            name: held.clone(),
            record_type: "A",
            rcode: "NOERROR",
            answers: vec![RECORD_ADDRESS.to_string()],
        },
        Query {
            case: "the VPC's own range plus two, on a connection",
            server: VPC_RANGE_RESOLVER.to_string(),
            protocol: "tcp",
            name: held.clone(),
            record_type: "A",
            rcode: "NOERROR",
            answers: vec![RECORD_ADDRESS.to_string()],
        },
        Query {
            case: "an alias chased to the address it names",
            server: LINK_LOCAL_RESOLVER.to_string(),
            protocol: "udp",
            name: format!("www.{ZONE}"),
            record_type: "A",
            rcode: "NOERROR",
            answers: vec![format!("app.{ZONE}"), RECORD_ADDRESS.to_string()],
        },
        Query {
            case: "a name the zone holds nothing at",
            server: LINK_LOCAL_RESOLVER.to_string(),
            protocol: "udp",
            name: format!("absent.{ZONE}"),
            record_type: "A",
            rcode: "NXDOMAIN",
            answers: Vec::new(),
        },
        Query {
            case: "a name under no zone of the VPC",
            server: LINK_LOCAL_RESOLVER.to_string(),
            protocol: "udp",
            name: "broker.example.com".to_string(),
            record_type: "A",
            rcode: "SERVFAIL",
            answers: Vec::new(),
        },
        Query {
            case: "an address of the VPC nothing answers DNS at",
            server: "10.91.9.9".to_string(),
            protocol: "udp",
            name: held,
            record_type: "A",
            rcode: "TIMEOUT",
            answers: Vec::new(),
        },
    ];

    let asked: Vec<&Query> = queries.iter().collect();

    let results = probed(&estate, case, &asked).await;
    for (query, result) in queries.iter().zip(results.iter()) {
        answered_as(query, result);
    }
}

/// RULE: what the shipped program observes is the data plane itself, so revoking the security
/// group rule that admits the query's protocol into the endpoint denies THAT query — the
/// program reports no answer for it — while the protocol whose rule is still there keeps
/// answering and the VPC's own resolver, which no group gates, answers either way. The
/// invocation itself still succeeds: the script ran, and what it found is its output.
#[tokio::test]
async fn the_shipped_program_reports_what_the_security_group_admits() {
    let case = "the admitted-protocol table";
    let estate = estate(case, true).await;
    let held = format!("app.{ZONE}");
    let over_datagram = Query {
        case: "the datagram query to the endpoint once its rule is revoked",
        server: ENDPOINT_IPS[0].to_string(),
        protocol: "udp",
        name: held.clone(),
        record_type: "A",
        rcode: "TIMEOUT",
        answers: Vec::new(),
    };
    let over_connection = Query {
        case: "the same query on the protocol whose rule is still there",
        server: ENDPOINT_IPS[0].to_string(),
        protocol: "tcp",
        name: held.clone(),
        record_type: "A",
        rcode: "NOERROR",
        answers: vec![RECORD_ADDRESS.to_string()],
    };
    let through_vpc_resolver = Query {
        case: "the VPC's own resolver, which no security group gates",
        server: LINK_LOCAL_RESOLVER.to_string(),
        protocol: "udp",
        name: held,
        record_type: "A",
        rcode: "NOERROR",
        answers: vec![RECORD_ADDRESS.to_string()],
    };

    // With the rule in place the same datagram query IS admitted, which is what makes the
    // revoke below the one thing the two readings differ in.
    let admitted = Query {
        case: "the datagram query with the rule in place",
        server: ENDPOINT_IPS[0].to_string(),
        protocol: "udp",
        name: format!("app.{ZONE}"),
        record_type: "A",
        rcode: "NOERROR",
        answers: vec![RECORD_ADDRESS.to_string()],
    };
    let before = probed(&estate, admitted.case, &[&admitted]).await;
    answered_as(&admitted, &before[0]);

    revoke(&estate.emulator, case, &estate.security_group, "udp").await;

    let asked = [&over_datagram, &over_connection, &through_vpc_resolver];
    let results = probed(&estate, case, &asked).await;
    for (query, result) in asked.iter().zip(results.iter()) {
        answered_as(query, result);
    }
}

/// What a row of the failure table expects on standard error.
enum Diagnostic {
    /// Exactly this text, which is what the guest's own shell wrote.
    Exactly(&'static str),
    /// Text carrying each of these, where the rest of the wording is the interpreter's.
    Carrying(&'static [&'static str]),
}

/// One row of the failure table: the script sent, the status it ends the invocation in, the
/// exit status it ended on, and the diagnostic that accompanies it.
struct FailureCase {
    case: &'static str,
    commands: Vec<&'static str>,
    response_code: i64,
    output: &'static str,
    errors: Diagnostic,
}

/// RULE: a script that ends non-zero is reported as the FAILURE it was — `Status` and
/// `StatusDetails` `Failed`, the status it ended on in `ResponseCode`, and whatever the guest
/// wrote on standard error in `StandardErrorContent` — so a client that branches on the
/// diagnostic or on the code has both, and a failed invocation is never an empty one.
#[tokio::test]
async fn a_failing_script_reports_its_exit_status_and_its_diagnostic() {
    let case = "the failure table";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "shipped-probe-failure-role").await;

    let rows = [
        // A program the guest has none of: the shell's own diagnostic names the command, and
        // the status is the one it answers for a command it could not run.
        FailureCase {
            case: "a program the guest has none of",
            commands: vec!["echo preparing", "s2r-missing-tool"],
            response_code: COULD_NOT_RUN,
            output: "preparing\n",
            errors: Diagnostic::Exactly("sh: s2r-missing-tool: command not found\n"),
        },
        // The same, named by a path rather than by a bare word.
        FailureCase {
            case: "a program named by a path the machine holds nothing at",
            commands: vec!["/opt/probe/s2r-missing-tool"],
            response_code: COULD_NOT_RUN,
            output: "",
            errors: Diagnostic::Exactly(
                "sh: /opt/probe/s2r-missing-tool: command not found\n",
            ),
        },
        // A status the script named ITSELF, with nothing on either stream: the code is what
        // tells a client what happened.
        FailureCase {
            case: "a script that ends on a status of its own",
            commands: vec!["exit 7"],
            response_code: 7,
            output: "",
            errors: Diagnostic::Exactly(""),
        },
        // A shipped program that reports why it failed and ends on its own status: both reach
        // the client.
        FailureCase {
            case: "a shipped program that reports why it failed",
            commands: vec![
                "set -uo pipefail",
                "cat > /tmp/s2r-failing-probe.py <<'EOF'",
                "import sys",
                "sys.stderr.write('probe: no answer from the resolver\\n')",
                "sys.exit(4)",
                "EOF",
                "python3 /tmp/s2r-failing-probe.py",
            ],
            response_code: 4,
            output: "",
            errors: Diagnostic::Exactly("probe: no answer from the resolver\n"),
        },
        // One that RAISED: the traceback is the diagnostic, and the status is the one the
        // interpreter exits with for an uncaught exception.
        FailureCase {
            case: "a shipped program that raised",
            commands: vec![
                "cat > /tmp/s2r-raising-probe.py <<'EOF'",
                "raise RuntimeError('no answer from the resolver')",
                "EOF",
                "python3 /tmp/s2r-raising-probe.py",
            ],
            response_code: RAISED,
            output: "",
            errors: Diagnostic::Carrying(&[
                "Traceback (most recent call last):",
                "RuntimeError: no answer from the resolver",
            ]),
        },
    ];

    for row in &rows {
        let command_id = send(&emulator, row.case, &instance, &row.commands).await;
        finish_due(&emulator, &command_id);
        let answered = finished(&emulator, row.case, &command_id, &instance).await;
        assert_eq!(
            (
                answered["Status"].as_str(),
                answered["StatusDetails"].as_str()
            ),
            (Some("Failed"), Some("Failed")),
            "case {:?}: expected a failed invocation, got {answered}",
            row.case
        );
        assert_eq!(
            answered["ResponseCode"].as_i64(),
            Some(row.response_code),
            "case {:?}: expected the status the script ended on, got {answered}",
            row.case
        );
        assert_eq!(
            answered["StandardOutputContent"].as_str(),
            Some(row.output),
            "case {:?}: expected what the script wrote on standard output, got {answered}",
            row.case
        );
        let errors = answered["StandardErrorContent"].as_str().unwrap_or_default();
        match row.errors {
            Diagnostic::Exactly(expected) => assert_eq!(
                errors, expected,
                "case {:?}: expected {expected:?} on standard error, got {errors:?}",
                row.case
            ),
            Diagnostic::Carrying(markers) => {
                for marker in markers {
                    assert!(
                        errors.contains(marker),
                        "case {:?}: expected standard error to carry {marker:?}, got {errors:?}",
                        row.case
                    );
                }
            }
        }
    }
}
