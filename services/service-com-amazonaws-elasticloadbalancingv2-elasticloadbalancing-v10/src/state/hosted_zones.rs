// SPDX-License-Identifier: CC0-1.0

//! The Route 53 hosted zone Elastic Load Balancing publishes per Region and load balancer
//! family, which a reported load balancer's `CanonicalHostedZoneId` names.

use super::*;

/// The published hosted zone of a load balancer of `family` in `region`, or `None` when
/// the service publishes none for it — a Region the published table does not carry, or a
/// Gateway Load Balancer, which is reached through its own VPC endpoints rather than
/// through a DNS name a hosted zone resolves.
///
/// The ids themselves are the workspace's one reading of that published table
/// ([`::service_common::elb_hosted_zones`]), because the service that REPORTS the id of the
/// zone a load balancer is aliased through and the DNS service that holds an `AliasTarget`
/// declared under that id against the names the zone holds have to agree on every one of them.
/// Which COLUMN a load balancer reads is this service's own: Application Load Balancers share
/// their Region's zone with the Classic load balancers, and Network Load Balancers have their
/// own.
pub fn canonical_hosted_zone_id(region: &str, family: LoadBalancerFamily) -> Option<&'static str> {
    let entry = ::service_common::elb_hosted_zones::elb_hosted_zones(region)?;
    match family {
        LoadBalancerFamily::Application => Some(entry.application),
        LoadBalancerFamily::Network => Some(entry.network),
        LoadBalancerFamily::Gateway => None,
    }
}
