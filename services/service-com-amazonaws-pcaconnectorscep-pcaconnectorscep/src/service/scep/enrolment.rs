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
//!    passwords stored for the addressed connector, read while that connector's own record
//!    still says it is serving — compared in constant time, so a wrong password reveals
//!    nothing about a right one;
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

/// This service's own service principal, which is what it asks the linked private CA for an
/// enrolled certificate AS: the CA records it on the certificate it signs and states it in the
/// audit report it produces over the certificates its key has signed.
const SERVICE_PRINCIPAL: &str = "pca-connector-scep.amazonaws.com";

/// The PEM label of a PKCS#10 certification request (RFC 7468 section 10), which is how
/// Amazon Web Services Private CA takes one.
const PEM_LABEL_CERTIFICATION_REQUEST: &str = "CERTIFICATE REQUEST";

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
            // The device enrolled through this connector, so the CA records this service's
            // own principal as the one that asked for the certificate.
            requested_by_service_principal: SERVICE_PRINCIPAL,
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
///
/// The connector also has to be SERVING at this instant, which is read from the record under
/// the same lock the password is read with rather than carried in from an earlier read: the set
/// a connector may serve is the store's own
/// ([`crate::state::StoredConnector::servable_challenges`]), which is where that status set is
/// stated for every asker of it — the control plane's reader of the same password
/// ([`crate::ops::get_challenge_password`]) and the sibling that MINTS one
/// ([`crate::ops::create_challenge`]) reach it through the same accessor, so neither can answer
/// the question one way while this path answers it another. An enrolment resolves the record
/// twice — once at the plane's entry and once here, with the connector's private CA read in
/// between — so a teardown accepted between the two is observed here, and the password it left
/// in the record for the rest of the teardown window authenticates nothing.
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
    let Some(challenges) = store
        .connector_addressed(addressed)
        .and_then(crate::state::StoredConnector::servable_challenges)
    else {
        return Authentication::Refused;
    };
    let matched = challenges.values().any(|challenge| {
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

/// The certificate Amazon Web Services Private CA holds for `certificate_authority_arn`, as
/// this path needs it: decoded, because the envelope a device addressed to that CA is opened
/// against it and the answer is signed under it.
///
/// The read itself is the one read of it this plane has ([`super::authority`]) — the same read
/// `GetCACert` answers from — and only what is taken out of the body it answers is this path's
/// own.
async fn authority_certificate(
    ctx: &OperationContext<'_>,
    region: &str,
    certificate_authority_arn: &str,
) -> Option<Certificate> {
    let pem = super::authority::certificate_pem(ctx, region, certificate_authority_arn).await?;
    certificates_of_pem(&pem).into_iter().next()
}

/// The X.509 certificates a PEM body frames, in the order it frames them. A block of another
/// label, and a body that is not PEM at all, frame none.
fn certificates_of_pem(body: &str) -> Vec<Certificate> {
    ::pem::parse_many(body)
        .unwrap_or_default()
        .into_iter()
        .filter(|block| block.tag() == super::authority::PEM_LABEL_CERTIFICATE)
        .filter_map(|block| Certificate::from_der(block.contents()).ok())
        .collect()
}

/// `der` framed as a PEM block of `label`, which is how Private CA takes a certification
/// request.
fn encoded_pem(label: &str, der: &[u8]) -> String {
    ::pem::encode(&::pem::Pem::new(label.to_string(), der.to_vec()))
}

#[cfg(test)]
mod tests {
    //! What the enrolment's AUTHENTICATION comes to, over a table of stored records.
    //!
    //! The rule these rows assert: a stored challenge password authenticates an enrolment only
    //! while the connector that owns it is in the one status that lets it serve one, read from
    //! the record at the instant the password is matched — the same precondition the control
    //! plane's reader of that password and the sibling that mints one hold a caller to. The
    //! rows differ along what the rule generalises over: the `ConnectorStatus` the record is in
    //! (every value of it), the access path the connector is published at and the one the
    //! enrolment addressed, how many passwords the connector holds and which of them the
    //! device encloses, and whose password it is.

    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime};

    use crate::state::{
        self, AddressedAccessPath, AddressedConnector, PendingOutcome, PendingTransition,
        StoredChallenge, StoredConnector,
    };

    use super::{authenticated, Authentication};

    /// The Region every row runs in — not the emulator's default, so no row can pass by a
    /// Region baked into the service.
    const REGION: &str = "eu-west-1";

    /// The VPC endpoint the endpoint-restricted rows publish their connector through.
    const VPC_ENDPOINT_ID: &str = "vpce-0123456789abcdef0";

    /// A password nothing minted, in the UUID format the `Password` member's own doc states
    /// one is in, so a row offering it offers a value of the right SHAPE and the wrong value.
    const UNMINTED_PASSWORD: &str = "00000000-0000-4000-8000-000000000000";

    /// How far ahead the transition the clock owes a non-terminal row is held, so every call
    /// in the row observes that status and nothing waits for the span to come due.
    const HELD: Duration = Duration::from_secs(60 * 60);

    /// A private CA ARN of the shape `CertificateAuthorityArn`'s own pattern takes.
    fn ca_arn() -> String {
        format!(
            "arn:aws:acm-pca:{REGION}:000000000000:certificate-authority/\
             11111111-2222-3333-4444-555555555555"
        )
    }

    /// The transition the clock owes a connector in `status`, held undue: a connector in a
    /// non-terminal status has one, a settled one has none.
    fn pending_for(status: &str, now: SystemTime) -> Option<PendingTransition> {
        let outcome = if status == state::STATUS_CREATING {
            PendingOutcome::Status {
                status: state::STATUS_ACTIVE.to_string(),
                reason: None,
            }
        } else if status == state::STATUS_DELETING {
            PendingOutcome::Removed
        } else {
            return None;
        };
        Some(PendingTransition {
            outcome,
            due_at: now + HELD,
        })
    }

    /// A connector of this service as the control plane stores one: in `status`, published
    /// through `vpc_endpoint_id` (or over the public internet when that is `None`), holding
    /// `challenges` challenge passwords.
    fn stored_connector(
        connector_id: &str,
        status: &str,
        vpc_endpoint_id: Option<&str>,
        challenges: usize,
        now: SystemTime,
    ) -> StoredConnector {
        let arn = state::connector_arn(REGION, connector_id);
        let mut connector = StoredConnector {
            arn: arn.clone(),
            certificate_authority_arn: ca_arn(),
            connector_type: state::TYPE_GENERAL_PURPOSE.to_string(),
            mobile_device_management: None,
            open_id_configuration: None,
            vpc_endpoint_id: vpc_endpoint_id.map(str::to_string),
            status: status.to_string(),
            // Only the failed status carries a reason, per the `StatusReason` member's doc.
            status_reason: (status == state::STATUS_FAILED)
                .then(|| state::REASON_PRIVATECA_INVALID_STATE.to_string()),
            pending: pending_for(status, now),
            endpoint: state::connector_endpoint(REGION, connector_id, vpc_endpoint_id),
            created_at: now,
            updated_at: now,
            tags: BTreeMap::new(),
            challenges: BTreeMap::new(),
        };
        for _ in 0..challenges {
            let challenge_arn = state::challenge_arn(&arn, &state::new_uuid());
            connector.challenges.insert(
                challenge_arn.clone(),
                StoredChallenge {
                    arn: challenge_arn,
                    connector_arn: arn.clone(),
                    password: state::new_uuid(),
                    created_at: now,
                    updated_at: now,
                    tags: BTreeMap::new(),
                },
            );
        }
        connector
    }

    /// The passwords a connector holds, in the order its challenges are stored in.
    fn passwords(connector: &StoredConnector) -> Vec<String> {
        connector
            .challenges
            .values()
            .map(|challenge| challenge.password.clone())
            .collect()
    }

    /// The access path an address naming `vpc_endpoint_id` — or naming none — takes.
    fn access_path(vpc_endpoint_id: Option<&str>) -> AddressedAccessPath {
        match vpc_endpoint_id {
            Some(vpc_endpoint_id) => AddressedAccessPath::VpcEndpoint(vpc_endpoint_id.to_string()),
            None => AddressedAccessPath::Public,
        }
    }

    /// Which password the device encloses in its certification request.
    #[derive(Debug, Clone, Copy)]
    enum Offered {
        /// The password at this position among the ADDRESSED connector's own.
        Own(usize),
        /// A password minted for another connector of the same Region.
        OtherConnector,
        /// A password no challenge of this service minted.
        Unminted,
    }

    #[derive(Debug)]
    struct Row {
        name: &'static str,
        /// The `ConnectorStatus` value the addressed connector's record is in.
        status: &'static str,
        /// The VPC endpoint the connector was published through, if any.
        published_through: Option<&'static str>,
        /// The access path the enrolment's address took.
        addressed_through: Option<&'static str>,
        /// How many challenge passwords the connector holds.
        challenges: usize,
        offered: Offered,
        expected: Authentication,
    }

    /// The rows: every value of the model's `ConnectorStatus` (smithy_query: shape
    /// ConnectorStatus — CREATING, ACTIVE, DELETING, FAILED), both access paths and an address
    /// of each that the record was not published under, connectors holding none, one and
    /// several passwords, the first and the last of those enclosed, and a password of another
    /// connector as well as one nothing minted.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                name: "serving public connector, its only password",
                status: state::STATUS_ACTIVE,
                published_through: None,
                addressed_through: None,
                challenges: 1,
                offered: Offered::Own(0),
                expected: Authentication::Authenticated,
            },
            Row {
                name: "serving public connector, the first of three passwords",
                status: state::STATUS_ACTIVE,
                published_through: None,
                addressed_through: None,
                challenges: 3,
                offered: Offered::Own(0),
                expected: Authentication::Authenticated,
            },
            Row {
                name: "serving connector reached through its VPC endpoint, the last of three",
                status: state::STATUS_ACTIVE,
                published_through: Some(VPC_ENDPOINT_ID),
                addressed_through: Some(VPC_ENDPOINT_ID),
                challenges: 3,
                offered: Offered::Own(2),
                expected: Authentication::Authenticated,
            },
            Row {
                name: "creation not landed yet, its only password",
                status: state::STATUS_CREATING,
                published_through: None,
                addressed_through: None,
                challenges: 1,
                offered: Offered::Own(0),
                expected: Authentication::Refused,
            },
            Row {
                name: "teardown accepted, the password still in the record",
                status: state::STATUS_DELETING,
                published_through: None,
                addressed_through: None,
                challenges: 1,
                offered: Offered::Own(0),
                expected: Authentication::Refused,
            },
            Row {
                name: "teardown accepted on a VPC-endpoint connector, the last of three",
                status: state::STATUS_DELETING,
                published_through: Some(VPC_ENDPOINT_ID),
                addressed_through: Some(VPC_ENDPOINT_ID),
                challenges: 3,
                offered: Offered::Own(2),
                expected: Authentication::Refused,
            },
            Row {
                name: "creation that failed, the second of two passwords",
                status: state::STATUS_FAILED,
                published_through: None,
                addressed_through: None,
                challenges: 2,
                offered: Offered::Own(1),
                expected: Authentication::Refused,
            },
            Row {
                name: "serving connector, a password minted for another connector",
                status: state::STATUS_ACTIVE,
                published_through: None,
                addressed_through: None,
                challenges: 1,
                offered: Offered::OtherConnector,
                expected: Authentication::Refused,
            },
            Row {
                name: "serving connector, a password nothing minted",
                status: state::STATUS_ACTIVE,
                published_through: None,
                addressed_through: None,
                challenges: 2,
                offered: Offered::Unminted,
                expected: Authentication::Refused,
            },
            Row {
                name: "serving connector holding no password at all",
                status: state::STATUS_ACTIVE,
                published_through: None,
                addressed_through: None,
                challenges: 0,
                offered: Offered::Unminted,
                expected: Authentication::Refused,
            },
            Row {
                name: "serving connector restricted to a VPC endpoint, addressed publicly",
                status: state::STATUS_ACTIVE,
                published_through: Some(VPC_ENDPOINT_ID),
                addressed_through: None,
                challenges: 1,
                offered: Offered::Own(0),
                expected: Authentication::Refused,
            },
            Row {
                name: "serving public connector, addressed through a VPC endpoint",
                status: state::STATUS_ACTIVE,
                published_through: None,
                addressed_through: Some(VPC_ENDPOINT_ID),
                challenges: 1,
                offered: Offered::Own(0),
                expected: Authentication::Refused,
            },
        ]
    }

    #[test]
    fn a_stored_password_authenticates_only_while_its_connector_is_serving() {
        for row in rows() {
            let name = row.name;
            let now = SystemTime::now();
            let engine = ::engine::InMemoryEngine::new();
            let connector_id = state::new_uuid();
            let connector = stored_connector(
                &connector_id,
                row.status,
                row.published_through,
                row.challenges,
                now,
            );
            // A second connector, serving and holding a password of its own, so a row can
            // enclose a password this service minted for somebody else.
            let other = stored_connector(&state::new_uuid(), state::STATUS_ACTIVE, None, 1, now);
            let own = passwords(&connector);
            let elsewhere = passwords(&other);
            let connector_arn = connector.arn.clone();
            {
                let shared = state::service_state(&engine).expect("this service's own store");
                let mut store = shared.lock();
                store.connectors.insert(connector_arn.clone(), connector);
                store.connectors.insert(other.arn.clone(), other);
            }

            let offered = match row.offered {
                Offered::Own(index) => own.get(index).cloned().unwrap_or_else(|| {
                    panic!(
                        "case {name:?}: the row encloses password #{index} of the {} the \
                         connector holds",
                        own.len()
                    )
                }),
                Offered::OtherConnector => elsewhere
                    .first()
                    .cloned()
                    .unwrap_or_else(|| panic!("case {name:?}: the other connector holds one")),
                Offered::Unminted => UNMINTED_PASSWORD.to_string(),
            };
            let addressed = AddressedConnector {
                region: REGION.to_string(),
                connector_id: connector_id.clone(),
                access_path: access_path(row.addressed_through),
            };

            let answer = authenticated(&engine, &addressed, &offered, now);
            assert_eq!(
                answer, row.expected,
                "case {name:?}: a {} connector published at {:?} and addressed at {:?} must \
                 answer {:?}, got {answer:?}",
                row.status, row.published_through, row.addressed_through, row.expected
            );

            // Authenticating is a READ: whatever it answered, the record — the passwords
            // included — is what the next caller still sees, and asking again answers the
            // same.
            let again = authenticated(&engine, &addressed, &offered, now);
            assert_eq!(
                again, row.expected,
                "case {name:?}: a repeated authentication must answer {:?}, got {again:?}",
                row.expected
            );
            let shared = state::service_state(&engine).expect("this service's own store");
            let store = shared.lock();
            let after = store
                .connector(REGION, &connector_arn)
                .unwrap_or_else(|| panic!("case {name:?}: the record must still be stored"));
            assert_eq!(
                after.status, row.status,
                "case {name:?}: the authentication must leave the status alone, got {:?}",
                after.status
            );
            // Compared without being rendered: a challenge password is `@sensitive`, so a
            // failing row reports how many the connector holds and not which they are.
            assert!(
                passwords(after) == own,
                "case {name:?}: an enrolment consumes no challenge password — the connector \
                 held {} before it and holds {} after",
                own.len(),
                after.challenges.len()
            );
        }
    }

    /// The passwords are read out of the SHARED engine's store, so a holder that is not that
    /// engine answers that no password could be read at all — which the plane reports as its
    /// own failure — rather than refusing the device.
    #[test]
    fn a_store_that_cannot_be_reached_is_not_a_refusal() {
        let addressed = AddressedConnector {
            region: REGION.to_string(),
            connector_id: state::new_uuid(),
            access_path: AddressedAccessPath::Public,
        };
        let answer = authenticated(&(), &addressed, UNMINTED_PASSWORD, SystemTime::now());
        assert_eq!(
            answer,
            Authentication::NoStore,
            "case \"no store\": expected {:?}, got {answer:?}",
            Authentication::NoStore
        );
    }

    /// One record the agreement below is asserted over: the status it is in, the access path it
    /// is published at, and how many challenge passwords it holds.
    #[derive(Debug, Clone, Copy)]
    struct AgreementRow {
        name: &'static str,
        /// A `ConnectorStatus` value (smithy_query: shape ConnectorStatus — CREATING, ACTIVE,
        /// DELETING, FAILED).
        status: &'static str,
        /// The VPC endpoint the connector is published through, if any.
        published_through: Option<&'static str>,
        /// How many challenge passwords the connector holds.
        challenges: usize,
    }

    /// The rows: every value of the model's `ConnectorStatus`, both access paths a connector is
    /// published at, and connectors holding none, one and several passwords — the dimensions the
    /// shared accessor's answer is composed over.
    fn agreement_rows() -> Vec<AgreementRow> {
        vec![
            AgreementRow {
                name: "serving public connector, one password",
                status: state::STATUS_ACTIVE,
                published_through: None,
                challenges: 1,
            },
            AgreementRow {
                name: "serving connector behind a VPC endpoint, three passwords",
                status: state::STATUS_ACTIVE,
                published_through: Some(VPC_ENDPOINT_ID),
                challenges: 3,
            },
            AgreementRow {
                name: "serving public connector holding no password at all",
                status: state::STATUS_ACTIVE,
                published_through: None,
                challenges: 0,
            },
            AgreementRow {
                name: "creation not landed yet, two passwords",
                status: state::STATUS_CREATING,
                published_through: None,
                challenges: 2,
            },
            AgreementRow {
                name: "teardown accepted, three passwords still in the record",
                status: state::STATUS_DELETING,
                published_through: Some(VPC_ENDPOINT_ID),
                challenges: 3,
            },
            AgreementRow {
                name: "creation that failed, one password",
                status: state::STATUS_FAILED,
                published_through: None,
                challenges: 1,
            },
        ]
    }

    /// One `GetChallengePassword` call against this service's own front door, signed for
    /// [`REGION`]: the status it answered and its body as text.
    async fn get_challenge_password(
        router: &::smithy_server_runtime::MultiServiceRouter,
        challenge_arn: &str,
    ) -> (u16, String) {
        let request = ::http::Request::builder()
            .method("GET")
            .uri(format!(
                "https://pca-connector-scep.{REGION}.amazonaws.com/challengePasswords/{}",
                // The ARN travels in a non-greedy `@httpLabel`, so the `:` and `/` it carries
                // reach the wire percent-encoded over the unreserved characters, the way an AWS
                // SDK encodes one — which is the encoding the shared crate already implements.
                ::service_common::sigv4_sent_bytes::query_encoded(challenge_arn)
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDTEST/20260101/{REGION}/pca-connector-scep/aws4_request, \
                     SignedHeaders=host, Signature=abc"
                ),
            )
            .body(::bytes::Bytes::new())
            .expect("build request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        (status, body)
    }

    /// The enrolment and the control plane serve ONE challenge set.
    ///
    /// The rule: the passwords a connector may serve are the records it holds while it is in the
    /// one status that lets a stored password authenticate a certificate request, and that
    /// composition is a single property of the stored connector
    /// (`state::StoredConnector::servable_challenges`) rather than a precondition each asker
    /// composes for itself. So for every row, the enrolment's password check authenticates a
    /// stored password exactly when the control plane's reader hands that same password back,
    /// and a password nothing minted — together with a challenge ARN no record is stored for —
    /// is refused by both whatever status the connector is in.
    #[tokio::test]
    async fn the_enrolment_and_the_control_plane_serve_one_challenge_set() {
        for row in agreement_rows() {
            let name = row.name;
            let now = SystemTime::now();
            let engine = ::std::sync::Arc::new(::engine::InMemoryEngine::new());
            let mut router = ::smithy_server_runtime::MultiServiceRouter::new();
            // Signature verification is the emulator's own concern; this case is about which
            // challenge set each asker reads.
            router.set_request_authentication(false);
            router.register_service(crate::EmulatedService::new(::std::sync::Arc::clone(&engine)));

            let connector_id = state::new_uuid();
            let connector = stored_connector(
                &connector_id,
                row.status,
                row.published_through,
                row.challenges,
                now,
            );
            let connector_arn = connector.arn.clone();
            let stored: Vec<(String, String)> = connector
                .challenges
                .values()
                .map(|challenge| (challenge.arn.clone(), challenge.password.clone()))
                .collect();
            {
                let shared = state::service_state(&*engine).expect("this service's own store");
                let mut store = shared.lock();
                store.connectors.insert(connector_arn.clone(), connector);
            }
            let addressed = AddressedConnector {
                region: REGION.to_string(),
                connector_id: connector_id.clone(),
                access_path: access_path(row.published_through),
            };
            // A connector may serve the passwords it holds in exactly one status; in any other
            // it may serve none of them.
            let serving = row.status == state::STATUS_ACTIVE;

            for (challenge_arn, password) in &stored {
                let enrolment = authenticated(&*engine, &addressed, password, now);
                let (status, body) = get_challenge_password(&router, challenge_arn).await;
                assert_eq!(
                    enrolment == Authentication::Authenticated,
                    status == 200,
                    "case {name:?}: the enrolment answered {enrolment:?} while the reader \
                     answered {status} for the same stored password",
                );
                assert_eq!(
                    enrolment == Authentication::Authenticated,
                    serving,
                    "case {name:?}: a {} connector must {} its stored password, got \
                     {enrolment:?}",
                    row.status,
                    if serving { "serve" } else { "withhold" },
                );
                // Compared rather than rendered: a challenge password is `@sensitive`, so a
                // failing row says whether the body carried it and never what it was.
                assert_eq!(
                    body.contains(password.as_str()),
                    serving,
                    "case {name:?}: the reader must {} the password, got {status}",
                    if serving { "hand back" } else { "withhold" },
                );
            }

            // A password nothing minted, and a challenge ARN of this very connector that no
            // record is stored for, are refused by both askers in every status — the set a
            // connector may serve holds only what it really holds.
            let unminted = authenticated(&*engine, &addressed, UNMINTED_PASSWORD, now);
            assert_eq!(
                unminted,
                Authentication::Refused,
                "case {name:?}: a password nothing minted authenticates nothing, got \
                 {unminted:?}",
            );
            let absent = state::challenge_arn(&connector_arn, &state::new_uuid());
            let (status, body) = get_challenge_password(&router, &absent).await;
            assert_eq!(
                status, 404,
                "case {name:?}: a challenge no record is stored for must answer 404, got \
                 {status} / {body:?}",
            );
        }
    }
}
