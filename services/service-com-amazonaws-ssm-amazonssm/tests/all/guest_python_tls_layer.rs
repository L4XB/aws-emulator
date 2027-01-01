// SPDX-License-Identifier: CC0-1.0

//! The TLS LAYER of the standard library the guest's `python3` presents, driven through Run
//! Command the way a client that uses a managed node as an observation point drives it —
//! Systems Manager, Amazon EC2 and IAM on one engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: the interpreter a command's script hands an inline program presents the
//! standard library of the runtime it is, the EXTENSION module its TLS layer is written over
//! (`_ssl`) included — so a program whose first line names it imports and runs, and what it
//! reads off that module is the TLS layer's own. A client that cannot import it is a client
//! that cannot open a TLS connection from inside the VPC at all, whatever the address it was
//! given, so the import is where such a probe either starts or ends.
//!
//! The rows differ along what the rule generalises over: WHICH form the import takes (the
//! recorded probe's own line naming five modules at once, the two modules on their own, a name
//! taken out of the extension, and the extension resolved by name while the program runs), and
//! WHAT the program then reads — the module's identity, the objects the layer is written over,
//! its constants, the randomness calls, the X.509 objects it names and the client context a TLS
//! client builds before it dials.

use serde_json::Value;

use super::ec2_instance_managed_nodes::Emulator;
use super::guest_program_machine_files::last_line;
use super::run_command_in_the_guest::{finish_due, finished, node, send};

/// The here-document delimiter the script hands the interpreter its program on standard input
/// with, which is the form a probe is written in.
const PROGRAM_DELIMITER: &str = "S2R_TLS_PROGRAM_EOF";

/// One program the script runs in the guest, and the one JSON line it is expected to print.
struct ProgramCase {
    case: &'static str,
    program: &'static [&'static str],
    printed: Value,
}

/// The script that hands `program` to the guest's interpreter on standard input: the option
/// line a script of this shape opens with, then the here-document the interpreter reads its
/// program from.
fn program_script(program: &[&str]) -> Vec<String> {
    let mut script = vec![
        "set -uo pipefail".to_string(),
        format!("python3 - <<'{PROGRAM_DELIMITER}'"),
    ];
    script.extend(program.iter().map(|line| (*line).to_string()));
    script.push(PROGRAM_DELIMITER.to_string());
    script
}

/// RULE: the guest's interpreter presents the TLS layer of its standard library AND the
/// extension module that layer is written over, so each program below imports cleanly, ends
/// `Success` with exit 0, and prints the document it computed out of the layer's own objects.
#[tokio::test]
async fn an_inline_program_imports_the_tls_layer_and_its_extension_module() {
    let emulator = Emulator::new();
    let instance = node(&emulator, "the TLS layer table", "guest-tls-layer-role").await;

    let rows = [
        // The recorded in-VPC probe's own first line: five modules named at once, the TLS
        // layer and its extension among them.
        ProgramCase {
            case: "the recorded probe's own import line",
            program: &[
                "import json, socket, ssl, sys, _ssl",
                "print(json.dumps({",
                "    'tls_layer': ssl.__name__,",
                "    'extension': _ssl.__name__,",
                "    'has_sni': bool(_ssl.HAS_SNI),",
                "}))",
            ],
            printed: serde_json::json!({
                "tls_layer": "ssl",
                "extension": "_ssl",
                "has_sni": true,
            }),
        },
        // What a program reads off the extension is the layer's OWN object, not a second one.
        ProgramCase {
            case: "a program that reads the layer through its extension",
            program: &[
                "import json, ssl, _ssl",
                "print(json.dumps({",
                "    'context': _ssl._SSLContext is ssl.SSLContext,",
                "    'error': _ssl.SSLError is ssl.SSLError,",
                "    'cert_required': _ssl.CERT_REQUIRED,",
                "    'version': _ssl.OPENSSL_VERSION == ssl.OPENSSL_VERSION,",
                "}))",
            ],
            printed: serde_json::json!({
                "context": true,
                "error": true,
                // The verification mode `ssl` documents as requiring the peer's certificate.
                "cert_required": 2,
                "version": true,
            }),
        },
        // A name taken out of the extension, which is how the standard library itself reads
        // one: the randomness calls and the X.509 objects the layer names.
        ProgramCase {
            case: "a program that imports names out of the extension",
            program: &[
                "import json",
                "from _ssl import RAND_bytes, RAND_status, txt2obj",
                "print(json.dumps({",
                "    'status': RAND_status(),",
                "    'bytes': len(RAND_bytes(16)),",
                "    'server_auth': txt2obj('1.3.6.1.5.5.7.3.1')[1],",
                "}))",
            ],
            printed: serde_json::json!({
                "status": 1,
                "bytes": 16,
                // The short name of the extended key usage that identifier names.
                "server_auth": "serverAuth",
            }),
        },
        // The whole point of the layer being there: a TLS client built in the guest, up to the
        // socket it would dial the broker's endpoint with.
        ProgramCase {
            case: "a program that builds the client context a TLS client dials with",
            program: &[
                "import importlib, json, socket, ssl",
                "extension = importlib.import_module('_ssl')",
                "context = ssl.create_default_context()",
                "wrapped = context.wrap_socket(socket.socket(), server_hostname='broker.example')",
                "print(json.dumps({",
                "    'resolved': extension.__name__,",
                "    'check_hostname': context.check_hostname,",
                "    'verify_mode': int(context.verify_mode),",
                "    'wrapped': type(wrapped).__name__,",
                "}))",
            ],
            printed: serde_json::json!({
                "resolved": "_ssl",
                // `create_default_context()` verifies the peer and checks the host name.
                "check_hostname": true,
                "verify_mode": 2,
                "wrapped": "SSLSocket",
            }),
        },
    ];

    for row in &rows {
        let script = program_script(row.program);
        let lines: Vec<&str> = script.iter().map(String::as_str).collect();
        let command_id = send(&emulator, row.case, &instance, &lines).await;
        finish_due(&emulator, &command_id);
        let answered = finished(&emulator, row.case, &command_id, &instance).await;
        assert_eq!(
            (
                answered["Status"].as_str(),
                answered["ResponseCode"].as_i64()
            ),
            (Some("Success"), Some(0)),
            "case {:?}: the program must import and run to its end, got {answered}",
            row.case
        );
        let written = answered["StandardOutputContent"]
            .as_str()
            .unwrap_or_default();
        let document: Value = serde_json::from_str(last_line(written)).unwrap_or_else(|failed| {
            panic!(
                "case {:?}: expected one JSON line from the program, got {written:?} with \
                 {:?}: {failed}",
                row.case,
                answered["StandardErrorContent"].as_str().unwrap_or_default()
            )
        });
        assert_eq!(
            document, row.printed,
            "case {:?}: expected the layer's own values {}, got {document}",
            row.case, row.printed
        );
    }
}

/// RULE: a program of the guest reads a CERTIFICATE's own fields off it — the alternative
/// names among them — through the extension call the standard library publishes for that
/// (`_ssl._test_decode_cert`), because a client that verifies nothing is reported no parsed
/// certificate by its session and has the certificate's bytes alone to go on. That is exactly
/// the position an in-VPC probe of a published endpoint's TLS identity is in: it reads the
/// certificate presented there and matches the names it carries against the host it dialled, so
/// a guest that cannot read those names can reach no verdict about any endpoint.
///
/// The certificate decoded is the one every address of this emulator presents, so what the
/// program prints can be held against the names that certificate really carries.
#[tokio::test]
async fn a_program_reads_a_certificates_alternative_names_through_the_extension() {
    let case = "the certificate a published address presents";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-tls-certificate-role").await;
    let pem = emulator_server::TlsCertificateAuthority::for_this_process().pem();

    // The program carries the certificate itself, writes it where a program of this machine
    // writes a file, and reads its fields back off that file — which is what the extension
    // call takes.
    let mut program = vec![
        "import json, ssl, _ssl".to_string(),
        "pem = '''".to_string(),
    ];
    program.extend(pem.lines().map(str::to_string));
    program.push("'''".to_string());
    program.extend(
        [
            "path = '/tmp/presented.pem'",
            "open(path, 'w').write(pem.strip() + '\\n')",
            "fields = _ssl._test_decode_cert(path)",
            "names = [value for kind, value in fields.get('subjectAltName', ()) if kind == 'DNS']",
            "print(json.dumps({",
            "    'dns': sorted(names),",
            "    'subject': bool(fields.get('subject')),",
            "    'decoded': _ssl._test_decode_cert(path) == fields,",
            "}))",
        ]
        .iter()
        .map(|line| (*line).to_string()),
    );
    let script = program_script(
        &program
            .iter()
            .map(String::as_str)
            .collect::<Vec<&str>>(),
    );
    let lines: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(&emulator, case, &instance, &lines).await;
    finish_due(&emulator, &command_id);
    let answered = finished(&emulator, case, &command_id, &instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64()
        ),
        (Some("Success"), Some(0)),
        "case {case:?}: the program must import and run to its end, got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let document: Value = serde_json::from_str(last_line(written)).unwrap_or_else(|failed| {
        panic!(
            "case {case:?}: expected one JSON line from the program, got {written:?} with {:?}: \
             {failed}",
            answered["StandardErrorContent"].as_str().unwrap_or_default()
        )
    });
    // The loopback zone is the name this emulator's own certificate carries for the interface
    // its listeners are bound on, which is the host its published addresses name.
    let dns: Vec<&str> = document["dns"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .map(|name| name.as_str().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        dns.contains(&service_common::data_plane_addressing::LOOPBACK_ZONE),
        "case {case:?}: expected the names the presented certificate carries, got {document}"
    );
    assert_eq!(
        (document["subject"].as_bool(), document["decoded"].as_bool()),
        (Some(true), Some(true)),
        "case {case:?}: expected the certificate's own fields, read the same way each time, got \
         {document}"
    );
}
