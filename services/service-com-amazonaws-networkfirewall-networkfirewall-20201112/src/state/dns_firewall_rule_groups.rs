// SPDX-License-Identifier: CC0-1.0

//! Whether the Route 53 Resolver DNS Firewall rule group a firewall policy's
//! resolved IP validation names is one this account can reach, as the service
//! that OWNS that rule group reports it.
//!
//! A DNS Firewall rule group is not a resource of this service: it is Route 53
//! Resolver's, minted by `CreateFirewallRuleGroup` and read back by
//! `GetFirewallRuleGroup` there. A firewall policy only POINTS at one —
//! `Route53ResolvedIPValidation$DNSFirewallRuleGroupId` is "the ID of the Route 53
//! Resolver DNS Firewall rule group that determines which VPCs' DNS resolutions
//! count for resolved IP validation", and the same documentation states the rule
//! this module implements: the id "must also exist and be accessible from your
//! account. Network Firewall validates this when you create or update the policy."
//!
//! So the question is put where the answer lives, reached the way any emulated
//! service reaches another: the AWS SDK driven over the emulator's own in-process
//! transport through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]). No socket is opened,
//! no name is resolved, and the endpoint it addresses is built from the Region
//! label alone — no part of a caller's request names the peer this hop asks.
//!
//! A rule group this emulator cannot ask about resolves NOTHING and refuses
//! nothing — there is no Route 53 Resolver in this process (a deployment running
//! Network Firewall alone), or the ask failed for a reason that is not "this
//! account has no such rule group". Only the owner's own answer grounds a refusal,
//! which is the discipline every other ask this service makes of a peer follows
//! ([`super::firewall_endpoints`], [`super::log_destinations`]); an unanswered ask
//! is traced at `warn`.
//!
//! Nothing here holds this service's store: the ask is awaited with no guard held,
//! under the one bound this crate puts on an ask of another service
//! ([`super::peer_answers`]), so a policy write can never wait on a peer
//! indefinitely.

use crate::ops::types::Route53ResolvedIPValidation;

/// What a policy whose resolved IP validation names a DNS Firewall rule group
/// this account cannot reach is refused with (`InvalidRequestException`, client,
/// HTTP 400 — "your request references an ARN that is malformed, or corresponds
/// to a resource that isn't valid in the context of the request").
///
/// Entirely FIXED text: it interpolates neither the rule group id the request
/// carried nor the policy it was submitted for, so nothing of the request appears
/// in it.
pub const UNREACHABLE_RULE_GROUP_MESSAGE: &str =
    "Given DNS firewall rule group does not exist or is inaccessible from account";

/// The error code Route 53 Resolver refuses a read of a rule group this account
/// has none of with (`GetFirewallRuleGroup` models `ResourceNotFoundException`,
/// "the specified resource doesn't exist"), which is what says the rule group is
/// not reachable rather than that the ask failed.
const RULE_GROUP_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// Why the resolved IP validation a policy document carries cannot be served, as
/// the message the refusal carries, or `None` when it names a rule group Route 53
/// Resolver holds — and `None` for a document that configures no resolved IP
/// validation at all, which names no rule group to resolve.
///
/// Both generations of firewall policy carry the same
/// `Route53ResolvedIPValidation` shape, so every policy write resolves its
/// reference here, whichever document it arrived in.
///
/// Call it with NO store guard held — it awaits.
pub async fn validation_breach(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    validation: Option<&Route53ResolvedIPValidation>,
) -> Option<String> {
    let rule_group_id = &validation?.dns_firewall_rule_group_id;
    let client = resolver(ctx, region)?;
    let answer = super::peer_answers::answered(
        "the DNS Firewall rule group a policy's resolved IP validation names",
        client
            .get_firewall_rule_group()
            .firewall_rule_group_id(rule_group_id)
            .send(),
    )
    .await;
    let Some(answer) = answer else {
        unresolved(rule_group_id, "Route 53 Resolver did not answer within the bound");
        return None;
    };
    match answer {
        // Route 53 Resolver answered the read, so this account reaches that rule
        // group: the validation the policy configures has something to point at.
        Ok(_) => None,
        Err(error) if not_found(&error) => Some(UNREACHABLE_RULE_GROUP_MESSAGE.to_string()),
        Err(error) => {
            unresolved(
                rule_group_id,
                &::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string(),
            );
            None
        }
    }
}

/// Whether this refusal of the rule-group read is Route 53 Resolver saying the
/// account has no such rule group, rather than a failure to ask it at all.
fn not_found<E: ::aws_sdk_route53resolver::error::ProvideErrorMetadata>(error: &E) -> bool {
    ::aws_sdk_route53resolver::error::ProvideErrorMetadata::code(error)
        == Some(RULE_GROUP_NOT_FOUND_CODE)
}

/// Trace a rule group this emulator could not resolve against its owning service,
/// which refuses nothing (see the module docs).
///
/// At `warn`: a deployment where this ask does not answer is one where no resolved
/// IP validation reference can be resolved, which is worth seeing. The caller's own
/// rule group id is rendered in its escaped `Debug` form, so a value carrying a
/// newline cannot forge a log line.
fn unresolved(rule_group_id: &str, why: &str) {
    ::tracing::warn!(
        rule_group = ?rule_group_id,
        why = %why,
        "the DNS Firewall rule group a policy's resolved IP validation names was not resolved \
         against Route 53 Resolver"
    );
}

/// An AWS SDK client for Route 53 Resolver over the in-process callback into this
/// same emulator, or `None` when `region` is not a Region LABEL.
///
/// Built exactly as this crate's other peer clients are
/// ([`super::firewall_endpoints`]): the callback dispatches IN PROCESS to a service
/// registered in this very emulator, so there is nothing to retry, time out, watch
/// for a stalled stream or cache an identity for, and the endpoint URL is only the
/// address the SDK needs to name the service and the Region it is addressing. The
/// Region a request is signed for is CALLER-SUPPLIED text and ends up in that URL's
/// authority, so it is read as a Region label (`service_common::arn::region_label`,
/// the one place this tree states that grammar) instead of being interpolated as
/// given.
fn resolver(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_route53resolver::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_route53resolver::Config::builder()
        .behavior_version(::aws_sdk_route53resolver::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_route53resolver::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://route53resolver.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_route53resolver::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_route53resolver::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_route53resolver::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_route53resolver::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    Some(::aws_sdk_route53resolver::Client::from_conf(config))
}
