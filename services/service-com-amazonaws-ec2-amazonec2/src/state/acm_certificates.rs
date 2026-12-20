// SPDX-License-Identifier: CC0-1.0

//! The ACM certificates the ACCOUNT holds, as the EC2 operations that take a certificate ARN
//! resolve one.
//!
//! A certificate is ACM's resource: `acm:RequestCertificate` and `acm:ImportCertificate` are
//! what create one, and `acm:DescribeCertificate` is what reports it. So an EC2 operation that
//! takes a certificate ARN keeps no copy of the certificate and no second list of which ones
//! exist — it ASKS the service that owns them, over the emulator's in-process callback, and a
//! certificate that service does not hold cannot be presented by a resource this one creates.
//!
//! NOTHING here opens a socket or leaves the host: the transport is
//! `ctx.callback().http_client()`, the emulator's in-process channel into its own services,
//! and the endpoint is only the address that channel resolves ACM by. The credentials are the
//! emulator's own, used to sign this read; they are never returned or logged.
//!
//! READ ONLY: nothing here writes to ACM, and nothing here caches its answer — two reads of
//! one ARN ask that service twice, so a certificate imported between them is seen.

use ::smithy_server_runtime::OperationContext;

/// The endpoint prefix the in-process channel resolves ACM by, which is also the service
/// segment of every certificate ARN this crate reads
/// ([`super::acm_certificate_arn_is_well_formed`]).
const ENDPOINT_PREFIX: &str = "acm";

/// Whether the account holds NO ACM certificate under `certificate_arn`.
///
/// True only when the owning service establishes the absence itself — it answers that it holds
/// no certificate under the ARN (`ResourceNotFoundException`), or that the value is not a
/// certificate ARN it could hold one under (`InvalidArnException`) — or when the value is not
/// an ACM certificate ARN at all, which this crate reads one way for every operation that
/// takes one and needs no call to settle. A dependency that did not answer establishes
/// nothing, so its silence reads as "held" rather than refusing a request for want of another
/// service; the same reading `Connector for SCEP` gives a private CA it could not resolve.
///
/// The ARN is the whole key: it carries the partition, the Region and the account the
/// certificate belongs to, so a value naming another account's or another Region's certificate
/// resolves to nothing — the same answer as an ARN naming nothing at all.
pub async fn acm_certificate_is_absent(
    ctx: &OperationContext<'_>,
    region: &str,
    certificate_arn: &str,
) -> bool {
    if !super::acm_certificate_arn_is_well_formed(certificate_arn) {
        return true;
    }
    let answer = client(ctx, region)
        .describe_certificate()
        .certificate_arn(certificate_arn)
        .send()
        .await;
    let error = match answer {
        Ok(_) => return false,
        Err(error) => error,
    };
    match error.as_service_error() {
        Some(service_error) => {
            service_error.is_resource_not_found_exception()
                || service_error.is_invalid_arn_exception()
        }
        None => {
            ::tracing::warn!(
                certificate = %certificate_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the certificate manager did not answer whether the certificate exists"
            );
            false
        }
    }
}

/// The PEM material ACM hands out for ONE certificate: the certificate itself, and the chain
/// of trust it is sent with.
///
/// Public material only — `acm:GetCertificate` "retrieves a certificate and its certificate
/// chain" and hands out no private key — so nothing secret is carried in one of these.
#[derive(Debug, Clone)]
pub struct AcmCertificateMaterial {
    /// The PEM-encoded certificate (`GetCertificateResponse$Certificate`).
    pub certificate_pem: String,
    /// The PEM-encoded chain of trust sent with it
    /// (`GetCertificateResponse$CertificateChain`), and `None` where that service handed out
    /// none.
    pub certificate_chain_pem: Option<String>,
}

/// The certificate material ACM holds for `certificate_arn`, as that service hands it out —
/// or `None` when it hands out none.
///
/// "Retrieves an Certificate Manager certificate and certificate chain for the certificate
/// specified by an ARN" (`acm:GetCertificate`): ACM is the one record of that material, so it
/// is READ from that service exactly as [`acm_certificate_is_absent`] reads whether a
/// certificate exists at all — over the emulator's in-process callback, signed in the
/// emulator's name, with nothing cached and nothing written.
///
/// `None` for every answer that establishes no material — a value that is not an ACM
/// certificate ARN, a certificate that service holds none under, one it has not issued yet, or
/// a call it did not answer — so a caller embeds or stores the certificate material the account
/// really holds or none at all, never material nobody issued.
pub async fn acm_certificate_material(
    ctx: &OperationContext<'_>,
    region: &str,
    certificate_arn: &str,
) -> Option<AcmCertificateMaterial> {
    if !super::acm_certificate_arn_is_well_formed(certificate_arn) {
        return None;
    }
    match client(ctx, region)
        .get_certificate()
        .certificate_arn(certificate_arn)
        .send()
        .await
    {
        Ok(answer) => Some(AcmCertificateMaterial {
            certificate_pem: handed_out(answer.certificate())?,
            certificate_chain_pem: handed_out(answer.certificate_chain()),
        }),
        Err(error) => {
            ::tracing::debug!(
                certificate = %certificate_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the certificate manager handed out no material for the certificate"
            );
            None
        }
    }
}

/// One PEM member of that answer, exactly as the owning service stated it — byte for byte, so
/// a bundle built from it carries the material that service hands out rather than a reformatted
/// copy. A member it left out and one carrying nothing but whitespace are both material nobody
/// handed out.
fn handed_out(pem: Option<&str>) -> Option<String> {
    pem.filter(|pem| !pem.trim().is_empty())
        .map(str::to_string)
}

/// The chain of trust ACM holds for `certificate_arn`, as that service hands it out — or
/// `None` when it holds none.
///
/// "Certificates forming the requested certificate's chain of trust"
/// (`acm:GetCertificate`'s `CertificateChain`) is the material a client needs to verify the
/// certificate an EC2 resource presents, read out of the one answer this module asks that
/// service for ([`acm_certificate_material`]) and handed on as TEXT a configuration file embeds,
/// so the surrounding whitespace of the PEM body is not part of it.
pub async fn acm_certificate_chain(
    ctx: &OperationContext<'_>,
    region: &str,
    certificate_arn: &str,
) -> Option<String> {
    acm_certificate_material(ctx, region, certificate_arn)
        .await?
        .certificate_chain_pem
        .map(|chain| chain.trim().to_string())
}

/// The ACM client this service reads that service through: the AWS SDK driven over the
/// emulator's own in-process transport, signing in the emulator's name — EC2 reads the
/// certificate a request named with its own service principal.
fn client(ctx: &OperationContext<'_>, region: &str) -> ::aws_sdk_acm::Client {
    let config = ::aws_sdk_acm::Config::builder()
        .behavior_version(::aws_sdk_acm::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_acm::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://{ENDPOINT_PREFIX}.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client is
        // not given. The same goes for caching the identity: the credentials are handed over
        // directly.
        .retry_config(::aws_sdk_acm::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_acm::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_acm::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_acm::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_acm::Client::from_conf(config)
}
