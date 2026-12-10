// SPDX-License-Identifier: CC0-1.0

//! The ONE read of the private CA certificate the SCEP plane serves out of, driven through
//! BOTH of the operations that need it.
//!
//! The certificate Amazon Web Services Private CA holds for the CA a connector links is read
//! by two paths of that connector's SCEP plane: `GetCACert`, which publishes it to the device
//! (RFC 8894 section 4.2), and `PKIOperation`, whose answer that same certificate signs (RFC
//! 8894 section 3.3). The RULE these cases assert, over a table rather than one request: the
//! two paths read that certificate through ONE read of that service's own
//! `GetCertificateAuthorityCertificate`, so one and the same answer from it leads to the same
//! outcome class on both — a CA holding its certificate is served by both, and a CA holding
//! none is refused by both, with the one refusal sentence this plane states for it.
//!
//! So Amazon Web Services Private CA is mounted beside this service on ONE engine — what the
//! assembled emulator does — and its CA is driven through that service's own documented
//! procedure, so what the two paths are checked against is the certificate that service
//! answers for rather than anything this suite seeded.
//!
//! Rows differ along what the rule generalises over: what that one read answers (a CA in
//! service holding its own certificate, and a CA that is no longer there at all), which of the
//! two paths drives it, the Region, the access path the connector was created with, and the
//! form the enrolment arrived in (the POST this plane advertises `POSTPKIOperation` for, and
//! the GET form carrying the message base64-encoded in its `message` parameter).
//!
//! The enrolment this suite sends is one whose own signature does not verify: that is decided
//! AFTER the certificate is read, so the message is enough to drive the read on that path
//! while the answer stays a `CertRep` the CA signed — and the certificate that `CertRep`
//! names as its signer is compared with the one `GetCACert` served, which is what says the
//! two paths read the same certificate.

use std::str::FromStr;
use std::sync::Arc;

use cms::cert::IssuerAndSerialNumber;
use cms::content_info::{CmsVersion, ContentInfo};
use cms::signed_data::{
    EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo, SignerInfos,
};
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;
use x509_cert::attr::Attribute;
use x509_cert::der::asn1::{Any, OctetString, PrintableString, SetOfVec};
use x509_cert::der::oid::ObjectIdentifier;
use x509_cert::der::{Decode, DecodePem, Encode, Tag};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::AlgorithmIdentifierOwned;
use x509_cert::Certificate;

use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

use crate::harness::{self, label};

// The object identifiers this suite writes and reads, each from the document that defines it:
// a device spells them itself, so they are spelled here rather than read out of the
// implementation.
/// `id-data` (RFC 5652 section 4).
const ID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
/// `id-signedData` (RFC 5652 section 5).
const ID_SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
/// `id-contentType` (RFC 5652 section 11.1).
const ID_CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
/// `id-sha256` (RFC 5754 section 2.2).
const ID_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
/// `sha256WithRSAEncryption` (RFC 8017 appendix A.2.4).
const ID_SHA256_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
/// `id-scep-messageType` (RFC 8894 section 3.2.1).
const ID_SCEP_MESSAGE_TYPE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.2");
/// `id-scep-senderNonce` (section 3.2.6).
const ID_SCEP_SENDER_NONCE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.5");
/// `id-scep-transactionID` (section 3.2.5).
const ID_SCEP_TRANSACTION_ID: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.7");

/// `messageType` of a `PKCSReq` (RFC 8894 section 3.2.1).
const MESSAGE_TYPE_PKCS_REQ: &str = "19";

/// The media type a single DER X.509 certificate is served as (RFC 8894 section 4.2).
const CA_CERTIFICATE_CONTENT_TYPE: &str = "application/x-x509-ca-cert";

/// The media type a `pkiMessage` travels in, in both directions (RFC 8894 section 4.3).
const PKI_MESSAGE_CONTENT_TYPE: &str = "application/x-pki-message";

/// The media type this plane states a refusal in.
const TEXT_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// The one sentence this plane refuses with when the read comes to no certificate, whichever
/// path asked for it.
const NO_CERTIFICATE_REFUSAL: &str =
    "The private certificate authority this connector links holds no certificate to present.\n";

/// What one data-plane call answered.
struct Answer {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

/// An emulator holding this service AND Amazon Web Services Private CA over one shared
/// engine, which is what the assembled emulator does.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere;
        // these cases are about this service's behaviour.
        router.set_request_authentication(false);
        router.register_service(scep::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_acmpca_acmprivateca::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router, engine }
    }

    /// One UNSIGNED call of a published SCEP URL, exactly as a device sends it: no AWS
    /// credential at all, and the `Host` the published URL names.
    async fn fetch(&self, method: &str, url: &str, body: Vec<u8>) -> Answer {
        let authority = url
            .split_once("://")
            .map(|(_scheme, rest)| rest.split(['/', '?']).next().unwrap_or(rest))
            .expect("a published URL carries a scheme");
        let mut request = http::Request::builder()
            .method(method)
            .uri(url)
            .header("host", authority);
        if !body.is_empty() {
            request = request.header("content-type", PKI_MESSAGE_CONTENT_TYPE);
        }
        let request = request
            .body(bytes::Bytes::from(body))
            .expect("build the SCEP request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        Answer {
            status,
            content_type,
            body: response.into_body().to_vec(),
        }
    }

    /// An ACTIVE connector of `region` linking `ca_arn`, restricted to `vpc_endpoint_id` when
    /// the row names one, with the `Endpoint` it publishes.
    async fn active_connector(
        &self,
        case: &str,
        region: &str,
        ca_arn: &str,
        vpc_endpoint_id: Option<&str>,
    ) -> String {
        let mut request = json!({"CertificateAuthorityArn": ca_arn});
        if let Some(endpoint_id) = vpc_endpoint_id {
            request["VpcEndpointId"] = json!(endpoint_id);
        }
        let created =
            harness::call(&self.router, region, "POST", "/connectors", Some(request)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected 202 from CreateConnector, got {} / {:?}",
            created.status, created.body
        );
        let arn = created.text("ConnectorArn");
        // The CREATING -> ACTIVE transition this service owes the connector, made due rather
        // than waited for.
        harness::release_pending(&self.engine, &arn);
        let read = harness::call(
            &self.router,
            region,
            "GET",
            &format!("/connectors/{}", label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            read.connector("Status").as_str(),
            Some("ACTIVE"),
            "case {case:?}: the connector must be ACTIVE before its plane serves, got {:?}",
            read.body
        );
        read.connector("Endpoint")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no Endpoint in {:?}", read.body))
            .to_string()
    }
}

/// What the one read of the connector's private CA certificate answers in a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaCertificate {
    /// The CA is in service and holds its own certificate.
    Held,
    /// The CA is no longer there at all, so that service holds no certificate for it.
    Gone,
}

/// How a device sent its `pkiMessage`: the POST this plane advertises `POSTPKIOperation` for,
/// or the GET form carrying it base64-encoded in the `message` parameter (RFC 8894 section
/// 4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transport {
    Post,
    Get,
}

/// One row: what the read answers, the Region, the access path the connector was created
/// with, and the form the enrolment arrived in.
#[derive(Debug)]
struct Row {
    name: &'static str,
    region: &'static str,
    common_name: &'static str,
    vpc_endpoint_id: Option<&'static str>,
    certificate: CaCertificate,
    transport: Transport,
}

/// The table: both answers the read can give, both forms of the enrolment, four Regions and
/// both access paths (`VpcEndpointId` absent, and one of the published `@length` bounds of
/// that member, from smithy_query operation CreateConnector).
fn rows() -> Vec<Row> {
    vec![
        Row {
            name: "a CA holding its certificate, the enrolment POSTed",
            region: "eu-west-1",
            common_name: "scep-shared-read-one",
            vpc_endpoint_id: None,
            certificate: CaCertificate::Held,
            transport: Transport::Post,
        },
        Row {
            name: "a CA holding its certificate, the enrolment in the message parameter",
            region: "us-west-2",
            common_name: "scep-shared-read-two",
            vpc_endpoint_id: Some("vpce-0123abcd"),
            certificate: CaCertificate::Held,
            transport: Transport::Get,
        },
        Row {
            name: "a CA that is no longer there, the enrolment POSTed",
            region: "ap-southeast-2",
            common_name: "scep-shared-read-three",
            vpc_endpoint_id: Some("vpce-0123abcd456789abc"),
            certificate: CaCertificate::Gone,
            transport: Transport::Post,
        },
        Row {
            name: "a CA that is no longer there, the enrolment in the message parameter",
            region: "eu-central-1",
            common_name: "scep-shared-read-four",
            vpc_endpoint_id: None,
            certificate: CaCertificate::Gone,
            transport: Transport::Get,
        },
    ]
}

/// `GetCACert` and `PKIOperation` answer out of ONE read of the connector's private CA
/// certificate: the same answer from Amazon Web Services Private CA puts both paths in the
/// same outcome class, and where that answer carries a certificate it is the SAME certificate
/// both paths use.
#[tokio::test]
async fn both_scep_paths_answer_out_of_one_private_ca_certificate_read() {
    for row in rows() {
        let emulator = Emulator::new();
        let (ca_arn, held) = harness::active_private_ca(
            &emulator.router,
            &emulator.engine,
            row.region,
            row.common_name,
        )
        .await;
        let endpoint = emulator
            .active_connector(row.name, row.region, &ca_arn, row.vpc_endpoint_id)
            .await;
        if row.certificate == CaCertificate::Gone {
            // A create admits only a CA Private CA reports ACTIVE, so a connector linking an
            // unreadable CA is one whose CA went away after it was created.
            harness::permanently_delete_private_ca(
                &emulator.router,
                &emulator.engine,
                row.region,
                &ca_arn,
            )
            .await;
        }

        let served = emulator
            .fetch("GET", &format!("{endpoint}?operation=GetCACert"), Vec::new())
            .await;
        let enrolled = send_enrolment(&emulator, &endpoint, row.transport).await;

        match row.certificate {
            CaCertificate::Held => {
                assert_eq!(
                    (served.status, served.content_type.as_str()),
                    (200, CA_CERTIFICATE_CONTENT_TYPE),
                    "case {:?}: expected GetCACert to serve the CA certificate, got {} / {:?}",
                    row.name,
                    served.status,
                    String::from_utf8_lossy(&served.body)
                );
                let publicly_served = identity_of_der(&served.body, row.name);
                assert_eq!(
                    publicly_served,
                    identity_of_pem(&held, row.name),
                    "case {:?}: expected the certificate Private CA holds for {ca_arn:?}, got \
                     {publicly_served:?}",
                    row.name
                );

                assert_eq!(
                    (enrolled.status, enrolled.content_type.as_str()),
                    (200, PKI_MESSAGE_CONTENT_TYPE),
                    "case {:?}: expected the enrolment to be answered a CertRep the CA signed, \
                     got {} / {:?}",
                    row.name,
                    enrolled.status,
                    String::from_utf8_lossy(&enrolled.body)
                );
                let signer = signer_identity(&enrolled.body, row.name);
                assert_eq!(
                    signer, publicly_served,
                    "case {:?}: expected the CertRep to name the same certificate GetCACert \
                     served, {publicly_served:?}, got {signer:?}",
                    row.name
                );
            }
            CaCertificate::Gone => {
                for (path, answer) in [("GetCACert", &served), ("PKIOperation", &enrolled)] {
                    assert_eq!(
                        (answer.status, answer.content_type.as_str()),
                        (502, TEXT_CONTENT_TYPE),
                        "case {:?}: expected {path} to report the CA has no certificate to \
                         present, got {} / {:?}",
                        row.name,
                        answer.status,
                        String::from_utf8_lossy(&answer.body)
                    );
                    assert_eq!(
                        String::from_utf8_lossy(&answer.body),
                        NO_CERTIFICATE_REFUSAL,
                        "case {:?}: expected {path} to state the one refusal sentence of that \
                         condition, got {:?}",
                        row.name,
                        String::from_utf8_lossy(&answer.body)
                    );
                }
                assert_eq!(
                    served.body,
                    enrolled.body,
                    "case {:?}: expected both paths to refuse an unreadable CA identically, \
                     got {:?} and {:?}",
                    row.name,
                    String::from_utf8_lossy(&served.body),
                    String::from_utf8_lossy(&enrolled.body)
                );
            }
        }
    }
}

/// Send one `pkiMessage` to `endpoint` over `transport`.
async fn send_enrolment(emulator: &Emulator, endpoint: &str, transport: Transport) -> Answer {
    let der = pki_message();
    match transport {
        Transport::Post => {
            emulator
                .fetch("POST", &format!("{endpoint}?operation=PKIOperation"), der)
                .await
        }
        Transport::Get => {
            let message = base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                &der,
            );
            emulator
                .fetch(
                    "GET",
                    &format!(
                        "{endpoint}?operation=PKIOperation&message={}",
                        label(&message)
                    ),
                    Vec::new(),
                )
                .await
        }
    }
}

/// The `pkiMessage` these cases enrol with: a `PKCSReq` carrying the attributes RFC 8894
/// section 3.1 states for a message on this wire, under a signature that does NOT verify.
///
/// Whether the signature verifies is decided after the CA's certificate has been read, so this
/// is enough to drive that read on the enrolment path — and it keeps the suite from minting a
/// key pair for a case that is not about the cryptography.
fn pki_message() -> Vec<u8> {
    let enveloped = b"not an envelope this plane can open".to_vec();
    let attributes = SetOfVec::try_from(vec![
        attribute(
            ID_CONTENT_TYPE,
            Any::encode_from(&ID_DATA).expect("the content type encodes"),
        ),
        attribute(ID_SCEP_TRANSACTION_ID, printable("shared-read")),
        attribute(ID_SCEP_MESSAGE_TYPE, printable(MESSAGE_TYPE_PKCS_REQ)),
        attribute(ID_SCEP_SENDER_NONCE, octets(&[7u8; 16])),
    ])
    .expect("the signed attributes");
    let signed = SignedData {
        version: CmsVersion::V1,
        digest_algorithms: SetOfVec::try_from(vec![algorithm(ID_SHA256)]).expect("one digest"),
        encap_content_info: EncapsulatedContentInfo {
            econtent_type: ID_DATA,
            econtent: Some(
                Any::new(Tag::OctetString, enveloped.as_slice()).expect("the enclosed content"),
            ),
        },
        certificates: None,
        crls: None,
        signer_infos: SignerInfos(
            SetOfVec::try_from(vec![SignerInfo {
                version: CmsVersion::V1,
                sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
                    issuer: Name::from_str("CN=scep-device").expect("the device's own subject"),
                    serial_number: SerialNumber::new(&[0x2a]).expect("a serial number"),
                }),
                digest_alg: algorithm(ID_SHA256),
                signed_attrs: Some(attributes),
                signature_algorithm: algorithm(ID_SHA256_WITH_RSA),
                signature: OctetString::new(b"not a signature".to_vec())
                    .expect("the signature value"),
                unsigned_attrs: None,
            }])
            .expect("one signer"),
        ),
    };
    ContentInfo {
        content_type: ID_SIGNED_DATA,
        content: Any::encode_from(&signed).expect("the SignedData encodes"),
    }
    .to_der()
    .expect("the ContentInfo encodes")
}

/// The certificate the `CertRep` in `der` names as its signer, by the two facts that identify
/// a certificate: the issuer that signed it and the serial number that issuer gave it.
fn signer_identity(der: &[u8], case: &str) -> (String, String) {
    let content_info = ContentInfo::from_der(der)
        .unwrap_or_else(|error| panic!("case {case:?}: expected a CMS ContentInfo: {error}"));
    assert_eq!(
        content_info.content_type, ID_SIGNED_DATA,
        "case {case:?}: a CertRep is signedData"
    );
    let signed = SignedData::from_der(
        &content_info
            .content
            .to_der()
            .unwrap_or_else(|error| panic!("case {case:?}: the content encodes: {error}")),
    )
    .unwrap_or_else(|error| panic!("case {case:?}: expected SignedData: {error}"));
    let signer = signed
        .signer_infos
        .0
        .as_slice()
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: a CertRep carries one signer"));
    match &signer.sid {
        SignerIdentifier::IssuerAndSerialNumber(named) => (
            named.issuer.to_string(),
            hex::encode(named.serial_number.as_bytes()),
        ),
        other => panic!("case {case:?}: expected an issuer and serial number, got {other:?}"),
    }
}

/// Those same two facts out of a DER certificate.
fn identity_of_der(der: &[u8], case: &str) -> (String, String) {
    identity_of(
        &Certificate::from_der(der).unwrap_or_else(|error| {
            panic!("case {case:?}: expected a DER X.509 certificate: {error}")
        }),
    )
}

/// Those same two facts out of a PEM certificate.
fn identity_of_pem(body: &str, case: &str) -> (String, String) {
    identity_of(
        &Certificate::from_pem(body).unwrap_or_else(|error| {
            panic!("case {case:?}: expected a PEM X.509 certificate: {error}")
        }),
    )
}

/// The issuer and serial number of one certificate.
fn identity_of(certificate: &Certificate) -> (String, String) {
    (
        certificate.tbs_certificate.issuer.to_string(),
        hex::encode(certificate.tbs_certificate.serial_number.as_bytes()),
    )
}

/// One signed attribute: the type and the single value SCEP's attributes each carry.
fn attribute(oid: ObjectIdentifier, value: Any) -> Attribute {
    Attribute {
        oid,
        values: SetOfVec::try_from(vec![value]).expect("one attribute value"),
    }
}

/// `text` as a PrintableString attribute value, which is how RFC 8894 section 3.2 states the
/// `messageType` and `transactionID` attributes.
fn printable(text: &str) -> Any {
    Any::encode_from(&PrintableString::new(text).expect("a printable string"))
        .expect("the value encodes")
}

/// `bytes` as an OCTET STRING attribute value, which is how that section states a nonce.
fn octets(bytes: &[u8]) -> Any {
    Any::encode_from(&OctetString::new(bytes).expect("an octet string")).expect("the value encodes")
}

/// One algorithm identifier naming `oid` and no parameters.
fn algorithm(oid: ObjectIdentifier) -> AlgorithmIdentifierOwned {
    AlgorithmIdentifierOwned {
        oid,
        parameters: None,
    }
}
