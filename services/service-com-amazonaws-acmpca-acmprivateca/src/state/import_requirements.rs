// SPDX-License-Identifier: CC0-1.0

//! The requirements an imported CA certificate meets BESIDE being the certificate the CA's
//! own certification request asked for ([`super::imported_certificate`]) and sitting under
//! the chain presented with it ([`super::certificate_chain`]).
//!
//! `ImportCertificateAuthorityCertificate` documents them as "additional requirements apply
//! when you import a CA certificate", and three of them are about the certificate and the
//! chain themselves rather than about the CA's key pair:
//!
//! * WHO signed the certificate has to be the authority the CA's `CertificateAuthorityType`
//!   names — "Only a self-signed certificate can be imported as a root CA" and "A
//!   self-signed certificate cannot be imported as a subordinate CA" — so a root is a trust
//!   anchor that attests its own certificate and a subordinate is an authority some other
//!   authority issued a certificate to. The same rule is what lets this service tell a CA's
//!   own self-signed certificate from one it issued
//!   ([`CertificateAuthorityRecord::is_own_self_signed_serial`]), which is the one
//!   certificate `RevokeCertificate` refuses.
//! * "Your certificate chain must not include the private CA certificate that you are
//!   importing": the chain is the path ABOVE the certificate, so the certificate being
//!   imported is not one of its links.
//! * Only the extensions the operation lists may be marked critical in the certificate or in
//!   any certificate of its chain ([`EXTENSIONS_ALLOWED_CRITICAL`]), and Amazon Web Services
//!   Private CA "will also reject any other extension marked as critical not contained on
//!   the preceding list of allowed extensions". An entry of that list that does not merely
//!   permit the mark but requires it ([`EXTENSIONS_REQUIRED_CRITICAL`]) is rejected the other
//!   way round as well: carried without the mark
//!   ([`breaks_a_critical_extension_rule`]).
//!
//! Who signed a certificate is read off the certificate's own issuer name: it is the
//! authority the certificate NAMES as having issued it, compared as the entity it names
//! ([`super::same_distinguished_name`]). The signatures of the path above the certificate are
//! verified where the in-process cryptography provider can verify them
//! ([`super::chains_up_to`]), which is the same limit that module documents for every
//! signature this service judges.

use super::*;

/// The certificate extensions an imported CA certificate, and every certificate of its
/// chain, may mark CRITICAL.
///
/// The list `ImportCertificateAuthorityCertificate` publishes, in the order it publishes it:
/// authority key identifier, basic constraints ("must be marked critical"), certificate
/// policies, extended key usage, inhibit anyPolicy, issuer alternative name, key usage, name
/// constraints, policy mappings, subject alternative name, subject directory attributes,
/// subject key identifier and subject information access. Every other extension — the four
/// the same documentation names (authority information access, CRL distribution points,
/// freshest CRL, policy constraints) and any extension at all outside this list — is
/// rejected when it is marked critical. The one entry the list qualifies — basic constraints,
/// "must be marked critical" — is also required to carry the mark
/// ([`EXTENSIONS_REQUIRED_CRITICAL`]).
pub const EXTENSIONS_ALLOWED_CRITICAL: &[ObjectIdentifier] = &[
    oid::AUTHORITY_KEY_IDENTIFIER,
    oid::BASIC_CONSTRAINTS,
    oid::CERTIFICATE_POLICIES,
    oid::EXTENDED_KEY_USAGE,
    oid::INHIBIT_ANY_POLICY,
    oid::ISSUER_ALT_NAME,
    oid::KEY_USAGE,
    oid::NAME_CONSTRAINTS,
    oid::POLICY_MAPPINGS,
    oid::SUBJECT_ALT_NAME,
    oid::SUBJECT_DIRECTORY_ATTRIBUTES,
    oid::SUBJECT_KEY_IDENTIFIER,
    oid::SUBJECT_INFORMATION_ACCESS,
];

/// The extensions of that same published list whose entry REQUIRES the critical mark rather
/// than merely permitting it — basic constraints, the one entry the list qualifies with
/// "must be marked critical".
///
/// An extension here is judged in both directions: marked critical it is allowed (it is one
/// of [`EXTENSIONS_ALLOWED_CRITICAL`]), and carried WITHOUT the mark it is rejected, in the
/// imported CA certificate and in every certificate of its chain alike. A certificate that
/// does not carry the extension at all states nothing about it and is judged on its other
/// extensions only.
pub const EXTENSIONS_REQUIRED_CRITICAL: &[ObjectIdentifier] = &[oid::BASIC_CONSTRAINTS];

/// Whether `certificate` is self-signed: it names its own subject as its issuer, so no other
/// authority stands above it and the certificate is a trust anchor.
///
/// The names are compared as the entities they name ([`same_distinguished_name`]), the same
/// comparison that answers whether one certificate of a path issued the one below it.
pub fn is_self_signed(certificate: &Certificate) -> bool {
    same_distinguished_name(
        &certificate.tbs_certificate.issuer,
        &certificate.tbs_certificate.subject,
    )
}

/// Whether `chain` carries `certificate` itself.
///
/// Compared as the DER each certificate is, which is what identifies one certificate: the
/// chain is the path above the certificate being imported, so a chain carrying that
/// certificate is not a path at all.
pub fn chain_carries(certificate: &Certificate, chain: &[Certificate]) -> bool {
    let Ok(imported) = certificate.to_der() else {
        return false;
    };
    chain
        .iter()
        .any(|link| link.to_der().is_ok_and(|link| link == imported))
}

/// Whether `certificate`, or any certificate of `chain`, states an extension's criticality
/// otherwise than the operation's published list allows: an extension marked critical that is
/// not one of [`EXTENSIONS_ALLOWED_CRITICAL`], or one of [`EXTENSIONS_REQUIRED_CRITICAL`]
/// carried without the mark.
///
/// What is judged is the CRITICAL mark alone, which is the only thing the published list
/// says anything about: an extension the list neither names nor requires says the same thing
/// to a relying party that recognises it whether or not it is marked, so it is not read.
pub fn breaks_a_critical_extension_rule(
    certificate: &Certificate,
    chain: &[Certificate],
) -> bool {
    ::std::iter::once(certificate)
        .chain(chain)
        .any(breaks_a_critical_extension_rule_itself)
}

/// Whether ONE certificate states an extension's criticality otherwise than the list allows.
fn breaks_a_critical_extension_rule_itself(certificate: &Certificate) -> bool {
    certificate
        .tbs_certificate
        .extensions
        .iter()
        .flatten()
        .any(|extension| {
            if extension.critical {
                !EXTENSIONS_ALLOWED_CRITICAL.contains(&extension.extn_id)
            } else {
                EXTENSIONS_REQUIRED_CRITICAL.contains(&extension.extn_id)
            }
        })
}

/// What Amazon Web Services Private CA answers a CA certificate whose self-signedness is not
/// the one the CA's `CertificateAuthorityType` requires: one sentence stating what the
/// certificate is and the type it therefore cannot be imported for.
///
/// `self_signed` is what the presented certificate is, and `ca_type` the member the CA was
/// created with, which is the ONE value the sentence carries — as the type's own word, the
/// way a type is spelled in prose ([`certificate_authority_type_word`]). Everything else is
/// fixed text, so the two refusals this covers are mirror images of each other.
pub fn self_signedness_requirement_message(ca_type: &str, self_signed: bool) -> String {
    let state = if self_signed {
        "is self-signed"
    } else {
        "is not self-signed"
    };
    format!(
        "The CA certificate {state} and hence can not be imported for a CA with type {}.",
        certificate_authority_type_word(ca_type)
    )
}

/// A `CertificateAuthorityType` member as the type's word in a sentence: the member's own
/// letters, capitalised (`ROOT` -> `Root`), since the member is written in the upper case an
/// enumeration member is declared in and a sentence names the type rather than the member.
pub fn certificate_authority_type_word(ca_type: &str) -> String {
    let mut characters = ca_type.chars();
    match characters.next() {
        None => String::new(),
        Some(first) => {
            first.to_uppercase().collect::<String>() + &characters.as_str().to_lowercase()
        }
    }
}

/// What Amazon Web Services Private CA answers an import that presents no `CertificateChain`
/// for a CA whose type requires one: one sentence about the chain, carrying no value of the
/// request or of the store.
pub const EMPTY_CERTIFICATE_CHAIN_MESSAGE: &str = "Certificate chain cannot be empty.";

impl CertificateAuthorityRecord {
    /// The sentence refusing `certificate` for this CA's `CertificateAuthorityType`, when its
    /// self-signedness is not the one that type requires — and `None` when the authority that
    /// signed it is the one this kind of CA's certificate is signed by.
    ///
    /// A ROOT CA is a trust anchor, so its certificate is the one it signed for itself; a
    /// SUBORDINATE CA holds a certificate another authority issued to it, which is the
    /// authority that can revoke that certificate. So the two refusals are mirror images:
    /// a root presenting a certificate some other authority issued, and a subordinate
    /// presenting a self-signed one. Either is a certificate that is INELIGIBLE for this kind
    /// of CA however well it matches the CA's own certification request, which is why it is
    /// answered as the modelled invalid request rather than as a mismatch of the certificate's
    /// fields against that request ([`CertificateMismatch`]).
    pub fn self_signedness_requirement_refusal(
        &self,
        certificate: &Certificate,
    ) -> Option<String> {
        let self_signed = is_self_signed(certificate);
        let required_self_signed = self.ca_type == CA_TYPE_ROOT;
        (self_signed != required_self_signed)
            .then(|| self_signedness_requirement_message(&self.ca_type, self_signed))
    }

    /// Whether a CA of this kind has to be presented a `CertificateChain` with the
    /// certificate it takes: "This parameter must be supplied when you import a subordinate
    /// CA. When you import a root CA, there is no chain."
    /// (`ImportCertificateAuthorityCertificateRequest$CertificateChain` docs.)
    ///
    /// The member is modelled as an optional blob of 0..2097152 bytes, so the requirement is
    /// one this service holds a request to rather than one the model states: a subordinate
    /// CA's certificate is issued by an authority above it, and the chain is the path a
    /// relying party builds up to that authority's trust anchor, so a subordinate without one
    /// would serve certificates nothing can verify.
    pub fn requires_a_certificate_chain(&self) -> bool {
        self.ca_type == CA_TYPE_SUBORDINATE
    }

    /// Install `certificate` (and the `chain` presented with it) as the certificate this CA
    /// holds, as of `now`.
    ///
    /// `presented` is that same certificate decoded, which is what the CA's validity window is
    /// read off: both instants are properties of the certificate it has just taken, and its
    /// NotAfter is the limit every certificate this CA goes on to issue has to fit inside.
    ///
    /// The status: a CA that was waiting for a certificate, or whose certificate had run out,
    /// is in service with the one it has just taken, while one an administrator DISABLED stays
    /// disabled — a CA "can be disabled and enabled" through `UpdateCertificateAuthority`
    /// alone, so taking a certificate is not what re-enables it.
    pub fn install_own_certificate(
        &mut self,
        certificate: String,
        chain: Option<String>,
        presented: &Certificate,
        now: SystemTime,
    ) {
        self.ca_certificate_pem = Some(certificate);
        self.ca_certificate_chain_pem = chain;
        if self.status != STATUS_DISABLED {
            self.status = STATUS_ACTIVE.to_string();
        }
        self.last_state_change_at = now;
        let (not_before, not_after) = certificate_validity_window(presented);
        self.not_before = Some(not_before);
        self.not_after = Some(not_after);
    }

    /// The certificate this CA was activated with, decoded, when it holds one this service
    /// can read.
    ///
    /// The ONE decode of that certificate: what the CA reports about the certificate it
    /// holds — its serial number, its validity window, whether it signed itself — is read
    /// off the certificate rather than off a second copy of those values.
    pub fn own_certificate(&self) -> Option<Certificate> {
        let der = parse_pem_block(self.ca_certificate_pem.as_deref()?, PEM_LABEL_CERTIFICATE)?;
        Certificate::from_der(&der).ok()
    }
}
