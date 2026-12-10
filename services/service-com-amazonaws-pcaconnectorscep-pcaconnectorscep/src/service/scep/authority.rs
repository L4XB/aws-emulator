// SPDX-License-Identifier: CC0-1.0

//! The ONE read of the certificate Amazon Web Services Private CA holds for the private CA a
//! connector links.
//!
//! Both paths of this plane that need that certificate read it here: `GetCACert`, which
//! publishes it to the device ([`super::ScepDataPlane::get_ca_cert`]), and the enrolment,
//! whose answer is signed by, and whose envelope is opened by, the same certificate
//! ([`super::enrolment`]). The read is one computation — issue that service's own
//! `GetCertificateAuthorityCertificate`, log a call that did not answer, bound the PEM body it
//! answered — so it is written once and the two callers cannot drift apart in what they ask
//! for or in what they accept as an answer.
//!
//! What each caller then takes OUT of that body is its own: `GetCACert` serves the single
//! certificate block as RFC 8894 answers that request with, and the enrolment needs a decoded
//! X.509 certificate to open an envelope with and to sign an answer under.
//!
//! Nothing here is read out of anything this service stored: a CA whose certificate changed,
//! or which no longer exists, is answered as that service answers for it at the instant the
//! request is served.

use ::smithy_server_runtime::OperationContext;

/// The PEM label of an X.509 certificate (RFC 7468 section 5), which is the only block this
/// plane takes a certificate out of.
pub(super) const PEM_LABEL_CERTIFICATE: &str = "CERTIFICATE";

/// How large a PEM body this plane will decode a certificate out of.
///
/// `CertificateBody` is bounded by Amazon Web Services Private CA's own model at 32 KiB; the
/// ceiling here is that bound with room for the PEM framing, so the work one SCEP request
/// costs is bounded whatever the answer carries.
const MAX_CA_CERTIFICATE_BYTES: usize = 64 * 1024;

/// The PEM body Amazon Web Services Private CA holds for `certificate_authority_arn`, read
/// through that service's own `GetCertificateAuthorityCertificate`.
///
/// `None` when that service did not answer the call, when it answered no certificate at all,
/// and when the body it answered is over [`MAX_CA_CERTIFICATE_BYTES`] — the three ways the
/// read comes to no certificate to present, which every caller reports in its own terms.
pub(super) async fn certificate_pem(
    ctx: &OperationContext<'_>,
    region: &str,
    certificate_authority_arn: &str,
) -> Option<String> {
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
    // The ceiling is applied to the body as it arrived, before anything is decoded out of it,
    // so the work one SCEP request costs is bounded whatever the answer carries.
    certificate.filter(|pem| pem.len() <= MAX_CA_CERTIFICATE_BYTES)
}
