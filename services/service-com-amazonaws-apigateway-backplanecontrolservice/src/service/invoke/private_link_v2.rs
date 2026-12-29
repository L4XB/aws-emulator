// SPDX-License-Identifier: CC0-1.0

//! Resolve a REST API private integration whose target is a load balancer ARN.
//! Restrict delivery to the DNS name published by that exact local load balancer.
//! The existing onward transport still performs the real listener invocation.

use super::{GetIntegrationOutput, RtRequest, VPC_LINK_CONNECTION_TYPE};
use ::smithy_server_runtime::OperationContext;

pub(super) fn uses_v2(route: &GetIntegrationOutput) -> bool {
    route.connection_type.as_deref() == Some(VPC_LINK_CONNECTION_TYPE)
        && route.integration_target.is_some()
}

pub(super) async fn failure(
    ctx: &OperationContext<'_>,
    region: &str,
    route: &GetIntegrationOutput,
    request: &RtRequest,
) -> Option<String> {
    let authority = ::service_common::data_plane_addressing::addressed_authority(
        request.uri(),
        request.headers().get("host"),
    )
    .unwrap_or_default();
    let result = resolve(ctx, region, route).await;
    match result {
        Some(host) if matches_dns(&authority, &host) => None,
        Some(_) => Some("The request does not address the selected load balancer".to_owned()),
        None => Some("No available V2 link and load balancer in the same VPC".to_owned()),
    }
}

fn matches_dns(authority: &str, host: &str) -> bool {
    let Ok(value) = authority.parse::<::http::uri::Authority>() else {
        return false;
    };
    let Ok(endpoint) = host.parse::<::http::uri::Authority>() else {
        return false;
    };
    if authority.contains('@') || host.contains('@') || endpoint.host().is_empty() {
        return false;
    }
    // Local listeners publish a full authority with an ephemeral port.
    // Two load balancers can share the same loopback host.
    if host.contains(':') {
        return endpoint.port_u16().is_some() && authority.eq_ignore_ascii_case(host);
    }
    value.host().eq_ignore_ascii_case(endpoint.host())
}

async fn resolve(
    ctx: &OperationContext<'_>,
    region: &str,
    route: &GetIntegrationOutput,
) -> Option<String> {
    let id = route.connection_id.as_deref().filter(|s| !s.is_empty())?;
    let target = route.integration_target.as_deref()?;
    if ::service_common::arn::region_of(target, "elasticloadbalancing")? != region {
        return None;
    }
    let links = crate::state::api_stage_association::apigatewayv2(ctx, region)?;
    let link = links.get_vpc_link().vpc_link_id(id).send().await.ok()?;
    if link.vpc_link_id()? != id
        || link.vpc_link_status()?.as_str() != "AVAILABLE"
        || link.vpc_link_version()?.as_str() != "V2"
        || link.subnet_ids().is_empty()
    {
        return None;
    }
    let elb = crate::state::load_balancer_state::elastic_load_balancing(ctx, region)?;
    let found = elb
        .describe_load_balancers()
        .load_balancer_arns(target)
        .send()
        .await
        .ok()?;
    let [lb] = found.load_balancers() else {
        return None;
    };
    if lb.load_balancer_arn()? != target
        || !matches!(lb.r#type()?.as_str(), "application" | "network")
    {
        return None;
    }
    let vpc = lb.vpc_id()?;
    let ec2 = crate::state::vpc_endpoints::ec2(ctx, region)?;
    for ids in link.subnet_ids().chunks(64) {
        let response = ec2
            .describe_subnets()
            .set_subnet_ids(Some(ids.to_vec()))
            .send()
            .await
            .ok()?;
        if !ids.iter().all(|id| {
            response.subnets().iter().any(|subnet| {
                subnet.subnet_id() == Some(id.as_str()) && subnet.vpc_id() == Some(vpc)
            })
        }) {
            return None;
        }
    }
    Some(lb.dns_name()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::matches_dns;

    #[test]
    fn only_the_published_authority_is_eligible_for_forwarding() {
        assert!(matches_dns("APP.LOCAL:80", "app.local"));
        assert!(!matches_dns("other.local", "app.local"));
        assert!(!matches_dns("app.local.example", "app.local"));
        assert!(!matches_dns("other@app.local", "app.local"));
        assert!(!matches_dns("", ""));
        assert!(matches_dns("127.0.0.1:31001", "127.0.0.1:31001"));
        assert!(!matches_dns("127.0.0.1:31002", "127.0.0.1:31001"));
        assert!(!matches_dns("127.0.0.1", "127.0.0.1:31001"));
        assert!(!matches_dns("127.0.0.1:31001", "127.0.0.1:bad"));
    }
}
