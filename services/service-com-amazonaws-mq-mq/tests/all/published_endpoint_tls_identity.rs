// SPDX-License-Identifier: CC0-1.0

//! The addresses a RUNNING broker PUBLISHES, as a client of this emulator reaches them.
//!
//! RULE: every address a control plane publishes for a resource served over TLS — a wire
//! endpoint, a console URL — names a socket this emulator has open: a client of this emulator
//! opens a connection to the address AS PUBLISHED, completes the TLS handshake the scheme
//! promises, and is presented a certificate whose subjectAltName names the very host the
//! address carries (exactly, or as a wildcard standing for its left-most label, RFC 6125). A
//! published address nothing answers at, or one whose certificate names some other host, fails
//! a client twice over: the connection is refused, or the identity check the client makes
//! against the host it was told to dial rejects what it reached.
//!
//! WHO reaches it that way is not only a client of the host. A program running on a machine
//! THIS EMULATOR stood up — an instance in the broker's own VPC — holds no host socket at all
//! and reaches a data plane through the register of the planes this emulator has opened
//! (`service_common::dialable_data_planes`), so a broker whose published address is absent
//! from that register publishes an address such a client is REFUSED at however faithfully the
//! socket itself answers. These cases therefore dial each published address exactly as that
//! client does: through the register, by the host and port the control plane published.
//!
//! The rows span the engines a broker runs — which decides how many endpoints it publishes and
//! which wire is answered on them — and, within each, every published endpoint and the console
//! URL, which are the addresses a `BrokerInstance` carries.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::dialable_data_planes::DialablePlanes;
use x509_cert::der::Decode as _;
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::SubjectAltName;

use service_com_amazonaws_mq_mq::state::BROKER_STATE_RUNNING;

use crate::activemq_data_plane::authority_of;
use crate::broker_lifecycle::{create_body, string_at, Mq};
use crate::broker_restart::poll_until_state;
use crate::rabbitmq_data_plane::AcceptTheEmulatorsCertificate;

/// The object identifier of the `subjectAltName` extension, RFC 5280 section 4.2.1.6.
const SUBJECT_ALT_NAME_OID: &str = "2.5.29.17";

/// The user every broker in this suite is created with.
const USERNAME: &str = "mq-identity-user";

/// That user's password.
const PASSWORD: &str = "Str0ng-Identity-Pass";

/// One engine a broker runs: how a broker of it is created, and how many endpoints such a
/// broker publishes (the Developer Guide's endpoint table per engine — five protocols for
/// ActiveMQ, one for RabbitMQ).
struct Engine {
    case: &'static str,
    engine_type: &'static str,
    engine_version: &'static str,
    host_instance_type: &'static str,
    endpoints: usize,
}

/// The engines a broker of this emulator runs, with the endpoint count each publishes.
const ENGINES: &[Engine] = &[
    Engine {
        case: "an ActiveMQ broker",
        engine_type: "ACTIVEMQ",
        engine_version: "5.18",
        host_instance_type: "mq.t3.micro",
        endpoints: 5,
    },
    Engine {
        case: "a RabbitMQ broker",
        engine_type: "RABBITMQ",
        engine_version: "3.13",
        host_instance_type: "mq.m5.large",
        endpoints: 1,
    },
];

/// Create one broker of `engine` and answer its id.
async fn create(mq: &Mq, engine: &Engine, name: &str) -> String {
    let mut body = create_body(name);
    body["engineType"] = json!(engine.engine_type);
    body["engineVersion"] = json!(engine.engine_version);
    body["deploymentMode"] = json!("SINGLE_INSTANCE");
    body["hostInstanceType"] = json!(engine.host_instance_type);
    body["publiclyAccessible"] = json!(false);
    body["users"] = json!([{ "username": USERNAME, "password": PASSWORD }]);
    let (status, created) = mq.create_broker(body).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200 from create, got {status} {created:?}",
        engine.case
    );
    string_at(&created, "/brokerId")
}

/// Every address the one instance a RUNNING broker reports carries: its console URL first,
/// then each wire endpoint in the order they are published.
fn published_addresses(case: &str, described: &Value) -> Vec<String> {
    let instance = described
        .pointer("/brokerInstances/0")
        .cloned()
        .unwrap_or(Value::Null);
    let console = string_at(&instance, "/consoleURL");
    let endpoints: Vec<String> = instance
        .pointer("/endpoints")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| row.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        console.starts_with("https://"),
        "case {case:?}: a RUNNING broker publishes an https console URL, got {instance:?}"
    );
    let mut addresses = vec![console];
    addresses.extend(endpoints);
    addresses
}

/// The subjectAltName dNSName entries the certificate `der` carries, in the order it lists
/// them; none for a certificate carrying no such extension.
///
/// Read here with the X.509 reader this workspace parses certificates with, independently of
/// the reading the service publishes its host from, so what is compared is the certificate
/// really presented on the connection.
fn certificate_dns_names(case: &str, der: &[u8]) -> Vec<String> {
    let certificate = x509_cert::Certificate::from_der(der)
        .unwrap_or_else(|error| panic!("case {case:?}: expected a DER certificate, got {error}"));
    let Some(carried) = certificate
        .tbs_certificate
        .extensions
        .iter()
        .flatten()
        .find(|extension| extension.extn_id.to_string() == SUBJECT_ALT_NAME_OID)
    else {
        return Vec::new();
    };
    SubjectAltName::from_der(carried.extn_value.as_bytes())
        .unwrap_or_else(|error| panic!("case {case:?}: expected a DER subjectAltName: {error}"))
        .0
        .iter()
        .filter_map(|name| match name {
            GeneralName::DnsName(dns) => Some(dns.to_string()),
            _ => None,
        })
        .collect()
}

/// Whether `name` — a dNSName a certificate carries — identifies the host `host`, as RFC 6125
/// section 6.4 has a client match one: the same name, case-insensitively, or a wildcard in the
/// left-most label standing for that whole label.
fn identifies(name: &str, host: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if name == host {
        return true;
    }
    match name.strip_prefix("*.") {
        // The wildcard stands for the whole left-most label and for one label only, so the
        // rest of the host has to be the rest of the name and the label itself non-empty.
        Some(rest) => host
            .split_once('.')
            .is_some_and(|(label, tail)| !label.is_empty() && tail == rest),
        None => false,
    }
}

/// Open a connection to the published address `address` the way a client of this emulator
/// does, complete the TLS handshake its scheme promises, and answer the certificate the
/// address presented.
async fn presented_certificate(
    case: &str,
    planes: &DialablePlanes,
    host: &str,
    port: u16,
) -> Vec<u8> {
    let dialed = planes.dialable(host, port).unwrap_or_else(|| {
        panic!(
            "case {case:?}: a client of this emulator must reach the published address \
             {host}:{port}, but this emulator has no plane open there"
        )
    });
    let conn = dialed
        .plane
        .dial(None)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {host}:{port} must accept a connection, got {error}"));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .expect("the provider supports the default protocol versions")
        .dangerous()
        // The certificate is what is under test, so it is READ rather than verified: the
        // names it carries are then matched against the published host here.
        .with_custom_certificate_verifier(Arc::new(AcceptTheEmulatorsCertificate(provider)))
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let server_name =
        rustls::pki_types::ServerName::try_from("localhost").expect("localhost is a name");
    let tls = connector.connect(server_name, conn).await.unwrap_or_else(|error| {
        panic!(
            "case {case:?}: {host}:{port} must complete the TLS handshake its scheme promises, \
             got {error}"
        )
    });
    let presented = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|chain| chain.first().cloned())
        .unwrap_or_else(|| {
            panic!("case {case:?}: {host}:{port} must present a certificate, got none")
        });
    presented.as_ref().to_vec()
}

/// RULE: every address a RUNNING broker publishes is one a client of this emulator opens a
/// connection to as published, completes the TLS handshake on, and is presented a certificate
/// naming the published host by.
#[tokio::test]
async fn every_published_address_answers_tls_under_the_host_it_publishes() {
    let mq = Mq::new("us-west-2");
    let planes = DialablePlanes::of(&**mq.engine()).expect("the engine vends the register");

    // Every broker is created first and polled afterwards: the move to RUNNING is owed by
    // the clock, so the brokers come due together rather than one after another.
    let mut brokers: Vec<(&Engine, String)> = Vec::new();
    for engine in ENGINES {
        let name = format!("identity-{}", engine.engine_type.to_lowercase());
        brokers.push((engine, create(&mq, engine, &name).await));
    }

    for (engine, broker_id) in &brokers {
        let described = poll_until_state(&mq, broker_id, BROKER_STATE_RUNNING).await;
        let addresses = published_addresses(engine.case, &described);
        assert_eq!(
            addresses.len(),
            engine.endpoints + 1,
            "case {:?}: expected the console URL and one endpoint per protocol, got \
             {addresses:?}",
            engine.case
        );
        for address in &addresses {
            let case = format!("{} at {address}", engine.case);
            let (host, port) = authority_of(&case, address);
            let der = presented_certificate(&case, &planes, &host, port).await;
            let names = certificate_dns_names(&case, &der);
            assert!(
                names.iter().any(|name| identifies(name, &host)),
                "case {case:?}: the certificate presented must name the published host \
                 {host:?}, got {names:?}"
            );
        }
    }
}

/// RULE (the other half of the same one): an address is published for as long as the resource
/// is — a broker that has been deleted publishes nothing and answers nowhere, so the addresses
/// it held are withdrawn from what a client of this emulator can reach.
#[tokio::test]
async fn a_deleted_brokers_published_addresses_answer_nowhere() {
    let mq = Mq::new("eu-west-1");
    let planes = DialablePlanes::of(&**mq.engine()).expect("the engine vends the register");
    let engine = &ENGINES[0];
    let broker_id = create(&mq, engine, "identity-deleted").await;
    let described = poll_until_state(&mq, &broker_id, BROKER_STATE_RUNNING).await;
    let addresses = published_addresses(engine.case, &described);

    let held: Vec<(String, u16)> = addresses
        .iter()
        .map(|address| authority_of("a running broker", address))
        .collect();
    for (host, port) in &held {
        assert!(
            planes.dialable(host, *port).is_some(),
            "case \"a running broker\": expected {host}:{port} to be reachable while the broker \
             is running"
        );
    }

    let (status, deleted) = mq
        .call(
            "DELETE",
            &format!("/v1/brokers/{broker_id}"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from the delete, got {status} {deleted:?}"
    );
    // The sockets close with the record, so the addresses are withdrawn from the register
    // with them; the CONDITION is waited for rather than a span timed, and the deadline is
    // generous so a loaded host cannot fail the case.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    for (host, port) in &held {
        loop {
            if planes.dialable(host, *port).is_none() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case \"a deleted broker\": expected {host}:{port} to answer nowhere once the \
                 broker is deleted"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
}
