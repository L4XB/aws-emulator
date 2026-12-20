// SPDX-License-Identifier: CC0-1.0

//! Whether the certificate an `SSLCertificateId` names is one a CLASSIC load balancer can
//! actually present — which is not this service's to say.
//!
//! `SSLCertificateId` is "The Amazon Resource Name (ARN) of the SSL certificate", and the
//! certificate it names is another service's resource: a Certificate Manager certificate
//! (`acm:ImportCertificate` / `acm:RequestCertificate` create one and
//! `acm:DescribeCertificate` reports it). So an operation of this API that takes the member
//! keeps no list of which certificates exist — it ASKS the service that owns them, over the
//! emulator's in-process callback ([`smithy_server_runtime::OperationContext::callback`]).
//!
//! THREE facts decide it, and all three are that service's:
//!
//! * WHERE the certificate is. A certificate is a REGIONAL resource and its ARN carries the
//!   Region it belongs to, while a Classic load balancer terminates connections in its own
//!   Region alone — so an ARN of another Region names nothing this load balancer can fetch,
//!   which needs no call to settle.
//! * WHETHER it is there, and whether it has key material behind it. Only an `ISSUED`
//!   certificate has a key to sign a handshake with (`CertificateDetail$Status`), so a
//!   request that never validated, failed, was revoked or expired can be presented by no
//!   listener — which is what `CertificateNotFoundException`'s own documentation states as
//!   "this error might indicate that the certificate is not fully available yet".
//! * WHAT KIND of key it holds. A Classic load balancer serves only some of the key
//!   algorithms Certificate Manager issues ([`CLASSIC_KEY_ALGORITHMS`]); a certificate over
//!   any other key is served by the other load balancer families and not by this one.
//!
//! Every one of them is answered under ONE refusal, the modelled
//! `CertificateNotFoundException` ([`certificate_not_found_message`]), because the caller
//! fixes all three the same way: by naming a certificate this load balancer can serve.
//!
//! A value that is no Certificate Manager certificate ARN is left alone here. A listener may
//! equally present a server certificate uploaded to IAM, whose Region, status and key
//! algorithm are not facts Certificate Manager reports, and the facts this module turns on
//! are the ones it does.
//!
//! Nothing here opens a socket or leaves the host: the transport is the emulator's own
//! in-process channel into its own services, and the endpoint is only the address that
//! channel resolves the owning service by. The credentials are the emulator's own, used to
//! sign the read, and are never returned or logged.
//!
//! READ ONLY, and nothing is cached: two reads of one ARN ask twice, so a certificate
//! imported between them is seen. How many reads one call makes is bounded before any of
//! them runs — a request naming more listeners than a load balancer may hold is refused
//! first — so a caller cannot drive an unbounded number of them. An owning service that did
//! not ANSWER establishes nothing, so its silence reads as "usable" rather than refusing a
//! request for want of another service — a refusal is never assumed from silence, exactly as
//! the placement facts [`super::resolve_subnet_placement`] reads off EC2 are not.

use ::smithy_server_runtime::OperationContext;

/// The key algorithms a Classic load balancer can serve a handshake with, spelled as the
/// model that holds the certificate names them (`smithy_query(query="shape",
/// shape="com.amazonaws.acm#KeyAlgorithm")`).
///
/// Source: the SSL-certificate section of the Classic Load Balancers Guide, which publishes
/// RSA keys of 1024 and 2048 bits as the ones a Classic load balancer supports. An
/// elliptic-curve certificate and a longer RSA key are presented by the Application and
/// Network load balancer families, whose own model is the sibling one — not by this family.
pub const CLASSIC_KEY_ALGORITHMS: &[&str] = &["RSA_1024", "RSA_2048"];

/// How this service states `CertificateNotFound` — "The specified ARN does not refer to a
/// valid SSL certificate in AWS Identity and Access Management (IAM) or AWS Certificate
/// Manager (ACM)".
///
/// Elastic Load Balancing's own sentence for the code: the fixed text, plus the one variable
/// part the caller can act on — the value the request carried in the member. Stated here
/// once, because every operation that resolves a listener's certificate refuses it the same
/// way.
pub fn certificate_not_found_message(ssl_certificate_id: &str) -> String {
    format!("Server Certificate not found for the key: {ssl_certificate_id}")
}

/// The first of `ssl_certificate_ids` a listener of a load balancer in `region` cannot
/// present — what an operation that resolves a requested certificate refuses on, read in the
/// order the request listed them.
///
/// Called with this service's store NOT locked: every answer comes from another service, and
/// no store of this one is held across the call.
pub async fn unusable_certificate<'a>(
    ctx: &OperationContext<'_>,
    region: &str,
    ssl_certificate_ids: &[&'a str],
) -> Option<&'a str> {
    for ssl_certificate_id in ssl_certificate_ids {
        if certificate_is_unusable(ctx, region, ssl_certificate_id).await {
            return Some(ssl_certificate_id);
        }
    }
    None
}

/// Whether a listener of a load balancer in `region` cannot present the certificate
/// `ssl_certificate_id` names.
///
/// `false` is "nothing establishes that it cannot": the certificate is there, in this
/// Region, issued and over a key this family serves — or the owning service did not answer,
/// or the value names no certificate of that service at all.
async fn certificate_is_unusable(
    ctx: &OperationContext<'_>,
    region: &str,
    ssl_certificate_id: &str,
) -> bool {
    if !::service_common::arn::ACM_CERTIFICATE.admits(ssl_certificate_id) {
        return false;
    }
    // The Region the certificate belongs to is written in its own ARN, and a load balancer
    // of this Region presents only a certificate of this Region.
    let belongs_to = ::service_common::arn::parse(ssl_certificate_id)
        .map(|arn| arn.region)
        .unwrap_or_default();
    if !belongs_to.is_empty() && belongs_to != region {
        return true;
    }
    match reported_certificate(ctx, region, ssl_certificate_id).await {
        ReportedCertificate::Absent => true,
        ReportedCertificate::Held {
            issued,
            key_algorithm,
        } => {
            // A certificate reported with no key algorithm at all establishes nothing about
            // its key, so nothing is refused on it.
            !issued || key_algorithm.is_some_and(|reported| !serves_classic_key(&reported))
        }
        ReportedCertificate::Unknown => false,
    }
}

/// Whether a key algorithm Certificate Manager reports is one of
/// [`CLASSIC_KEY_ALGORITHMS`].
///
/// A reader of that service reports the algorithm as the X.509 descriptor, whose family and
/// parameter are joined by a HYPHEN (`RSA-2048`), while its model's own enum spells the same
/// algorithm with an UNDERSCORE (`RSA_2048`) — so the value is read back into the enum's
/// spelling before it is compared, and either spelling names the same key.
fn serves_classic_key(reported: &str) -> bool {
    let named = reported.replacen('-', "_", 1);
    CLASSIC_KEY_ALGORITHMS
        .iter()
        .any(|supported| supported.eq_ignore_ascii_case(&named))
}

/// What Certificate Manager establishes about the certificate an ARN names.
#[derive(Debug, Clone)]
enum ReportedCertificate {
    /// That service holds no certificate under the ARN — including a value it could hold no
    /// certificate under.
    Absent,
    /// It holds one: whether it reports it `ISSUED`, and the key algorithm it reports for
    /// it.
    Held {
        issued: bool,
        key_algorithm: Option<String>,
    },
    /// It did not answer, which establishes nothing at all.
    Unknown,
}

/// The endpoint prefix the in-process channel resolves Certificate Manager by, which is also
/// the vendor field of every Certificate Manager certificate ARN
/// (`::service_common::arn::ACM_CERTIFICATE`).
const ACM_ENDPOINT_PREFIX: &str = "acm";

/// What Certificate Manager reports for the certificate `arn` names, read in `region`.
async fn reported_certificate(
    ctx: &OperationContext<'_>,
    region: &str,
    arn: &str,
) -> ReportedCertificate {
    let answer = acm_client(ctx, region)
        .describe_certificate()
        .certificate_arn(arn)
        .send()
        .await;
    let error = match answer {
        Ok(reported) => {
            let Some(detail) = reported.certificate() else {
                return ReportedCertificate::Unknown;
            };
            return ReportedCertificate::Held {
                // A certificate reported with no status at all establishes nothing about its
                // key material, so it is not read as unpresentable.
                issued: detail.status().is_none_or(|status| {
                    *status == ::aws_sdk_acm::types::CertificateStatus::Issued
                }),
                key_algorithm: detail
                    .key_algorithm()
                    .map(|algorithm| algorithm.as_str().to_string()),
            };
        }
        Err(error) => error,
    };
    match error.as_service_error() {
        // The two answers that establish the absence: that service holds no certificate
        // under the ARN, and that the value is not one it could hold a certificate under.
        Some(refused) => {
            if refused.is_resource_not_found_exception() || refused.is_invalid_arn_exception() {
                ReportedCertificate::Absent
            } else {
                ReportedCertificate::Unknown
            }
        }
        None => {
            ::tracing::debug!(
                certificate = %arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the certificate manager did not answer whether the certificate exists"
            );
            ReportedCertificate::Unknown
        }
    }
}

/// The Certificate Manager client this service resolves a requested certificate through: the
/// AWS SDK driven over the emulator's own in-process transport, so this crate names no other
/// service's crate.
fn acm_client(ctx: &OperationContext<'_>, region: &str) -> ::aws_sdk_acm::Client {
    let config = ::aws_sdk_acm::Config::builder()
        .behavior_version(::aws_sdk_acm::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_acm::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://{ACM_ENDPOINT_PREFIX}.{region}.amazonaws.com"))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Both spellings of a key algorithm name the same key: the descriptor a reader reports
    /// and the enum value a request is written in.
    #[test]
    fn a_key_algorithm_is_read_in_either_spelling() {
        // The rows span the published `KeyAlgorithm` values, in both spellings: the two a
        // Classic load balancer serves and one of each family it does not.
        let rows: &[(&str, bool)] = &[
            ("RSA-2048", true),
            ("RSA_2048", true),
            ("RSA-1024", true),
            ("RSA_1024", true),
            ("RSA-3072", false),
            ("RSA-4096", false),
            ("RSA_4096", false),
            ("EC-prime256v1", false),
            ("EC_prime256v1", false),
            ("EC-secp384r1", false),
            ("EC-secp521r1", false),
            ("", false),
        ];
        for (reported, served) in rows {
            assert_eq!(
                serves_classic_key(reported),
                *served,
                "case {reported:?}: expected served {served}, got {}",
                serves_classic_key(reported)
            );
        }
    }

    /// The refusal names the value the request carried, and nothing else.
    #[test]
    fn the_refusal_names_the_value_the_request_carried() {
        let rows = [
            "arn:aws:acm:us-west-2:000000000000:certificate/11111111-1111-1111-1111-111111111111",
            "arn:aws:iam::000000000000:server-certificate/uploaded",
            "not-an-arn",
        ];
        for ssl_certificate_id in rows {
            assert_eq!(
                certificate_not_found_message(ssl_certificate_id),
                format!("Server Certificate not found for the key: {ssl_certificate_id}"),
                "case {ssl_certificate_id:?}: wrong refusal, got {}",
                certificate_not_found_message(ssl_certificate_id)
            );
        }
    }
}
