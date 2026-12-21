// SPDX-License-Identifier: CC0-1.0

//! The published RDS CA TRUSTSTORE: the certificate-authority bundles a client configures TLS
//! verification for a database connection from.
//!
//! It is not an API operation and no model covers it — it is a set of static HTTPS documents,
//! fetched with a plain `GET` and no credential — but every driver that verifies a database
//! server's certificate needs it: "download the certificate bundle" from
//! `truststore.pki.rds.amazonaws.com` is the step the Amazon RDS User Guide has a client take
//! before it connects with `sslmode=verify-full` or its equivalent. A client that cannot fetch
//! a bundle either turns verification off or cannot connect at all.
//!
//! Two paths are published, as the guide publishes them: the GLOBAL bundle, which carries every
//! authority, and a per-Region bundle, which carries the Region's own
//! ([`bundle_at`]). A path under this host that names neither is served NOTHING: an absent
//! bundle is a 404, not an empty body a client would parse as a truststore.
//!
//! # What the bundle carries
//!
//! One certificate per authority the service PUBLISHES — the same catalog
//! `DescribeCertificates` reports ([`super::CA_CERTIFICATES`]), so the bundle and that report
//! cannot name different authorities — each a real X.509 CA certificate: the subject carries
//! one common name, the authority's own, which begins with the name Amazon RDS gives its
//! authorities ([`AUTHORITY_COMMON_NAME_PREFIX`]); the basic constraints mark it a certificate
//! authority; and the validity window is the `ValidFrom`/`ValidTill` of the catalog row it
//! stands for, so the bundle and the report agree about when each authority is usable.
//!
//! The KEY MATERIAL is this emulator's own: AWS's authorities sign with keys nobody else holds,
//! so a bundle that carried theirs would be a copy of a public certificate whose private half
//! this process could never use to serve a database endpoint. Each certificate is therefore
//! MINTED here, once per process and per bundle ([`bundle_at`] caches them), which is also what
//! makes two fetches of one bundle answer the same bytes.
//!
//! Nothing is written to a file and no key is logged: the bundles live in this process's memory
//! for as long as it runs.

use ::std::collections::BTreeMap;
use ::std::sync::{Mutex, OnceLock};

use super::certificates::{CaCertificate, CA_CERTIFICATES};

/// The host the truststore is published at.
pub const TRUSTSTORE_HOST: &str = "truststore.pki.rds.amazonaws.com";

/// The path of the bundle that carries every authority.
pub const GLOBAL_BUNDLE_PATH: &str = "/global/global-bundle.pem";

/// The name every published authority's common name begins with.
const AUTHORITY_COMMON_NAME_PREFIX: &str = "Amazon RDS";

/// The prefix the published identifier of an authority carries, which the rest of it names the
/// authority by (`rds-ca-ecc384-g1` names `ECC384 G1`).
const CA_IDENTIFIER_PREFIX: &str = "rds-ca-";

/// How many bundles this process holds minted material for at once, so a caller asking for one
/// Region after another cannot grow the process without end. Comfortably above the Region
/// catalog this emulator serves; past it the OLDEST bundle is dropped and minted again if it is
/// asked for.
const MAX_HELD_BUNDLES: usize = 64;

/// The bundles this process has minted, by the path they are published at.
static BUNDLES: OnceLock<Mutex<BTreeMap<String, ::std::sync::Arc<String>>>> = OnceLock::new();

/// The path a Region's own bundle is published at.
pub fn region_bundle_path(region: &str) -> String {
    format!("/{region}/{region}-bundle.pem")
}

/// The bundle published at `path`, or `None` for a path this truststore publishes none at.
///
/// The two published forms are the global bundle and `/<region>/<region>-bundle.pem` for a
/// Region of the published Region table ([`crate::state::published_regions`]) — a Region AWS
/// publishes no endpoint in has no endpoint to verify and so no bundle, which is the same
/// answer as any other absent path.
pub fn bundle_at(path: &str) -> Option<::std::sync::Arc<String>> {
    let bundle = published_bundle(path)?;
    let held = BUNDLES.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut held = held.lock().ok()?;
    if let Some(minted) = held.get(path) {
        return Some(::std::sync::Arc::clone(minted));
    }
    let minted = ::std::sync::Arc::new(minted_bundle(&bundle));
    if held.len() >= MAX_HELD_BUNDLES {
        if let Some(oldest) = held.keys().next().cloned() {
            held.remove(&oldest);
        }
    }
    held.insert(path.to_string(), ::std::sync::Arc::clone(&minted));
    Some(minted)
}

/// Which bundle `path` names.
enum PublishedBundle {
    /// The global bundle, which carries every authority.
    Global,
    /// One Region's bundle, which carries that Region's.
    Region(String),
}

/// The bundle `path` names, or `None` for a path nothing is published at.
fn published_bundle(path: &str) -> Option<PublishedBundle> {
    if path == GLOBAL_BUNDLE_PATH {
        return Some(PublishedBundle::Global);
    }
    let published = crate::state::published_regions();
    let region = published
        .iter()
        .find(|region| path == region_bundle_path(region))?;
    Some(PublishedBundle::Region((*region).to_string()))
}

/// The PEM body of one bundle: one certificate block per published authority, in the order the
/// service publishes them.
fn minted_bundle(bundle: &PublishedBundle) -> String {
    CA_CERTIFICATES
        .iter()
        .filter_map(|authority| minted_certificate(authority, bundle))
        .collect::<Vec<String>>()
        .join("")
}

/// One authority's certificate, as the PEM block the bundle carries.
///
/// `None` for an authority whose validity window this process cannot represent, which is
/// published as no block rather than as a certificate with a window of this emulator's own
/// choosing.
fn minted_certificate(authority: &CaCertificate, bundle: &PublishedBundle) -> Option<String> {
    let key = ::rcgen::KeyPair::generate().ok()?;
    // No subject alternative name: a certificate authority certifies the names its issued
    // certificates carry, it does not serve one itself.
    let mut params = ::rcgen::CertificateParams::new(Vec::<String>::new()).ok()?;
    let mut subject = ::rcgen::DistinguishedName::new();
    subject.push(
        ::rcgen::DnType::CommonName,
        common_name(authority, bundle),
    );
    params.distinguished_name = subject;
    params.not_before = offset_date_time(super::catalog_timestamp(authority.valid_from))?;
    params.not_after = offset_date_time(super::catalog_timestamp(authority.valid_till))?;    params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
    params.key_usages = vec![
        ::rcgen::KeyUsagePurpose::KeyCertSign,
        ::rcgen::KeyUsagePurpose::CrlSign,
        ::rcgen::KeyUsagePurpose::DigitalSignature,
    ];
    Some(params.self_signed(&key).ok()?.pem())
}

/// The ONE common name an authority's certificate carries, in the form Amazon RDS names its
/// authorities: the service's own name, then the Region for a Region's bundle, then the
/// authority's own name read off its published identifier.
fn common_name(authority: &CaCertificate, bundle: &PublishedBundle) -> String {
    let named = authority
        .identifier
        .strip_prefix(CA_IDENTIFIER_PREFIX)
        .unwrap_or(authority.identifier)
        .replace('-', " ")
        .to_ascii_uppercase();
    match bundle {
        PublishedBundle::Global => {
            format!("{AUTHORITY_COMMON_NAME_PREFIX} {named} Root CA")
        }
        PublishedBundle::Region(region) => {
            format!("{AUTHORITY_COMMON_NAME_PREFIX} {region} {named} CA")
        }
    }
}

/// `at` as the date-time type the certificate generator takes a validity bound in.
fn offset_date_time(at: ::aws_smithy_types::DateTime) -> Option<::time::OffsetDateTime> {
    ::time::OffsetDateTime::from_unix_timestamp(at.secs()).ok()
}

/// The media type a PEM bundle is served under.
pub const BUNDLE_CONTENT_TYPE: &str = "application/x-pem-file";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every published path answers a PEM body whose blocks are all certificates, one per
    /// published authority, and a path the truststore publishes nothing at answers nothing. The
    /// rows span the two published forms and the paths either side of them.
    #[test]
    fn every_published_bundle_carries_one_block_per_authority() {
        // (case, path, whether a bundle is published there)
        let rows = [
            ("the global bundle", GLOBAL_BUNDLE_PATH.to_string(), true),
            (
                "a Region's own bundle",
                region_bundle_path("us-east-1"),
                true,
            ),
            (
                "another Region's, which the issue did not name",
                region_bundle_path("eu-west-1"),
                true,
            ),
            (
                "a Region this emulator does not serve",
                region_bundle_path("xx-nowhere-9"),
                false,
            ),
            (
                "a bundle name no Region publishes",
                "/us-east-1/other-bundle.pem".to_string(),
                false,
            ),
            ("the host's root", "/".to_string(), false),
            (
                "the global bundle's directory",
                "/global/".to_string(),
                false,
            ),
        ];

        for (case, path, published) in rows {
            let bundle = bundle_at(&path);
            assert_eq!(
                bundle.is_some(),
                published,
                "case {case:?}: expected a bundle to be published={published}, got {:?}",
                bundle.is_some()
            );
            let Some(bundle) = bundle else {
                continue;
            };
            let blocks = bundle.matches("-----BEGIN CERTIFICATE-----").count();
            assert_eq!(
                blocks,
                CA_CERTIFICATES.len(),
                "case {case:?}: expected one block per published authority, got {blocks}"
            );
            assert_eq!(
                bundle.matches("-----END CERTIFICATE-----").count(),
                blocks,
                "case {case:?}: every block is closed, got {bundle}"
            );
            // Two fetches of one bundle answer the same bytes: the material is minted once.
            let again = bundle_at(&path).expect("the bundle is published");
            assert_eq!(
                again.as_str(),
                bundle.as_str(),
                "case {case:?}: two fetches of one bundle answer the same body"
            );
        }
    }

    /// RULE: each block's subject carries exactly ONE common name, and it names an Amazon RDS
    /// authority.
    #[test]
    fn every_authority_is_named_as_an_amazon_rds_authority() {
        // (case, bundle, the name the common name carries beyond the service's own)
        let rows = [
            ("the global bundle", PublishedBundle::Global, "Root CA"),
            (
                "a Region's bundle",
                PublishedBundle::Region("us-east-1".to_string()),
                "us-east-1",
            ),
        ];
        for (case, bundle, carried) in rows {
            for authority in CA_CERTIFICATES {
                let name = common_name(authority, &bundle);
                assert!(
                    name.starts_with(&format!("{AUTHORITY_COMMON_NAME_PREFIX} ")),
                    "case {case:?}: {name:?} names an Amazon RDS authority"
                );
                assert!(
                    name.contains(carried),
                    "case {case:?}: expected {name:?} to carry {carried:?}"
                );
            }
        }
    }
}
