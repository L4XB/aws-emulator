// SPDX-License-Identifier: CC0-1.0

//! The CLUSTER a scraper's source names: a fact this service resolves rather than holds.
//!
//! `CreateScraper$source` carries, in its `eksConfiguration` variant, the ARN of the Amazon
//! EKS cluster the scraper collects metrics from (`EksConfiguration$clusterArn`, whose
//! target `ClusterArn` is modelled `@arnReference(type: "AWS::EKS::Cluster")`). A cluster
//! is not a resource of this service: it is Amazon EKS's, so what a request names is
//! resolved against Amazon EKS — `eks:DescribeCluster` over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so this crate names no other
//! service's crate and nothing leaves the process. The sibling of
//! [`super::ec2_subnets`], which resolves the same `source`'s SUBNETS against the service
//! that owns those, and `services/common/src/network.rs` states that contract for every
//! service that places a resource in another service's network.
//!
//! This service only GATES on existence: it stores the `source` the request carried and
//! reports no cluster endpoint, version or network of its own, so there is nothing of the
//! cluster to keep. That reading decides two things, exactly as it does for the subnets:
//!
//! * A hop that could NOT be made (no Amazon EKS in this process, an ARN naming no Region
//!   label this endpoint can be addressed by, an answer that could not be read) is evidence
//!   of nothing, so it refuses nothing and says so at `warn`. A refusal is never assumed
//!   from silence.
//! * What the caller is told is what Amazon EKS ANSWERED — the sentence it states about the
//!   cluster, carried through verbatim inside the envelope the SDK layer that relayed the
//!   call states around it (`service_common::relayed_refusal`), with that answer's own
//!   request id, which is how the service reports a refusal it got from its Amazon EKS hop
//!   rather than wording one of its own.
//!
//! Nothing is cached: a cluster created a moment ago resolves at once, and one that was
//! deleted stops resolving at once.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

use crate::ops::types::Source;

/// The peer this module asks, as the in-process endpoint names it.
const EKS_PEER: &str = "eks";

/// The called service's name as the SDK layer that relayed the call reports it in a
/// relayed refusal's envelope — neither the endpoint prefix above nor the casing of Amazon
/// EKS's `sdkId`.
const EKS_RELAY_SERVICE: &str = "Eks";

/// The resource type an Amazon EKS cluster ARN addresses, which is what its resource field
/// names the cluster after (`cluster/<name>`).
const CLUSTER_RESOURCE_TYPE: &str = "cluster";

/// The Amazon EKS error codes that say a cluster ARN resolves to no cluster the account
/// has: `ResourceNotFoundException` for a name Amazon EKS holds no cluster of, and
/// `InvalidParameterException` for a value that is not a cluster name at all. Both are
/// judgements Amazon EKS states about the very cluster it was asked to resolve, so under
/// either the reference does not resolve.
///
/// Anything else Amazon EKS answers is this emulator failing to ASK rather than Amazon EKS
/// reporting on the cluster, so it grounds no refusal.
const CLUSTER_REFUSAL_CODES: [&str; 2] = ["ResourceNotFoundException", "InvalidParameterException"];

/// An Amazon EKS client for `region` over the in-process callback into this same emulator.
///
/// The endpoint URL is only the address that transport routes on IN PROCESS: no socket is
/// opened, no name is resolved and nothing leaves this process. The credentials are the
/// callback's, which sign this in-process hop and never appear in a response.
///
/// `region` has already been read as a Region LABEL by the caller
/// (`service_common::arn::region_of`, the one place this tree states that grammar), because
/// it comes from a caller-supplied ARN and here it ends up in an endpoint URL's authority.
fn eks(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_eks::Client {
    let config = ::aws_sdk_eks::Config::builder()
        .behavior_version(::aws_sdk_eks::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_eks::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://{EKS_PEER}.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client
        // is not given. The same goes for caching the identity: the credentials the
        // callback hands over are used directly.
        .retry_config(::aws_sdk_eks::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_eks::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_eks::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_eks::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_eks::Client::from_conf(config)
}

/// Why the cluster `source` names cannot be scraped, or `None` when nothing says it cannot
/// — which includes a source naming no cluster at all (the `vpcConfiguration` variant
/// names security groups and subnets rather than a cluster), and every case where Amazon
/// EKS could not be asked, because a refusal has to be grounded in what Amazon EKS answered
/// rather than assumed from silence.
///
/// The cluster is asked about in the Region its OWN ARN names: a cluster name identifies a
/// cluster within one Region, and the ARN is the cluster's address, so that is the endpoint
/// that can answer for it.
///
/// The message is Amazon EKS's own sentence about the cluster, carried through verbatim,
/// followed by the envelope naming the relayed call: the service it was made to, the status
/// Amazon EKS answered it with, that answer's own request id and the one attempt it took.
pub async fn source_cluster_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    source: &Source,
) -> Option<String> {
    // The ARN of the resource the scraper reads from, which is a CLUSTER exactly for the
    // source variant that names one — the same reading `sourceArn` filters on.
    let cluster_arn = super::scraper_source_arn(source)?;
    // A cluster ARN the request boundary admitted names a Region label and a cluster, but a
    // value this reading cannot take those from is one Amazon EKS cannot be ASKED about, so
    // it refuses nothing and says so — the same answer silence gets below.
    let (Some(region), Some(name)) = (
        ::service_common::arn::region_of(cluster_arn, EKS_PEER),
        ::service_common::arn::resource_id_of_type(cluster_arn, CLUSTER_RESOURCE_TYPE),
    ) else {
        ::tracing::warn!(
            "the cluster a scraper's source named carries no Region label and cluster name, \
             so Amazon EKS cannot be asked"
        );
        return None;
    };

    let error = match eks(ctx, region).describe_cluster().name(name).send().await {
        // Amazon EKS answered for the cluster: the account has it, and nothing about the
        // source says the scraper cannot reach it.
        Ok(_) => return None,
        Err(error) => error,
    };

    let service_error = error.as_service_error();
    let code = service_error
        .and_then(ProvideErrorMetadata::code)
        .unwrap_or_default();
    let reason = service_error
        .and_then(ProvideErrorMetadata::message)
        .unwrap_or_default();
    // What Amazon EKS answered refuses this cluster only when it says so in its own error
    // code AND states a sentence to carry through. The status and the request id below are
    // the ones that answer really carried, read off it, because an envelope pairing a
    // service's name with a status or an identifier it did not give misattributes the
    // failure.
    //
    // Anything else is this emulator failing to ASK, which grounds no refusal — and is
    // worth a warning, because a deployment with no Amazon EKS to ask is one where this
    // gate does not run.
    let answered = CLUSTER_REFUSAL_CODES.contains(&code) && !reason.is_empty();
    let (true, Some(response)) = (answered, error.raw_response()) else {
        ::tracing::warn!(
            %region,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the cluster a scraper's source named could not be resolved against Amazon EKS"
        );
        return None;
    };

    let relayed = ::service_common::relayed_refusal::RelayedCall::once(
        EKS_RELAY_SERVICE,
        response.status().as_u16(),
    );
    Some(format!(
        "{reason}{}",
        ::service_common::relayed_refusal::relay_envelope_answered(relayed, response.headers())
    ))
}
