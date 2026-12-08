// SPDX-License-Identifier: CC0-1.0

//! `PKIOperation`: the enrolment a challenge password authenticates.
//!
//! "The SCEP protocol uses a challenge password to authenticate a request before issuing a
//! certificate from a certificate authority (CA). Your SCEP clients include the challenge
//! password as part of their certificate request to Connector for SCEP" (`CreateChallenge`'s
//! own documentation). This is the interaction that sentence describes, and the only one a
//! challenge password is used in: a device sends its certification request, the connector
//! authenticates it against a password `CreateChallenge` minted for THAT connector, and the
//! private CA the connector links issues the certificate.
//!
//! The rule, in order:
//!
//! 1. the request has to be a `pkiMessage` this plane can read ([`super::pki_message`]) —
//!    bytes that are not one name no transaction to answer, so they are refused on the HTTP
//!    wire rather than in a `CertRep`;
//! 2. the device's own signature over the message has to verify against the certificate it
//!    enclosed for it, which is what RFC 8894 section 3.1 has the recipient check first;
//! 3. a message that is not a `PKCSReq` asks for an interaction this plane does not serve;
//! 4. the enclosed `pkcsPKIEnvelope` is opened by the CA the connector links, which is the
//!    recipient the device addressed it to — the connector holds no key of its own, and that
//!    service opens the transported content-encryption key with the private half of the key
//!    pair whose certificate `GetCACert` publishes;
//! 5. the certification request inside has to carry a `challengePassword` that is one of the
//!    passwords stored for the addressed connector — compared in constant time, so a wrong
//!    password reveals nothing about a right one;
//! 6. the certificate is then issued BY that private CA, through its own managed issuance, so
//!    the certificate a device enrols with is one that service holds and reports under the CA
//!    that signed it; and
//! 7. the answer is the `CertRep` the CA signs ([`super::cert_rep`]).
//!
//! Every outcome a device caused is reported in a signed `CertRep` with `pkiStatus` FAILURE
//! and the `failInfo` that states it, because that is the answer RFC 8894 defines for one;
//! what the SERVER could not do — a CA that signs nothing, so no `CertRep` can be made at
//! all — is an HTTP failure of this plane, the same class `GetCACert` reports an unreadable
//! CA with.
//!
//! A challenge password is NOT consumed by an enrolment: nothing in this service's model
//! retires one, `GetChallengePassword` keeps handing the same password back, and
//! `CreateChallenge`'s documentation says to rotate passwords rather than that each serves one
//! device ("To create additional challenge passwords for the connector, call `CreateChallenge`
//! again. We recommend frequently rotating your challenge passwords"). `DeleteChallenge` is
//! what takes a password out of service.

use std::time::{Duration, SystemTime};

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_com_amazonaws_acmpca_acmprivateca::state as private_ca_store;
use ::smithy_server_runtime::OperationContext;
use ::x509_cert::der::{Decode, Encode};
use ::x509_cert::request::CertReq;
use ::x509_cert::Certificate;

use super::cert_rep::{cert_rep, Issuance, Outcome};
use super::pki_message::{
    self, FailInfo, PkiMessage, ID_CHALLENGE_PASSWORD, MESSAGE_TYPE_PKCS_REQ,
};
use super::{
    refused, request_query, response, AddressedConnector, BAD_REQUEST_STATUS, CA_UNAVAILABLE_STATUS,
    INTERNAL_FAILURE_STATUS,
};

/// The media type a `pkiMessage` travels in, in both directions (RFC 8894 section 4.3).
pub(super) const PKI_MESSAGE_CONTENT_TYPE: &str = "application/x-pki-message";

/// The query parameter the GET form of `PKIOperation` carries the message in, "base64-encoded
/// and ... URL-encoded" (RFC 8894 section 4.1). The POST form carries it as the body, which is
/// what a client that reads this plane's advertised `POSTPKIOperation` capability sends.
const MESSAGE_PARAMETER: &str = "message";

/// How large a `pkiMessage` this plane will read, in bytes.
///
/// A `PKCSReq` carries one certification request and one certificate, so the ceiling is far
/// above any message a device sends and still bounds the work one request costs, whatever a
/// caller sends.
const MAX_PKI_MESSAGE_BYTES: usize = 64 * 1024;

/// The `SigningAlgorithm` the CA signs a `CertRep` under, which fixes the digest and the
/// signature algorithm the answer names (`sha256WithRSAEncryption` over SHA-256). It is the
/// digest this plane advertises in [`super::capabilities`], and the enrolment needs an RSA key
/// pair anyway: a content-encryption key is transported to one.
const CERT_REP_SIGNING_ALGORITHM: &str = "SHA256WITHRSA";

/// How long a certificate a device enrolled for is valid.
///
/// Neither this service's model nor RFC 8894 states a validity for an enrolled certificate, so
/// this is this emulator's choice: one year, measured from the issuance, which the CA's own
/// issuance then holds to the limit its own certificate sets.
const ENROLLED_CERTIFICATE_VALIDITY: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// The PEM label of a PKCS#10 certification request (RFC 7468 section 10), which is how
/// Amazon Web Services Private CA takes one.
const PEM_LABEL_CERTIFICATION_REQUEST: &str = "CERTIFICATE REQUEST";

/// The PEM label of an X.509 certificate (RFC 7468 section 5), which is how that service
/// hands one back.
const PEM_LABEL_CERTIFICATE: &str = "CERTIFICATE";

/// Serve one `PKIOperation` for the connector `addressed` names, which links
/// `certificate_authority_arn`.
pub(super) async fn pki_operation<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    req: &RtRequest,
    addressed: &AddressedConnector,
    certificate_authority_arn: &str,
) -> RtResponse {
    let Some(message) = pki_message_of(req) else {
        return refused(
            BAD_REQUEST_STATUS,
            "This SCEP endpoint takes a PKCS#7 pkiMessage: POST it as the request body, or \
             send it base64-encoded in the message parameter.",
        );
    };

    // The certificate of the CA this connector links, read from that service at the instant
    // the enrolment is served — the same read `GetCACert` publishes to the device, so the
    // answer is signed by, and addressed from, the certificate the device already holds.
    let Some(authority_certificate) =
        authority_certificate(ctx, &addressed.region, certificate_authority_arn).await
    else {
        return refused(
            CA_UNAVAILABLE_STATUS,
            "The private certificate authority this connector links holds no certificate to \
             present.",
        );
    };

    let outcome = match enrol(
        engine,
        &message,
        addressed,
        certificate_authority_arn,
        &authority_certificate,
        SystemTime::now(),
    ) {
        Ok(outcome) => outcome,
        // Reaching no store at all is a fault on the server's own side, which nothing about
        // the request caused: it is the class every other path of this plane reports that
        // same condition with.
        Err(StoreUnavailable) => {
            return refused(
                INTERNAL_FAILURE_STATUS,
                "The Connector for SCEP connector store is unavailable.",
            )
        }
    };
    let answer = cert_rep(&message, &authority_certificate, &outcome, |signed| {
        private_ca_store::enrolment_signature(
            engine,
            certificate_authority_arn,
            CERT_REP_SIGNING_ALGORITHM,
            signed,
            SystemTime::now(),
        )
    });
    match answer {
        Some(answer) => response(200, PKI_MESSAGE_CONTENT_TYPE, answer),
        // The CA signs every answer on this wire, so a CA that signed nothing leaves no
        // answer to send: that is this plane's own failure to serve, not an outcome of the
        // enrolment.
        None => {
            ::tracing::warn!(
                certificate_authority = %certificate_authority_arn,
                "the connector's private CA did not sign the SCEP enrolment response"
            );
            refused(
                CA_UNAVAILABLE_STATUS,
                "The private certificate authority this connector links did not sign the \
                 enrolment response.",
            )
        }
    }
}

/// This service's own store could not be reached, so no challenge password could be read and
/// no enrolment could be decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StoreUnavailable;

/// What the enrolment `message` asks for comes to: the certificates the CA issued, or the
/// `failInfo` that states why it issued none — and [`StoreUnavailable`] when this service's
/// own store could not be reached, which is no outcome of the enrolment at all.
fn enrol<Eng: Send + Sync + 'static>(
    engine: &Eng,
    message: &PkiMessage,
    addressed: &AddressedConnector,
    certificate_authority_arn: &str,
    authority_certificate: &Certificate,
    now: SystemTime,
) -> Result<Outcome, StoreUnavailable> {
    // The device signed its message with the key the certification request inside is for, and
    // that signature is checked before anything the message carries is acted on.
    if let Err(fail_info) = message.signature {
        return Ok(Outcome::Rejected(fail_info));
    }
    // "PKCSReq: Certificate enrolment/renewal request" (RFC 8894 section 3.2.1) is the
    // message a challenge password authenticates; every other message names an interaction
    // this plane does not serve.
    if message.message_type != MESSAGE_TYPE_PKCS_REQ {
        return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction));
    }
    // The device encrypted the envelope to the CA whose certificate it fetched, so the CA is
    // what opens it: the connector holds no key of its own.
    let enclosed = match pki_message::open_envelope(
        &message.enveloped,
        authority_certificate,
        |transported| {
            private_ca_store::enrolment_key_transport_plaintext(
                engine,
                certificate_authority_arn,
                transported,
                now,
            )
        },
    ) {
        Ok(enclosed) => enclosed,
        Err(fail_info) => return Ok(Outcome::Rejected(fail_info)),
    };
    let Some(certification_request) = CertReq::from_der(&enclosed).ok() else {
        return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction));
    };
    let Some(password) = challenge_password(&certification_request) else {
        return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction));
    };
    // The device's own certificate, which the answer is encrypted back to.
    let Some(recipient) = message.certificates.first().cloned() else {
        return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction));
    };

    match authenticated(engine, addressed, &password, now) {
        Authentication::Authenticated => {}
        Authentication::Refused => {
            return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction))
        }
        Authentication::NoStore => return Err(StoreUnavailable),
    }

    let Some(certification_request_pem) = certification_request
        .to_der()
        .ok()
        .map(|der| encoded_pem(PEM_LABEL_CERTIFICATION_REQUEST, &der))
    else {
        return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction));
    };
    let issuance = private_ca_store::issue_through_certificate_authority(
        engine,
        certificate_authority_arn,
        &private_ca_store::ManagedIssuanceRequest {
            certification_request_pem: &certification_request_pem,
            validity: ENROLLED_CERTIFICATE_VALIDITY,
        },
        now,
    );
    let issuance = match issuance {
        Ok(issuance) => issuance,
        Err(refusal) => {
            ::tracing::warn!(
                certificate_authority = %certificate_authority_arn,
                refusal = ?refusal,
                "the connector's private CA did not issue the certificate the device enrolled for"
            );
            return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction));
        }
    };
    // The certificate the CA signed, with the chain it chains up through, as that service
    // answered them: a device is handed what the CA issued and nothing assembled here. A
    // `SignedData` carries its certificates as a SET, so a device finds its own by its
    // subject rather than by its position.
    let mut certificates = Vec::new();
    for pem in [Some(issuance.certificate_pem), issuance.certificate_chain_pem]
        .into_iter()
        .flatten()
    {
        certificates.extend(certificates_of_pem(&pem));
    }
    if certificates.is_empty() {
        return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction));
    }
    Ok(Outcome::Issued(Box::new(Issuance {
        certificates,
        recipient,
    })))
}

/// Whether a challenge password authenticates an enrolment of the connector `addressed`
/// names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Authentication {
    /// One of the connector's stored challenge passwords is this one.
    Authenticated,
    /// None of them is — including a connector that holds none at all, and one whose record
    /// says it is not serving.
    Refused,
    /// This service's own store could not be reached, so no password could be read.
    NoStore,
}

/// Whether `password` is one of the challenge passwords stored for the addressed connector.
///
/// The comparison is in CONSTANT TIME, so the answer to a wrong password reveals nothing about
/// a right one, and it is made against the records of that connector ALONE: a password minted
/// for another connector authenticates no enrolment here.
fn authenticated<Eng: Send + Sync + 'static>(
    engine: &Eng,
    addressed: &AddressedConnector,
    password: &str,
    now: SystemTime,
) -> Authentication {
    let Some(store) = crate::state::service_state(engine) else {
        return Authentication::NoStore;
    };
    let mut store = store.lock();
    // The connector's record, up to date with the clock, exactly as every other reader of it
    // sees it.
    store.settle(now);
    let Some(connector) = store.connector_addressed(addressed) else {
        return Authentication::Refused;
    };
    let matched = connector.challenges.values().any(|challenge| {
        ::aws_lc_rs::constant_time::verify_slices_are_equal(
            challenge.password.as_bytes(),
            password.as_bytes(),
        )
        .is_ok()
    });
    if matched {
        Authentication::Authenticated
    } else {
        Authentication::Refused
    }
}

/// The `challengePassword` a certification request carries (RFC 2985 section 5.4.1), or `None`
/// when it carries none.
fn challenge_password(certification_request: &CertReq) -> Option<String> {
    let attribute = certification_request
        .info
        .attributes
        .as_slice()
        .iter()
        .find(|attribute| attribute.oid == ID_CHALLENGE_PASSWORD)?;
    let value = attribute.values.as_slice().first()?;
    // Every string type the attribute's `DirectoryString` admits carries its characters as
    // the content octets of one primitive value.
    String::from_utf8(value.value().to_vec()).ok()
}

/// The `pkiMessage` a request carries: the POST body, else the base64 the GET form carries in
/// its `message` parameter.
///
/// `None` for a request carrying none, one carrying more than [`MAX_PKI_MESSAGE_BYTES`], and
/// one whose parameter is not base64 — including base64 whose `+` characters were not
/// URL-encoded, which RFC 8894 section 4.1 requires of the GET form.
fn pki_message_of(req: &RtRequest) -> Option<PkiMessage> {
    let posted = req.body().bytes().unwrap_or_default();
    // The ceiling is applied to what ARRIVED, before anything is copied or decoded: the work
    // one request costs is bounded by it whatever the caller sent.
    if posted.len() > MAX_PKI_MESSAGE_BYTES {
        return None;
    }
    let der = if posted.is_empty() {
        let encoded = ::service_common::bound_query_parameter(
            request_query(req.uri()),
            MESSAGE_PARAMETER,
        )?;
        if encoded.len() > MAX_PKI_MESSAGE_BYTES {
            return None;
        }
        let decoded =
            ::base64::Engine::decode(&::base64::engine::general_purpose::STANDARD, encoded)
                .ok()?;
        if decoded.len() > MAX_PKI_MESSAGE_BYTES {
            return None;
        }
        decoded
    } else {
        posted.to_vec()
    };
    pki_message::read_pki_message(&der)
}

/// The certificate Amazon Web Services Private CA holds for `certificate_authority_arn`, read
/// through that service's own `GetCertificateAuthorityCertificate` — the same read `GetCACert`
/// answers from.
async fn authority_certificate(
    ctx: &OperationContext<'_>,
    region: &str,
    certificate_authority_arn: &str,
) -> Option<Certificate> {
    let answer = crate::service::private_ca::client(ctx, region)
        .get_certificate_authority_certificate()
        .certificate_authority_arn(certificate_authority_arn)
        .send()
        .await;
    let certificate = match answer {
        Ok(answer) => answer.certificate,
        Err(error) => {
            ::tracing::warn!(
                certificate_authority = %certificate_authority_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the connector's private CA did not answer with its certificate"
            );
            return None;
        }
    };
    certificates_of_pem(
        certificate
            .as_deref()
            // The same ceiling `GetCACert` reads a certificate under, so the work one SCEP
            // request costs is bounded whatever the answer carries.
            .filter(|pem| pem.len() <= super::MAX_CA_CERTIFICATE_BYTES)?,
    )
    .into_iter()
    .next()
}

/// The X.509 certificates a PEM body frames, in the order it frames them. A block of another
/// label, and a body that is not PEM at all, frame none.
fn certificates_of_pem(body: &str) -> Vec<Certificate> {
    ::pem::parse_many(body)
        .unwrap_or_default()
        .into_iter()
        .filter(|block| block.tag() == PEM_LABEL_CERTIFICATE)
        .filter_map(|block| Certificate::from_der(block.contents()).ok())
        .collect()
}

/// `der` framed as a PEM block of `label`, which is how Private CA takes a certification
/// request.
fn encoded_pem(label: &str, der: &[u8]) -> String {
    ::pem::encode(&::pem::Pem::new(label.to_string(), der.to_vec()))
}
