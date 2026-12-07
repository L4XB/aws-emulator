// SPDX-License-Identifier: CC0-1.0

//! WHICH CERTIFICATE a viewer is presented at the address a distribution publishes, when it
//! asks for one of that distribution's ALTERNATE DOMAIN NAMES.
//!
//! RULE under test: **the edge terminates a viewer's TLS under the certificate the
//! distribution's `ViewerCertificate` names, for the names that certificate covers.**
//! `ViewerCertificate$ACMCertificateArn` is "the Amazon Resource Name (ARN) of the ACM
//! certificate", `SSLSupportMethod` `sni-only` means viewers reach the distribution by "the
//! domain name that you specify in the `Aliases` element" and send that name in the handshake,
//! and a certificate is accepted for an alternate domain name only when it "validates your
//! authorization to use the domain name"
//! (`smithy_query(query="shape", shape="ViewerCertificate")`). A client verifies the name it
//! asked for against the certificate it is answered with, so a viewer of an alternate domain
//! name is served exactly when the certificate the configuration named is the one presented —
//! under anything else that name is reachable by nobody, whatever the control plane reports.
//!
//! The certificate itself is Certificate Manager's resource, so this suite mounts that service
//! beside CloudFront on ONE engine and brings each row's certificate in through its own
//! `ImportCertificate`, built from real X.509 material (`rcgen`): the leaf the edge presents is
//! then one a client really imported, and the client below trusts nothing but the authority
//! that signed it.
//!
//! The rows span what the rule generalises over — the NAMES the certificate covers and the one
//! the viewer asks for: a certificate for exactly the one alternate domain name; a certificate
//! covering two, asked for by the SECOND of them (so nothing passes by presenting the first
//! name's certificate for every hello); and a WILDCARD certificate, asked for by a label
//! beneath it. Each row then drives both outcomes of the private-content gate the issue's
//! composition puts behind that certificate, over the very session the certificate terminated:
//! an unsigned request is CloudFront's own `403`/`MissingKey` error document, and the same
//! object under a canned-policy signature is the origin's `200`.
//!
//! Two further cases hold the surrounding behaviour: a viewer asking for a name the
//! distribution is NOT served on still gets no session at all, and a viewer that dials the
//! published address itself — asking for no name — is still served under the emulator's own
//! certificate, which is what every address of this service was served under before.
//!
//! The signer, the key group and the served origin are [`crate::edge_signed_access`]'s, the
//! router harness and the dialled address [`crate::distribution_lifecycle`]'s — reused rather
//! than copied.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::distribution_lifecycle::{
    awaited_deployment, call, create_distribution, edge_listener_authority, API_VERSION, HOST,
};
use crate::edge_signed_access::{
    canned_policy, canned_query, create_key_group, far_future, upload_public_key, Signer,
    CACHING_DISABLED,
};

/// The Region the Certificate Manager client below signs for: "CloudFront only supports ACM
/// certificates in the US East (N. Virginia) Region (`us-east-1`)"
/// (`ViewerCertificate$ACMCertificateArn`), so a certificate CloudFront may present at all is
/// minted there.
const REGION: &str = "us-east-1";

/// The origin every row points at: this service's own control-plane endpoint, an address this
/// emulator SERVES, whose `/2020-05-31/distribution` answers a `DistributionList`. An admitted
/// request is therefore the origin's own `200` and its own bytes.
const SERVED_ORIGIN: &str = HOST;

/// The viewer path the served origin answers, which the signed row is signed for.
const SERVED_PATH: &str = "/2020-05-31/distribution";

/// A fragment of the ORIGIN's own answer: an answer carrying it came from the origin.
const ORIGIN_BYTES: &str = "DistributionList";

/// The element CloudFront's error document carries for a request that named no key at all.
const MISSING_KEY: &str = "<Code>MissingKey</Code>";

/// How long one dial, handshake and exchange on the published address may take.
///
/// Deliberately far past what any of it needs: the address is a listener of this same process,
/// on a machine that may be busy with every other test of this workspace. What a case asserts
/// is WHAT was served, never how quickly, so this exists only to end a dial nothing answers.
const EXCHANGE_DEADLINE: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------
// The emulator and the certificates
// ---------------------------------------------------------------------------

/// CloudFront and Certificate Manager over ONE shared engine, with the engine beside them: the
/// address a viewer dials is the listener this service opened for the distribution, which no
/// modelled member carries ([`edge_listener_authority`]).
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self {
            router,
            callback,
            engine,
        }
    }

    /// The Certificate Manager client, over the in-process callback.
    fn acm(&self) -> aws_sdk_acm::Client {
        let config = aws_sdk_acm::Config::builder()
            .behavior_version(aws_sdk_acm::config::BehaviorVersion::latest())
            .region(aws_sdk_acm::config::Region::new(REGION))
            .endpoint_url(format!("https://acm.{REGION}.amazonaws.com"))
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(aws_sdk_acm::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_acm::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_acm::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_acm::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_acm::Client::from_conf(config)
    }

    /// Bring `minted` into Certificate Manager through its own `ImportCertificate` and report
    /// the ARN it stored the certificate under — the value `ACMCertificateArn` names.
    async fn import(&self, case: &str, minted: &Minted) -> String {
        let imported = self
            .acm()
            .import_certificate()
            .certificate(aws_smithy_types::Blob::new(
                minted.certificate_pem.clone().into_bytes(),
            ))
            .private_key(aws_smithy_types::Blob::new(
                minted.private_key_pem.clone().into_bytes(),
            ))
            .certificate_chain(aws_smithy_types::Blob::new(
                minted.chain_pem.clone().into_bytes(),
            ))
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case}: importing the certificate: {error:?}"));
        imported
            .certificate_arn()
            .unwrap_or_else(|| panic!("case {case}: the import reports the ARN it stored"))
            .to_string()
    }
}

/// One certificate authority, so a row's material carries a CHAIN the client below can trust.
struct Authority {
    certificate: rcgen::Certificate,
    key: rcgen::KeyPair,
}

/// A real CA certificate for `zone`, generated here.
fn authority(zone: &str) -> Authority {
    let key = rcgen::KeyPair::generate().expect("a key pair");
    let mut params = rcgen::CertificateParams::new(vec![format!("authority.{zone}")])
        .expect("certificate parameters");
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    params.key_usages = vec![
        rcgen::KeyUsagePurpose::KeyCertSign,
        rcgen::KeyUsagePurpose::CrlSign,
        rcgen::KeyUsagePurpose::DigitalSignature,
    ];
    let certificate = params.self_signed(&key).expect("a self-signed CA");
    Authority { certificate, key }
}

/// The material one row imports: the leaf, the key that matches it and the authority's own
/// certificate, which is the chain the leaf is sent with.
struct Minted {
    certificate_pem: String,
    private_key_pem: String,
    chain_pem: String,
}

/// A real leaf covering `names`, signed by `signer`, whose subject common name is the first of
/// those names — the shape of a certificate issued for a host.
fn mint(names: &[String], signer: &Authority) -> Minted {
    let key = rcgen::KeyPair::generate().expect("a key pair");
    let mut params = rcgen::CertificateParams::new(names.to_vec()).expect("certificate parameters");
    let mut subject = rcgen::DistinguishedName::new();
    subject.push(
        rcgen::DnType::CommonName,
        names.first().expect("a certificate covers a name").clone(),
    );
    params.distinguished_name = subject;
    let certificate = params
        .signed_by(&key, &signer.certificate, &signer.key)
        .expect("a leaf signed by the authority");
    Minted {
        certificate_pem: certificate.pem(),
        private_key_pem: key.serialize_pem(),
        chain_pem: signer.certificate.pem(),
    }
}

/// The leaf `pem` frames, as the DER a TLS peer sends it as.
fn leaf_der(case: &str, pem: &str) -> Vec<u8> {
    use rustls::pki_types::pem::PemObject as _;

    rustls::pki_types::CertificateDer::from_pem_slice(pem.as_bytes())
        .unwrap_or_else(|error| panic!("case {case}: the material must be PEM certificates: {error}"))
        .as_ref()
        .to_vec()
}

/// The client-side TLS configuration a row dials with: the authority that signed its
/// certificate as the ONLY trust anchor.
///
/// A real verification rather than an accept-everything verifier, because that is the rule: an
/// edge presenting anything else, or presenting it for another name, fails the handshake here —
/// which is exactly what a viewer of an alternate domain name does.
fn trusting(case: &str, chain_pem: &str) -> Arc<rustls::ClientConfig> {
    use rustls::pki_types::pem::PemObject as _;

    let anchor = rustls::pki_types::CertificateDer::from_pem_slice(chain_pem.as_bytes())
        .unwrap_or_else(|error| panic!("case {case}: the chain must be PEM certificates: {error}"));
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(anchor)
        .unwrap_or_else(|error| panic!("case {case}: the chain must be a trust anchor: {error}"));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    Arc::new(
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("the provider supports the default protocol versions")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

// ---------------------------------------------------------------------------
// The viewer
// ---------------------------------------------------------------------------

/// What one exchange on the published address observed: the leaf the edge presented and the
/// whole answer it sent.
struct Served {
    leaf: Vec<u8>,
    answer: String,
}

/// The port of the address this emulator opened for a distribution, which is the port a client
/// on this machine dials on loopback.
fn dialled_port(case: &str, authority: &str) -> u16 {
    authority
        .parse::<SocketAddr>()
        .unwrap_or_else(|error| {
            panic!("case {case}: the opened address {authority} is no address: {error}")
        })
        .port()
}

/// Dial the published address, complete a handshake asking for `server_name`, send `request`
/// and read the answer.
///
/// Blocking on purpose: a viewer handed an alternate domain name is a socket client, and this
/// is the `rustls` client that speaks to one. The dial names the LOOPBACK interface and takes
/// only the port from the address this emulator opened — a client is TOLD where the name
/// resolves, the one thing a test cannot ask of the host it runs on — so nothing here opens a
/// connection to anywhere else.
fn exchange(
    port: u16,
    server_name: String,
    trust: Arc<rustls::ClientConfig>,
    request: String,
) -> Result<Served, String> {
    let asked_for = rustls::pki_types::ServerName::try_from(server_name.clone())
        .map_err(|error| format!("{server_name} is no server name: {error}"))?;
    let connection = rustls::ClientConnection::new(trust, asked_for)
        .map_err(|error| format!("no TLS client could be built: {error}"))?;
    let socket = std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("the published address refused a connection: {error}"))?;
    socket
        .set_read_timeout(Some(EXCHANGE_DEADLINE))
        .and_then(|()| socket.set_write_timeout(Some(EXCHANGE_DEADLINE)))
        .map_err(|error| format!("the connection could not be bounded: {error}"))?;
    let mut stream = rustls::StreamOwned::new(connection, socket);
    // The handshake runs here, so a certificate this client does not accept is this error.
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("the request was not served: {error}"))?;
    let leaf = stream
        .conn
        .peer_certificates()
        .and_then(|chain| chain.first().map(|leaf| leaf.as_ref().to_vec()))
        .ok_or_else(|| "the edge presented no certificate".to_string())?;
    let mut answer = Vec::new();
    // A connection the server closes after its answer reaches end of file, which is what
    // `Connection: close` asks for; anything already read is the answer.
    if let Err(error) = stream.read_to_end(&mut answer) {
        if answer.is_empty() {
            return Err(format!("the answer was not read: {error}"));
        }
    }
    Ok(Served {
        leaf,
        answer: String::from_utf8_lossy(&answer).to_string(),
    })
}

/// [`exchange`] run off the runtime's workers — the listener it addresses is a task of this
/// same runtime, so it is served while this call waits.
async fn dialled(
    port: u16,
    server_name: &str,
    trust: &Arc<rustls::ClientConfig>,
    request: String,
) -> Result<Served, String> {
    let name = server_name.to_string();
    let trust = Arc::clone(trust);
    ::tokio::task::spawn_blocking(move || exchange(port, name, trust, request))
        .await
        .unwrap_or_else(|error| Err(format!("the client did not run: {error}")))
}

/// One viewer request on the session: `target` under the host `host`, closing the connection
/// after the answer so the read ends.
fn request_text(host: &str, target: &str) -> String {
    format!("GET {target} HTTP/1.1\r\nHost: {host}\r\nAccept: */*\r\nConnection: close\r\n\r\n")
}

/// The status code of an HTTP/1.1 answer's status line.
fn status_of(case: &str, answer: &str) -> u16 {
    answer
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case}: no status line in {answer:?}"))
}

// ---------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------

/// One row: the zone it works in, the alternate domain names the distribution claims, the names
/// the certificate covers, and the one name the viewer asks for.
struct Row {
    case: &'static str,
    zone: &'static str,
    /// The labels of the zone the configuration claims as its `Aliases`.
    alias_labels: &'static [&'static str],
    /// The names the imported certificate carries, as labels of that same zone — `*` being the
    /// wildcard one label above it.
    certificate_labels: &'static [&'static str],
    /// The label the viewer asks for in its handshake, which has to be one of the aliases.
    asks_for: &'static str,
}

/// The table: the names a certificate covers against the name a viewer asks for.
const ROWS: &[Row] = &[
    Row {
        case: "a certificate for exactly the one alternate domain name",
        zone: "cf-viewer-one.example.com",
        alias_labels: &["edge"],
        certificate_labels: &["edge"],
        asks_for: "edge",
    },
    Row {
        case: "a certificate covering two alternate domain names, asked for by the second",
        zone: "cf-viewer-two.example.com",
        alias_labels: &["first", "second"],
        certificate_labels: &["first", "second"],
        asks_for: "second",
    },
    Row {
        case: "a wildcard certificate, asked for by a label beneath it",
        zone: "cf-viewer-wild.example.com",
        alias_labels: &["host"],
        certificate_labels: &["*"],
        asks_for: "host",
    },
];

/// A host of a row's zone: `*` is the wildcard one label above it, anything else that label of
/// it.
fn host(zone: &str, label: &str) -> String {
    match label {
        "*" => format!("*.{zone}"),
        label => format!("{label}.{zone}"),
    }
}

/// The `DistributionConfig` a row stands up: the aliases it claims, the certificate it names,
/// and a default behaviour whose `TrustedKeyGroups` make a signature the only way through.
fn config_xml(reference: &str, aliases: &[String], certificate_arn: &str, key_group: &str) -> String {
    let items: String = aliases
        .iter()
        .map(|alias| format!("<CNAME>{alias}</CNAME>"))
        .collect();
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Aliases><Quantity>{}</Quantity><Items>{items}</Items></Aliases>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>primary</Id><DomainName>{SERVED_ORIGIN}</DomainName>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <TrustedKeyGroups><Enabled>true</Enabled><Quantity>1</Quantity>\
         <Items><KeyGroup>{key_group}</KeyGroup></Items></TrustedKeyGroups>\
         <ViewerProtocolPolicy>https-only</ViewerProtocolPolicy>\
         <AllowedMethods><Quantity>2</Quantity>\
         <Items><Method>GET</Method><Method>HEAD</Method></Items></AllowedMethods>\
         <CachePolicyId>{CACHING_DISABLED}</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>the viewer certificate for {reference}</Comment>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>true</Enabled>\
         <ViewerCertificate><ACMCertificateArn>{certificate_arn}</ACMCertificateArn>\
         <SSLSupportMethod>sni-only</SSLSupportMethod>\
         <MinimumProtocolVersion>TLSv1.2_2021</MinimumProtocolVersion></ViewerCertificate>\
         </DistributionConfig>",
        aliases.len()
    )
}

/// What one row stood up: the distribution, the address this emulator opened for it, the names
/// it is served on and the material it must present.
struct Stood {
    case: &'static str,
    port: u16,
    asked_for: String,
    uncovered: String,
    leaf: Vec<u8>,
    trust: Arc<rustls::ClientConfig>,
}

/// The whole rule over the table: a viewer asking for an alternate domain name is answered
/// under the certificate the `ViewerCertificate` named, and the private-content gate behind it
/// then decides the request on that very session.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_alternate_domain_name_is_served_under_the_certificate_its_configuration_names() {
    let emulator = Emulator::new();
    let router = &emulator.router;

    // The signer whose public half the rows' key groups trust, uploaded once: WHICH key is
    // trusted is not what these rows vary.
    let signer = Signer::generate();
    let key = upload_public_key(router, "viewer-certificate-signer", &signer).await;
    let (group, _etag) = create_key_group(router, "viewer-certificate", &[key.as_str()]).await;

    let mut stood_up: Vec<Stood> = Vec::new();
    for row in ROWS {
        let aliases: Vec<String> = row
            .alias_labels
            .iter()
            .map(|label| host(row.zone, label))
            .collect();
        let covered: Vec<String> = row
            .certificate_labels
            .iter()
            .map(|label| host(row.zone, label))
            .collect();
        let authority = authority(row.zone);
        let minted = mint(&covered, &authority);
        let certificate_arn = emulator.import(row.case, &minted).await;
        let created = create_distribution(
            router,
            &config_xml(row.case, &aliases, &certificate_arn, &group),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {}: the distribution must be created, got {} with {}",
            row.case, created.status, created.raw
        );
        let id = created
            .root()
            .find_text("Id")
            .unwrap_or_else(|| panic!("case {}: the create reports an id", row.case))
            .to_string();
        awaited_deployment(router, row.case, &id).await;
        // The distribution reports the certificate it was given, so the certificate the edge
        // presents below is the one every read of the configuration names.
        let read = call(
            router,
            "GET",
            &format!("/{API_VERSION}/distribution/{id}/config"),
            None,
            None,
        )
        .await;
        let reported = read
            .root()
            .find_text("ACMCertificateArn")
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            reported, certificate_arn,
            "case {}: expected the stored configuration to name {certificate_arn}, got \
             {reported:?} in {}",
            row.case, read.raw
        );
        let authority_address = edge_listener_authority(&emulator.engine, row.case, &id);
        stood_up.push(Stood {
            case: row.case,
            port: dialled_port(row.case, &authority_address),
            asked_for: host(row.zone, row.asks_for),
            uncovered: host(row.zone, "elsewhere"),
            leaf: leaf_der(row.case, &minted.certificate_pem),
            trust: trusting(row.case, &minted.chain_pem),
        });
    }

    for stood in &stood_up {
        let case = stood.case;
        let asked_for = &stood.asked_for;

        // 1. The unsigned request: the certificate the configuration named, and CloudFront's
        //    own refusal of a request that carries no key.
        let unsigned = dialled(
            stood.port,
            asked_for,
            &stood.trust,
            request_text(asked_for, SERVED_PATH),
        )
        .await
        .unwrap_or_else(|error| panic!("case {case} (an unsigned request): {error}"));
        assert_eq!(
            unsigned.leaf, stood.leaf,
            "case {case} (an unsigned request): the edge must present the certificate the \
             ViewerCertificate names, byte for byte"
        );
        let status = status_of(case, &unsigned.answer);
        assert_eq!(
            status, 403,
            "case {case} (an unsigned request): expected 403, got {status} in {:?}",
            unsigned.answer
        );
        assert!(
            unsigned.answer.contains(MISSING_KEY),
            "case {case} (an unsigned request): expected the error document to carry \
             {MISSING_KEY}, got {:?}",
            unsigned.answer
        );
        assert!(
            !unsigned.answer.contains(ORIGIN_BYTES),
            "case {case} (an unsigned request): a refusal carries none of the origin's bytes, \
             got {:?}",
            unsigned.answer
        );

        // 2. The same object under a canned-policy signature written for the alternate domain
        //    name: the origin's own answer, on a session the same certificate terminated.
        let expires = far_future();
        let resource = format!("https://{asked_for}{SERVED_PATH}");
        let signature = signer.sign(&canned_policy(&resource, expires));
        let target = format!(
            "{SERVED_PATH}?{}",
            canned_query(expires, &signature, &key)
        );
        let signed = dialled(
            stood.port,
            asked_for,
            &stood.trust,
            request_text(asked_for, &target),
        )
        .await
        .unwrap_or_else(|error| panic!("case {case} (a signed request): {error}"));
        assert_eq!(
            signed.leaf, stood.leaf,
            "case {case} (a signed request): the edge must present the certificate the \
             ViewerCertificate names, byte for byte"
        );
        let status = status_of(case, &signed.answer);
        assert_eq!(
            status, 200,
            "case {case} (a signed request): expected the origin's 200, got {status} in {:?}",
            signed.answer
        );
        assert!(
            signed.answer.contains(ORIGIN_BYTES),
            "case {case} (a signed request): expected the origin's own bytes, got {:?}",
            signed.answer
        );

        // 3. A name this distribution is not served on: no certificate of this address covers
        //    it, so there is no session to answer anything on.
        let refused = dialled(
            stood.port,
            &stood.uncovered,
            &stood.trust,
            request_text(&stood.uncovered, SERVED_PATH),
        )
        .await;
        assert!(
            refused.is_err(),
            "case {case} (a name the distribution is not served on): expected no session, got \
             an answer"
        );
    }
}

/// The address a distribution publishes still answers a viewer that asks for NO name — a client
/// that dials the address itself rather than a domain — under the emulator's own certificate:
/// naming a `ViewerCertificate` adds a certificate for the alternate domain names, it does not
/// take the published address away.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_published_address_still_answers_a_viewer_that_asks_for_no_name() {
    let case = "a viewer dialling the published address itself";
    let emulator = Emulator::new();
    let router = &emulator.router;

    let signer = Signer::generate();
    let key = upload_public_key(router, "viewer-certificate-address-signer", &signer).await;
    let (group, _etag) =
        create_key_group(router, "viewer-certificate-address", &[key.as_str()]).await;
    let zone = "cf-viewer-address.example.com";
    let aliases = vec![host(zone, "edge")];
    let minted = mint(&aliases, &authority(zone));
    let certificate_arn = emulator.import(case, &minted).await;
    let created = create_distribution(
        router,
        &config_xml("viewer-certificate-address", &aliases, &certificate_arn, &group),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case}: the distribution must be created, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .find_text("Id")
        .unwrap_or_else(|| panic!("case {case}: the create reports an id"))
        .to_string();
    awaited_deployment(router, case, &id).await;
    let address = edge_listener_authority(&emulator.engine, case, &id);
    let port = dialled_port(case, &address);

    // A client that dials an ADDRESS asks for no server name at all, and does not verify this
    // emulator's own certificate — which is what a viewer of a local emulator does.
    let url = format!("https://{}:{port}{SERVED_PATH}", Ipv4Addr::LOCALHOST);
    let answered = ::tokio::task::spawn_blocking(move || {
        let client = ::reqwest::blocking::Client::builder()
            .danger_accept_invalid_certs(true)
            .timeout(EXCHANGE_DEADLINE)
            .connect_timeout(EXCHANGE_DEADLINE)
            .build()
            .unwrap_or_else(|error| panic!("case {case}: a TLS client must be built: {error}"));
        client
            .get(&url)
            .send()
            .map(|answered| {
                let status = answered.status().as_u16();
                (status, answered.text().unwrap_or_default())
            })
            .map_err(|error| format!("{error:?}"))
    })
    .await
    .unwrap_or_else(|error| panic!("case {case}: the dial did not finish: {error}"))
    .unwrap_or_else(|error| panic!("case {case}: expected a session on the published address: {error}"));
    assert_eq!(
        answered.0, 403,
        "case {case}: expected CloudFront's own 403 for an unsigned request, got {} with {:?}",
        answered.0, answered.1
    );
    assert!(
        answered.1.contains(MISSING_KEY),
        "case {case}: expected the error document to carry {MISSING_KEY}, got {:?}",
        answered.1
    );
}
