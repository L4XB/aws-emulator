// SPDX-License-Identifier: CC0-1.0

//! The certificate a VIEWER's TLS is TERMINATED under at an address of this service, and the
//! TLS server that presents it.
//!
//! An alternate domain name exists so that viewers reach the distribution by the CUSTOMER's
//! own name, and `ViewerCertificate` is what that name is served under: `ACMCertificateArn`
//! is "the Amazon Resource Name (ARN) of the ACM certificate", and a viewer that dials the
//! address the distribution published while asking for the alternate domain name
//! (`SSLSupportMethod` `sni-only` is exactly that) has to be presented THAT certificate — a
//! client verifies the name it asked for against the certificate it is answered with, so an
//! address presenting anything else serves that name to nobody.
//!
//! A certificate is held by Certificate Manager and PRESENTED here, and the material a
//! handshake needs — the leaf, its chain and the private key that matches it — lives in the
//! ONE shared directory the holding service publishes it to
//! ([`::service_common::acm_certificate_key_material`]). This module reads that directory and
//! builds the TLS server the edge answers such a handshake with, through the one selection
//! every presenting service of this tree shares
//! ([`::service_common::acm_certificate_termination`]).
//!
//! WHICH certificate an address of this service names differs by address, exactly as the names
//! it serves do ([`super::edge_server_name`]):
//!
//! * a DISTRIBUTION's own address names the certificate of its `ViewerCertificate`;
//! * a CONNECTION GROUP's routing endpoint names the TENANT's own —
//!   `Customizations$Certificate` is "the Certificate Manager (ACM) certificate" a tenant
//!   overrides its distribution's with, and the routing endpoint is only the address those
//!   tenants' domains are pointed at.
//!
//! A certificate the directory holds NO material for — one named by an `IAMCertificateId`,
//! whose private key the holding service deliberately keeps nowhere, or one whose material the
//! directory's ceiling dropped — leaves the handshake to the core's own TLS server under the
//! emulator's own certificate, which is what every address of this service was served under
//! before: nothing is invented for it.
//!
//! The private key never leaves this process: it is taken off the shared directory to build
//! the handshake key and is named in no log and in no answer.
//!
//! The records are READ, never written: deciding a handshake changes nothing a later caller
//! sees.
//!
//! LOCK ORDER: a caller takes this service's own store first and the shared directory second —
//! the order that directory documents — and holds neither while taking the other.

use std::sync::Arc;

use ::service_common::acm_certificate_key_material::{
    CertificateKeyMaterial, CertificateKeyMaterialDirectory,
};

/// The material the certificate `certificate_arn` is served from, when it covers the server
/// name `server_name` a viewer asked for — and `None` otherwise.
///
/// The coverage is the certificate's own fact, as the holding service parsed the names out of
/// it ([`CertificateKeyMaterial::covers`]), so this address presents a certificate for a name
/// exactly when that certificate carries the name. A certificate the directory holds nothing
/// for, and one that covers some other name, both answer `None`.
#[must_use]
pub fn presented_material(
    directory: &::engine::ServiceState<CertificateKeyMaterialDirectory>,
    certificate_arn: &str,
    server_name: &str,
) -> Option<Arc<CertificateKeyMaterial>> {
    let held = directory.lock().material(certificate_arn)?;
    held.covers(server_name).then_some(held)
}

/// The TLS server configuration one address of this service answers a viewer's handshake with,
/// presenting `material`, or `None` for material no `rustls` provider can run a handshake with
/// — in which case the caller leaves the handshake to the core's own TLS server.
///
/// The protocol versions are the library's own safe defaults, which are TLS 1.2 and TLS 1.3:
/// `ViewerCertificate$MinimumProtocolVersion` names "the security policy that you want
/// CloudFront to use for HTTPS connections with viewers", and every version this process can
/// negotiate at all is at or above the floor each published policy sets — so no policy is
/// narrowed here and none is widened.
///
/// No application protocol is OFFERED: what follows a viewer's handshake at this edge is
/// HTTP/1.1, which a client speaks whether or not the handshake named it.
#[must_use]
pub fn presenting(material: &Arc<CertificateKeyMaterial>) -> Option<Arc<::rustls::ServerConfig>> {
    ::service_common::acm_certificate_termination::server_config(
        ::std::slice::from_ref(material),
        &[],
        None,
    )
}
