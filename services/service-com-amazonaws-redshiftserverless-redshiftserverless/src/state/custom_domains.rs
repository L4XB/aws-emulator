// SPDX-License-Identifier: CC0-1.0

//! A custom hostname belongs to one workgroup. The workgroup is the source of truth
//! for GetWorkgroup, ListWorkgroups and ListCustomDomainAssociations. A rotation
//! changes the certificate only. No listener or VPC setting changes here.
//! https://docs.aws.amazon.com/redshift-serverless/latest/APIReference/API_UpdateCustomDomainAssociation.html

use super::{service_state, ComAmazonawsRedshiftserverlessRedshiftserverlessState as Store};
use crate::ops::types::Workgroup;
use aws_smithy_types::DateTime;
use service_common::acm_certificate_associations::CertificateAssociationDirectory;
use smithy_server_runtime::OperationContext;
use std::time::{Duration, SystemTime};

pub(crate) enum Change<'a> {
    Create(&'a str),
    Rotate(&'a str),
    Remove,
}

pub(crate) enum Problem {
    MissingGroup,
    MissingAssociation,
    Conflict,
    Invalid(String),
    Unavailable,
}

fn check(state: &Store, group: &str, domain: &str, op: &Change<'_>) -> Result<String, Problem> {
    let record = state.workgroups.get(group).ok_or(Problem::MissingGroup)?;
    let owner = &record.workgroup;
    match op {
        Change::Create(_) => {
            if owner.custom_domain_name.is_some()
                || state.workgroup_with_custom_domain(domain).is_some()
            {
                return Err(Problem::Conflict);
            }
        }
        Change::Rotate(_) | Change::Remove => {
            if owner.custom_domain_name.as_deref() != Some(domain) {
                return Err(Problem::MissingAssociation);
            }
        }
    }
    owner.workgroup_arn.clone().ok_or(Problem::Unavailable)
}

fn invalid_certificate() -> Problem {
    Problem::Invalid(
        "Supply an issued, unexpired ACM certificate covering the custom domain in this Region."
            .into(),
    )
}

pub(crate) fn validate_domain(domain: &str) -> Result<(), Problem> {
    match super::temporary_credentials::custom_domain_name_refusal(domain) {
        Some(message) => Err(Problem::Invalid(message)),
        None => Ok(()),
    }
}

/// Only ACM can answer whether the supplied certificate covers this name.
/// Do not infer issuance or an expiration date from a well-formed ARN.
async fn expiry(
    ctx: &OperationContext<'_>,
    domain: &str,
    certificate: &str,
) -> Result<DateTime, Problem> {
    let region = super::request_region(ctx);
    let region = service_common::arn::region_label(&region).ok_or_else(invalid_certificate)?;
    if !service_common::arn::ACM_CERTIFICATE.admits(certificate)
        || !service_common::arn::parse(certificate).is_some_and(|arn| arn.region == region)
    {
        return Err(invalid_certificate());
    }
    use aws_sdk_acm::config as acm;
    let config = aws_sdk_acm::Config::builder()
        .behavior_version(acm::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(acm::Region::new(region.to_string()))
        .endpoint_url(format!("https://acm.{region}.amazonaws.com"))
        .retry_config(acm::retry::RetryConfig::disabled())
        .timeout_config(acm::timeout::TimeoutConfig::disabled())
        .identity_cache(acm::IdentityCache::no_cache())
        .stalled_stream_protection(acm::StalledStreamProtectionConfig::disabled())
        .build();
    let result = aws_sdk_acm::Client::from_conf(config)
        .describe_certificate()
        .certificate_arn(certificate)
        .send()
        .await
        .map_err(|error| {
            if error.as_service_error().is_some_and(|e| {
                e.is_resource_not_found_exception() || e.is_invalid_arn_exception()
            }) {
                invalid_certificate()
            } else {
                Problem::Unavailable
            }
        })?;
    let detail = result.certificate().ok_or(Problem::Unavailable)?;
    let until = detail.not_after().ok_or_else(invalid_certificate)?;
    let now = DateTime::from(SystemTime::now());
    let covers =
        |name: &str| service_common::acm_certificate_key_material::name_covers(name, domain);
    if detail.certificate_arn() != Some(certificate)
        || detail.status().map(|s| s.as_str()) != Some("ISSUED")
        || until <= &now
        || detail.not_before().is_some_and(|start| start > &now)
        || !(detail.domain_name().is_some_and(covers)
            || detail
                .subject_alternative_names()
                .iter()
                .any(|name| covers(name)))
    {
        return Err(invalid_certificate());
    }
    Ok(*until)
}

/// Acquire the shared ACM directory after the workgroup lock, never in the inverse order.
pub(crate) fn publish<Eng: Send + Sync + 'static>(
    engine: &Eng,
    resource: &str,
    certificate: Option<&str>,
) {
    if let Some(engine) = (engine as &dyn std::any::Any).downcast_ref::<engine::InMemoryEngine>() {
        let directory = engine.state::<CertificateAssociationDirectory>();
        let mut directory = directory.lock();
        let now = SystemTime::now();
        directory.record_resource(resource, certificate, now, Duration::ZERO);
        directory.materialize_due(now);
    }
}

pub(crate) async fn change<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    group: &str,
    domain: &str,
    op: Change<'_>,
) -> Result<Workgroup, Problem> {
    validate_domain(domain)?;
    let domain = domain.to_ascii_lowercase();
    let state = service_state(engine).ok_or(Problem::Unavailable)?;
    let owner = check(&state.lock(), group, &domain, &op)?;
    let certificate = match op {
        Change::Create(arn) | Change::Rotate(arn) => Some(arn),
        Change::Remove => None,
    };
    let until = match certificate {
        Some(arn) => Some(expiry(ctx, &domain, arn).await?),
        None => None,
    };
    // A competing creation, removal or group replacement can happen during
    // the ACM call. Commit only against the same group and a still-valid edge.
    let mut store = state.lock();
    store.settle_due_transitions();
    if check(&store, group, &domain, &op)? != owner {
        return Err(Problem::Conflict);
    }
    let record = store
        .workgroups
        .get_mut(group)
        .ok_or(Problem::MissingGroup)?;
    let item = &mut record.workgroup;
    item.custom_domain_name = certificate.map(|_| domain);
    item.custom_domain_certificate_arn = certificate.map(str::to_owned);
    item.custom_domain_certificate_expiry_time = until;
    publish(engine, &owner, certificate);
    Ok(item.clone())
}
