// SPDX-License-Identifier: CC0-1.0

//! The `CertRep` this plane answers a `PKIOperation` with: the one message a SCEP server
//! sends a device (RFC 8894 section 3.3).
//!
//! A `CertRep` is a `pkiMessage` the certification authority SIGNED, carrying the outcome of
//! the enrolment in its authenticated attributes — `pkiStatus`, and a `failInfo` when the
//! status is FAILURE — and the device's own transaction and nonce echoed back, so the device
//! can tell which request is being answered and that the answer is not a replay. On SUCCESS
//! it encloses a `pkcsPKIEnvelope` addressed to the device, carrying the certificates the
//! authority issued; on FAILURE it encloses nothing at all, because there is no certificate
//! to carry (section 3.3.2).
//!
//! The signature is the authority's OWN, made by the service that holds its key pair
//! ([`super::enrolment`]), and the authority's certificate travels with the answer, so the
//! device verifies the answer against the certificate it fetched with `GetCACert`.

use ::sha2::{Digest as _, Sha256};
use ::x509_cert::der::asn1::{Any, SetOfVec};
use ::x509_cert::der::Encode;
use ::x509_cert::Certificate;

use super::pki_message::{
    self, FailInfo, PkiMessage, ID_CONTENT_TYPE, ID_DATA, ID_MESSAGE_DIGEST, ID_SCEP_FAIL_INFO,
    ID_SCEP_MESSAGE_TYPE, ID_SCEP_PKI_STATUS, ID_SCEP_RECIPIENT_NONCE, ID_SCEP_SENDER_NONCE,
    ID_SCEP_TRANSACTION_ID, ID_SHA256, ID_SHA256_WITH_RSA_ENCRYPTION, ID_SIGNED_DATA,
    MESSAGE_TYPE_CERT_REP, PKI_STATUS_FAILURE, PKI_STATUS_SUCCESS,
};

/// What one enrolment came to, which is what the `CertRep` states.
#[derive(Debug, Clone)]
pub(super) enum Outcome {
    /// The authority issued certificates, and they go back encrypted to the device's own
    /// public key.
    Issued(Box<Issuance>),
    /// The enrolment was rejected, for this reason.
    Rejected(FailInfo),
}

/// What an issued enrolment hands the device: the certificates the authority signed and the
/// certificate whose public key they are encrypted to.
#[derive(Debug, Clone)]
pub(super) struct Issuance {
    /// The certificates to hand the device — its own, and the chain it chains up through.
    pub(super) certificates: Vec<Certificate>,
    /// The device's certificate, whose public key the answer is encrypted to.
    pub(super) recipient: Certificate,
}

/// The `CertRep` answering `request` with `outcome`, signed by the certification authority
/// `authority_certificate` identifies through `signature`.
///
/// `signature` is the authority's own signing of the authenticated attributes, which is why
/// the key pair stays where it is held: this builds the bytes to be signed and puts the
/// answer around the signature that comes back. `None` when the answer does not encode or the
/// authority did not sign it — never a `CertRep` nothing signed.
pub(super) fn cert_rep(
    request: &PkiMessage,
    authority_certificate: &Certificate,
    outcome: &Outcome,
    signature: impl Fn(&[u8]) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let enveloped = match outcome {
        Outcome::Issued(issuance) => Some(pki_message::sealed_envelope(
            &issuance.recipient,
            &certificates_only(&issuance.certificates)?,
        )?),
        // "The pkcsPKIEnvelope is omitted" for a status other than SUCCESS: there is no
        // content to carry, so the answer is the authenticated attributes alone.
        Outcome::Rejected(_) => None,
    };
    let content = enveloped.clone().unwrap_or_default();

    let mut attributes = vec![
        pki_message::attribute(ID_CONTENT_TYPE, Any::encode_from(&ID_DATA).ok()?)?,
        pki_message::attribute(
            ID_MESSAGE_DIGEST,
            pki_message::octet_value(&Sha256::digest(&content))?,
        )?,
        pki_message::attribute(ID_SCEP_TRANSACTION_ID, request.transaction_id.clone())?,
        pki_message::attribute(
            ID_SCEP_MESSAGE_TYPE,
            pki_message::printable_value(MESSAGE_TYPE_CERT_REP)?,
        )?,
        pki_message::attribute(
            ID_SCEP_PKI_STATUS,
            pki_message::printable_value(match outcome {
                Outcome::Issued(_) => PKI_STATUS_SUCCESS,
                Outcome::Rejected(_) => PKI_STATUS_FAILURE,
            })?,
        )?,
        pki_message::attribute(
            ID_SCEP_SENDER_NONCE,
            pki_message::octet_value(&pki_message::sender_nonce()?)?,
        )?,
    ];
    if let Outcome::Rejected(fail_info) = outcome {
        attributes.push(pki_message::attribute(
            ID_SCEP_FAIL_INFO,
            pki_message::printable_value(fail_info.as_str())?,
        )?);
    }
    // "The recipientNonce ... is copied from the senderNonce" of the message being answered:
    // a request that carried none leaves nothing to copy.
    if let Some(nonce) = request.sender_nonce.clone() {
        attributes.push(pki_message::attribute(ID_SCEP_RECIPIENT_NONCE, nonce)?);
    }
    let signed_attributes = SetOfVec::try_from(attributes).ok()?;

    // What the authority signs is the DER of the attributes AS a SET OF, which is the one
    // reading RFC 5652 section 5.4 states for a `SignerInfo` carrying signed attributes.
    let signature = signature(&signed_attributes.to_der().ok()?)?;

    let signer = ::cms::signed_data::SignerInfo {
        version: ::cms::content_info::CmsVersion::V1,
        sid: ::cms::signed_data::SignerIdentifier::IssuerAndSerialNumber(
            pki_message::issuer_and_serial(authority_certificate),
        ),
        digest_alg: digest_algorithm(),
        signed_attrs: Some(signed_attributes),
        signature_algorithm: ::x509_cert::spki::AlgorithmIdentifier {
            oid: ID_SHA256_WITH_RSA_ENCRYPTION,
            parameters: Some(Any::from(::x509_cert::der::asn1::Null)),
        },
        signature: ::x509_cert::der::asn1::OctetString::new(signature).ok()?,
        unsigned_attrs: None,
    };
    let signed = ::cms::signed_data::SignedData {
        version: ::cms::content_info::CmsVersion::V1,
        digest_algorithms: SetOfVec::try_from(vec![digest_algorithm()]).ok()?,
        encap_content_info: ::cms::signed_data::EncapsulatedContentInfo {
            econtent_type: ID_DATA,
            econtent: match enveloped.as_deref() {
                Some(enveloped) => Some(pki_message::enclosed(enveloped)?),
                None => None,
            },
        },
        // The authority's own certificate, so the device can verify this answer against the
        // certificate it fetched with `GetCACert`.
        certificates: Some(certificate_set(::std::slice::from_ref(
            authority_certificate,
        ))?),
        crls: None,
        signer_infos: ::cms::signed_data::SignerInfos(SetOfVec::try_from(vec![signer]).ok()?),
    };
    pki_message::content_info(ID_SIGNED_DATA, &signed)
}

/// The degenerate "certificates-only" `SignedData` a `CertRep` carries its certificates in
/// (RFC 8894 section 3.3.2, RFC 5652 section 5.2): no content, no signer, nothing but the
/// certificates themselves.
fn certificates_only(certificates: &[Certificate]) -> Option<Vec<u8>> {
    let signed = ::cms::signed_data::SignedData {
        version: ::cms::content_info::CmsVersion::V1,
        digest_algorithms: SetOfVec::new(),
        encap_content_info: ::cms::signed_data::EncapsulatedContentInfo {
            econtent_type: ID_DATA,
            econtent: None,
        },
        certificates: Some(certificate_set(certificates)?),
        crls: None,
        signer_infos: ::cms::signed_data::SignerInfos(SetOfVec::new()),
    };
    pki_message::content_info(ID_SIGNED_DATA, &signed)
}

/// `certificates` as the set a `SignedData` carries them in.
fn certificate_set(certificates: &[Certificate]) -> Option<::cms::signed_data::CertificateSet> {
    let choices = certificates
        .iter()
        .map(|certificate| {
            ::cms::cert::CertificateChoices::Certificate(certificate.clone())
        })
        .collect::<Vec<_>>();
    Some(::cms::signed_data::CertificateSet(
        SetOfVec::try_from(choices).ok()?,
    ))
}

/// The digest algorithm this plane signs an answer under: SHA-256, which is the digest it
/// advertises in [`super::capabilities`].
fn digest_algorithm() -> ::x509_cert::spki::AlgorithmIdentifierOwned {
    ::x509_cert::spki::AlgorithmIdentifier {
        oid: ID_SHA256,
        // RFC 5754 section 2: the parameters of a SHA-2 digest algorithm are absent.
        parameters: None,
    }
}
