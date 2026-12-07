// SPDX-License-Identifier: CC0-1.0

//! The LDAPS part of this service's state: how an S3 file gateway talks to its Active
//! Directory domain controllers, as `UpdateSMBLdapsSettings` sets it and
//! `DescribeSMBSettings` reports it.
//!
//! The settings live ON the gateway record ([`super::Gateway::ldaps`]) rather than in a
//! second map keyed by gateway ARN, so a gateway and its transport can never disagree and
//! a deleted gateway takes them with it.
//!
//! A gateway stores two things: the transport of its last successful update, and the CA
//! certificate bundle it last accepted. The bundle is persisted as what a reading REPORTS
//! of it — one entry per certificate, with the subject and issuer names and the expiry
//! read off the certificate itself, and the instant the gateway accepted the bundle — so
//! no handler invents a value and the certificate contents are never kept beyond the read
//! that validated them (`SMBLdapsSettings$Certificates`: "The certificate contents are
//! never returned").

use std::time::SystemTime;

use super::invalid_gateway_request;
use crate::ops::types::{
    InvalidGatewayRequestException, SMBLdapsCertificateInfo, SMBLdapsSettings,
};

/// The transport a gateway uses when it reaches its domain controllers over plain LDAP, as
/// `LdapTransport` spells it (`smithy_query(query="shape",shape="LdapTransport")`: `LDAP |
/// LDAPS`).
pub const LDAP_TRANSPORT: &str = "LDAP";

/// The transport a gateway uses when it reaches them over LDAP on TLS.
pub const LDAPS_TRANSPORT: &str = "LDAPS";

/// The gateway type an FSx File Gateway carries, as `ActivateGatewayInput$GatewayType`
/// lists it ("STORED | CACHED | VTL | FILE_S3 | FILE_FSX_SMB"). It is a FILE gateway, so
/// `DescribeSMBSettings` ("only supported for file gateways") serves it, while
/// `UpdateSMBLdapsSettings` ("only supported for Amazon S3 file gateways") does not.
pub const FSX_SMB_FILE_GATEWAY_TYPE: &str = "FILE_FSX_SMB";

/// The gateway types SMB settings are reported for: the two file gateway types.
pub const FILE_GATEWAY_TYPES: &[&str] = &[super::S3_FILE_GATEWAY_TYPE, FSX_SMB_FILE_GATEWAY_TYPE];

/// The `ActiveDirectoryStatus` of a gateway that is a member of no domain:
/// "DETACHED: Indicates that gateway is not joined to a domain."
pub const ACTIVE_DIRECTORY_STATUS_DETACHED: &str = "DETACHED";

/// How many certificates one CA certificate bundle may carry:
/// `UpdateSMBLdapsSettingsInput$LdapsCaCertificateBundle` documents "Specify 1 to 10 X.509
/// certificates ... If the certificate bundle has more than 10 certificates, the request
/// fails with LdapsCertificateInvalid", and `SMBLdapsCertificateInfoList` is modelled
/// `@length(min: 0, max: 10)`.
pub const MAX_LDAPS_CA_CERTIFICATES: usize = 10;

/// The longest subject or issuer name a reading reports: `SMBLdapsCertificateName` is
/// modelled `@length(min: 1, max: 1024)`.
pub const MAX_CERTIFICATE_NAME_LENGTH: usize = 1024;

/// The `errorCode` a refusal names when the bundle is not one the gateway can store:
/// "LdapsCertificateInvalid: The bundle isn't in PEM format, contains no certificate or
/// more than 10 certificates, contains a certificate that can't be parsed, or contains a
/// private key or another block that isn't a certificate. Nothing is changed."
pub const ERROR_CODE_LDAPS_CERTIFICATE_INVALID: &str = "LdapsCertificateInvalid";

/// The `errorCode` for "LdapsCertificateExpired: At least one certificate in the bundle has
/// expired. Nothing is changed."
pub const ERROR_CODE_LDAPS_CERTIFICATE_EXPIRED: &str = "LdapsCertificateExpired";

/// The `errorCode` for "LdapsCertificateNotFound: You specified LDAPS, but the request has
/// no bundle and the gateway has none stored. Nothing is changed."
pub const ERROR_CODE_LDAPS_CERTIFICATE_NOT_FOUND: &str = "LdapsCertificateNotFound";

/// The member a refusal about the bundle names, spelled the way the API spells it.
const BUNDLE_MEMBER: &str = "LdapsCaCertificateBundle";

/// The PEM label of a certificate message (RFC 7468: `-----BEGIN CERTIFICATE-----`). A
/// block carrying any other label is not a certificate.
const CERTIFICATE_PEM_LABEL: &str = "CERTIFICATE";

/// The PEM label part of a private key block (`PRIVATE KEY`, `RSA PRIVATE KEY`, …), which
/// the bundle documentation calls out by name.
const PRIVATE_KEY_PEM_LABEL: &str = "PRIVATE KEY";

/// The attribute of a certificate subject or issuer a reading reports: the common name
/// (CN), OID 2.5.4.3 (RFC 4519).
const COMMON_NAME_OID: ::x509_cert::der::asn1::ObjectIdentifier =
    ::x509_cert::der::asn1::ObjectIdentifier::new_unwrap("2.5.4.3");

/// One certificate of the bundle a gateway stores, as a reading reports it.
#[derive(Debug, Clone)]
pub struct StoredCertificate {
    /// The common name of the certificate subject, or its whole distinguished name when
    /// the subject carries no common name.
    pub common_name: String,
    /// The same reading of the certificate issuer.
    pub issuer: String,
    /// When the certificate stops being valid, read off its own validity window.
    pub expires_at: SystemTime,
    /// When the gateway accepted the bundle this certificate came in. "All certificates in
    /// one bundle have the same value."
    pub imported_at: SystemTime,
}

impl StoredCertificate {
    /// The `SMBLdapsCertificateInfo` projection `DescribeSMBSettings` reports. A name the
    /// certificate does not state is reported as absent rather than as an empty string,
    /// which `SMBLdapsCertificateName`'s minimum length does not admit.
    pub fn to_certificate_info(&self) -> SMBLdapsCertificateInfo {
        SMBLdapsCertificateInfo {
            common_name: reported_name(&self.common_name),
            issuer: reported_name(&self.issuer),
            expires_at: Some(::aws_smithy_types::DateTime::from(self.expires_at)),
            imported_at: Some(::aws_smithy_types::DateTime::from(self.imported_at)),
        }
    }
}

/// A name a reading reports, or `None` when the certificate states none.
fn reported_name(name: &str) -> Option<String> {
    (!name.is_empty()).then(|| name.to_string())
}

/// What one gateway holds for LDAPS: the transport of its last successful update, and the
/// CA certificate bundle it last accepted.
///
/// Both are `None` on a gateway nothing has updated, which is exactly what the two
/// documented defaults are read from: the transport is reported `LDAP` ("It's LDAP if you
/// have never set the transport") and no `Certificates` list is reported at all ("This
/// field is absent if the gateway has no stored bundle").
#[derive(Debug, Clone, Default)]
pub struct LdapsSettings {
    /// The `LdapTransport` the last successful `UpdateSMBLdapsSettings` set.
    pub transport: Option<String>,
    /// The stored bundle, as a reading reports it. The bundle is REPLACE-ONLY: an update
    /// that carries one replaces it, an update that carries none keeps it, and switching
    /// the transport to `LDAP` keeps it too ("You can't delete a stored bundle").
    pub bundle: Option<Vec<StoredCertificate>>,
}

impl LdapsSettings {
    /// Whether the gateway has a stored bundle, which is what an update to `LDAPS` that
    /// carries no bundle of its own stands on.
    pub fn has_bundle(&self) -> bool {
        self.bundle.is_some()
    }

    /// The transport a reading reports: the one last set, else `LDAP`.
    pub fn reported_transport(&self) -> String {
        self.transport
            .clone()
            .unwrap_or_else(|| LDAP_TRANSPORT.to_string())
    }

    /// The `SMBLdapsSettings` projection `DescribeSMBSettings` reports, computed from the
    /// stored record alone.
    pub fn to_smb_ldaps_settings(&self) -> SMBLdapsSettings {
        SMBLdapsSettings {
            transport: Some(self.reported_transport()),
            certificates: self.bundle.as_ref().map(|bundle| {
                bundle
                    .iter()
                    .map(StoredCertificate::to_certificate_info)
                    .collect()
            }),
        }
    }
}

/// The refusal for a bundle the gateway cannot store, carrying the documented
/// [`ERROR_CODE_LDAPS_CERTIFICATE_INVALID`] and the clause saying which of that code's
/// conditions the bundle met.
pub fn ldaps_certificate_invalid(reason: impl Into<String>) -> InvalidGatewayRequestException {
    invalid_gateway_request(ERROR_CODE_LDAPS_CERTIFICATE_INVALID, reason)
}

/// The refusal for a bundle carrying a certificate whose validity has run out.
pub fn ldaps_certificate_expired() -> InvalidGatewayRequestException {
    invalid_gateway_request(
        ERROR_CODE_LDAPS_CERTIFICATE_EXPIRED,
        format!("At least one certificate in {BUNDLE_MEMBER} has expired."),
    )
}

/// The refusal for an update to `LDAPS` with no bundle in the request and none stored on
/// the gateway.
pub fn ldaps_certificate_not_found() -> InvalidGatewayRequestException {
    invalid_gateway_request(
        ERROR_CODE_LDAPS_CERTIFICATE_NOT_FOUND,
        format!(
            "You specified {LDAPS_TRANSPORT}, but the request has no {BUNDLE_MEMBER} and the \
             gateway has none stored."
        ),
    )
}

/// The certificates a CA certificate bundle carries, as the gateway would store them, or
/// the refusal the bundle earns.
///
/// Every condition the two documented certificate `errorCode` values name is decided here,
/// and nothing is stored unless all of them pass, so a refused update changes nothing. The
/// PEM framing is scanned for its block boundaries and labels only; what is INSIDE a
/// certificate is decoded by the `x509-cert` parser, so the expiry checked against `now`
/// and the names reported are the certificate's own.
pub fn certificates_in_bundle(
    bundle: &str,
    now: SystemTime,
) -> Result<Vec<StoredCertificate>, InvalidGatewayRequestException> {
    use ::x509_cert::der::DecodePem;

    let Some(blocks) = pem_blocks(bundle) else {
        return Err(ldaps_certificate_invalid(format!(
            "{BUNDLE_MEMBER} isn't in PEM format."
        )));
    };
    if blocks.is_empty() {
        return Err(ldaps_certificate_invalid(format!(
            "{BUNDLE_MEMBER} contains no certificate."
        )));
    }
    if let Some(other) = blocks
        .iter()
        .find(|block| block.label != CERTIFICATE_PEM_LABEL)
    {
        return Err(ldaps_certificate_invalid(not_a_certificate(&other.label)));
    }
    if blocks.len() > MAX_LDAPS_CA_CERTIFICATES {
        return Err(ldaps_certificate_invalid(format!(
            "{BUNDLE_MEMBER} contains {} certificates, more than the maximum of {}.",
            blocks.len(),
            MAX_LDAPS_CA_CERTIFICATES
        )));
    }

    let mut stored = Vec::with_capacity(blocks.len());
    for block in &blocks {
        let Ok(read) = ::x509_cert::Certificate::from_pem(block.text.as_bytes()) else {
            return Err(ldaps_certificate_invalid(format!(
                "{BUNDLE_MEMBER} contains a certificate that can't be parsed."
            )));
        };
        let expires_at = read.tbs_certificate.validity.not_after.to_system_time();
        if expires_at <= now {
            return Err(ldaps_certificate_expired());
        }
        stored.push(StoredCertificate {
            common_name: certificate_name(&read.tbs_certificate.subject),
            issuer: certificate_name(&read.tbs_certificate.issuer),
            expires_at,
            imported_at: now,
        });
    }
    Ok(stored)
}

/// The clause for a block the bundle frames that is not a certificate: a private key, which
/// the documentation names, or any other PEM label.
fn not_a_certificate(label: &str) -> String {
    if label.contains(PRIVATE_KEY_PEM_LABEL) {
        return format!("{BUNDLE_MEMBER} contains a private key, which isn't a certificate.");
    }
    format!("{BUNDLE_MEMBER} contains a {label} block, which isn't a certificate.")
}

/// One PEM block the bundle frames: the label its boundaries carry, and the block itself,
/// boundaries included, ready to hand to the parser.
struct PemBlock {
    label: String,
    text: String,
}

/// Every PEM block `bundle` frames, in the order it frames them, or `None` when the text is
/// not PEM at all: a boundary that is not a boundary, a block opened inside another, an end
/// boundary before its begin or carrying a different label, or a block never closed.
///
/// Text OUTSIDE a block is skipped, which is what lets a bundle carry the explanatory lines
/// a certificate export writes around its blocks.
fn pem_blocks(bundle: &str) -> Option<Vec<PemBlock>> {
    const BEGIN: &str = "-----BEGIN ";
    const END: &str = "-----END ";
    const BOUNDARY_TAIL: &str = "-----";

    let mut blocks: Vec<PemBlock> = Vec::new();
    let mut open: Option<PemBlock> = None;
    for line in bundle.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix(BEGIN) {
            let label = rest.strip_suffix(BOUNDARY_TAIL)?.trim();
            if open.is_some() {
                return None;
            }
            open = Some(PemBlock {
                label: label.to_string(),
                text: format!("{line}\n"),
            });
        } else if let Some(rest) = line.strip_prefix(END) {
            let label = rest.strip_suffix(BOUNDARY_TAIL)?.trim();
            let mut block = open.take()?;
            if block.label != label {
                return None;
            }
            block.text.push_str(line);
            block.text.push('\n');
            blocks.push(block);
        } else if let Some(block) = open.as_mut() {
            block.text.push_str(line);
            block.text.push('\n');
        }
    }
    if open.is_some() {
        return None;
    }
    Some(blocks)
}

/// The name a reading reports for a certificate subject or issuer: its common name, else
/// its whole distinguished name, within the length `SMBLdapsCertificateName` admits.
fn certificate_name(name: &::x509_cert::name::Name) -> String {
    for relative in name.0.iter() {
        for attribute in relative.0.iter() {
            if attribute.oid != COMMON_NAME_OID {
                continue;
            }
            let common = String::from_utf8_lossy(attribute.value.value())
                .trim()
                .to_string();
            if !common.is_empty() {
                return within_name_length(common);
            }
        }
    }
    within_name_length(name.to_string())
}

/// `name`, cut to the characters `SMBLdapsCertificateName` admits.
fn within_name_length(name: String) -> String {
    if name.chars().count() <= MAX_CERTIFICATE_NAME_LENGTH {
        return name;
    }
    name.chars().take(MAX_CERTIFICATE_NAME_LENGTH).collect()
}
