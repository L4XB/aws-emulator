// SPDX-License-Identifier: CC0-1.0

//! The NETWORK a project or a compute fleet is attached to: whether the subnets and the
//! security groups a `VpcConfig` names really belong to the VPC it names.
//!
//! # The rule this module implements
//!
//! A `VpcConfig` is one coherent attachment: "The ID of the Amazon VPC", "A list of one or
//! more subnet IDs in your Amazon VPC" and "A list of one or more security groups IDs in
//! your Amazon VPC" (`smithy_query(query="shape",shape="VpcConfig")`). A subnet belongs to
//! exactly one VPC and so does a security group, so an attachment naming one of another VPC
//! could never be made: no build environment can hold an interface in a subnet outside the
//! VPC it is placed in, or be governed by a group that polices traffic in a different one.
//! Such a configuration is therefore refused where it is submitted, with the modelled
//! `InvalidInputException` (HTTP 400), and nothing is persisted.
//!
//! Neither subnets nor security groups are resources of this service: they are Amazon EC2's.
//! So which VPC each one belongs to is answered by the service that OWNS them, over the
//! in-process callback ([`smithy_server_runtime::OperationContext::callback`]) — the way
//! this crate already asks IAM about a service role and S3 about an artifacts bucket — and
//! never from a record or a derivation of this service's own
//! (`services/common/src/network.rs` states why there is one answer to such a question).
//!
//! This service only GATES on the answer and keeps nothing of the network, so an identifier
//! EC2 reports nothing for refuses nothing: the mismatch has to be grounded in a VPC EC2
//! ANSWERED with. An emulator with no EC2 to ask, or a read that failed, is likewise
//! evidence of nothing and the request is left to the other rules.

use crate::ops::types::VpcConfig;

/// The `DescribeSubnets` filter that selects subnets BY ID (`subnet-id`, listed by that
/// operation's own `Filters` documentation), and the `DescribeSecurityGroups` filter that
/// selects groups by id (`group-id`, likewise).
///
/// A FILTER is what asks the question rather than the per-id request member: an identifier
/// the account holds no such resource for is then an absent row instead of a failure of the
/// whole read, so every identifier the request named is still resolved against what EC2 does
/// hold.
const SUBNET_ID_FILTER: &str = "subnet-id";

/// See [`SUBNET_ID_FILTER`].
const GROUP_ID_FILTER: &str = "group-id";

/// What CodeBuild states when the subnets a `vpcConfig` names are not in the VPC it names.
///
/// WHOLLY FIXED text: the refusal names neither the VPC nor the subnet, so a client
/// comparing messages across calls reads the same sentence for every such configuration.
pub const VPC_SUBNET_MISMATCH_MESSAGE: &str =
    "Invalid vpc config: vpc ID doesn't match vpc for the subnets";

/// What CodeBuild states when the security groups a `vpcConfig` names are not in the VPC it
/// names — fixed for the reason [`VPC_SUBNET_MISMATCH_MESSAGE`] is.
pub const VPC_SECURITY_GROUP_MISMATCH_MESSAGE: &str =
    "Invalid vpc config: vpc ID doesn't match vpc for the security groups";

/// The EC2 client this service asks about a caller-supplied subnet or security group,
/// addressed to `region`.
///
/// The endpoint URL is only the address the callback's transport routes on IN PROCESS: no
/// socket is opened, no name is resolved and nothing leaves this process. The Region a
/// request is signed for is CALLER-SUPPLIED text and here it ends up in an endpoint URL's
/// authority, so it is read as a Region LABEL (`service_common::arn::region_label`, the one
/// place this tree states that grammar) instead of being interpolated as given: `None` for a
/// value that would name an authority the caller chose rather than the peer service this
/// emulator asks.
///
/// The transport is in-process, so there is nothing to retry, time out or watch for a
/// stalled stream, and the callback's credentials — which sign this hop and never appear in
/// a response — are used directly.
fn ec2(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<::aws_sdk_ec2::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    Some(::aws_sdk_ec2::Client::from_conf(config))
}

/// Whether any id of `ids` names a resource EC2 reports in a VPC OTHER than `vpc_id`, where
/// `vpc_of` reads the VPC off one answered row.
///
/// `None` from `vpc_of` — a row EC2 reports no VPC for — says nothing and refuses nothing,
/// and so does an id EC2 answered no row for at all.
fn names_another_vpc<Row>(
    rows: &[Row],
    vpc_id: &str,
    vpc_of: impl Fn(&Row) -> Option<&str>,
) -> bool {
    rows.iter()
        .filter_map(vpc_of)
        .any(|reported| reported != vpc_id)
}

/// Why `vpc_config` could not be attached, as the sentence the modelled
/// `InvalidInputException` carries — and `None` for a configuration EC2's own records do not
/// contradict.
///
/// Asked wherever a `VpcConfig` is accepted (`CreateProject`, `UpdateProject`, `CreateFleet`
/// and `UpdateFleet`), each of which replaces the whole structure, so the configuration
/// judged here is the one the request would leave behind.
///
/// The subnets are judged before the security groups, the order `VpcConfig` lays its members
/// out in; a configuration whose VPC is not named, or that names neither kind of resource,
/// has nothing to contradict and is left to the other rules.
///
/// BOUNDED BY THE MODEL: `Subnets` is `length 0..16` and `SecurityGroupIds` is `length 0..5`,
/// enforced before a handler runs, so this is at most two hops carrying at most 21
/// identifiers however large the request body is.
pub async fn vpc_config_violation(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    vpc_config: &VpcConfig,
) -> Option<&'static str> {
    let vpc_id = vpc_config.vpc_id.as_deref().filter(|id| !id.is_empty())?;
    let subnets: Vec<String> = vpc_config.subnets.iter().flatten().cloned().collect();
    let groups: Vec<String> = vpc_config
        .security_group_ids
        .iter()
        .flatten()
        .cloned()
        .collect();
    if subnets.is_empty() && groups.is_empty() {
        return None;
    }
    let client = ec2(ctx, region)?;

    if !subnets.is_empty() {
        let by_id = ::aws_sdk_ec2::types::Filter::builder()
            .name(SUBNET_ID_FILTER)
            .set_values(Some(subnets))
            .build();
        match client.describe_subnets().filters(by_id).send().await {
            Ok(answer) => {
                if names_another_vpc(answer.subnets(), vpc_id, |subnet| subnet.vpc_id()) {
                    return Some(VPC_SUBNET_MISMATCH_MESSAGE);
                }
            }
            // At `warn`: a deployment where this hop fails is one where this gate does not
            // run, and this is why a configuration was not contradicted.
            Err(error) => ::tracing::warn!(
                %region,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the subnets a vpcConfig named could not be resolved against EC2"
            ),
        }
    }

    if !groups.is_empty() {
        let by_id = ::aws_sdk_ec2::types::Filter::builder()
            .name(GROUP_ID_FILTER)
            .set_values(Some(groups))
            .build();
        match client.describe_security_groups().filters(by_id).send().await {
            Ok(answer) => {
                if names_another_vpc(answer.security_groups(), vpc_id, |group| group.vpc_id()) {
                    return Some(VPC_SECURITY_GROUP_MISMATCH_MESSAGE);
                }
            }
            Err(error) => ::tracing::warn!(
                %region,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the security groups a vpcConfig named could not be resolved against EC2"
            ),
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `vpcConfig` is contradicted exactly when EC2 reports one of the resources it
    /// names in a VPC other than the one it names; a row EC2 reports no VPC for, and an
    /// identifier it answered nothing for, contradict nothing.
    ///
    /// The rows differ along what the rule generalises over: how many rows were answered,
    /// which of them belongs elsewhere, and a row carrying no VPC at all.
    #[test]
    fn only_a_reported_vpc_that_differs_contradicts_the_configuration() {
        /// One row: the case, the VPCs EC2 reported for the resources the request named, and
        /// whether the configuration naming `vpc-here` is contradicted.
        type Row = (&'static str, Vec<Option<&'static str>>, bool);
        let rows: Vec<Row> = vec![
            ("nothing was answered", vec![], false),
            ("one resource of the named VPC", vec![Some("vpc-here")], false),
            (
                "every resource of the named VPC",
                vec![Some("vpc-here"), Some("vpc-here"), Some("vpc-here")],
                false,
            ),
            ("one resource of another VPC", vec![Some("vpc-there")], true),
            (
                "one of several belongs elsewhere",
                vec![Some("vpc-here"), Some("vpc-there"), Some("vpc-here")],
                true,
            ),
            ("a row reported with no VPC", vec![None], false),
            (
                "a row with no VPC beside one of the named VPC",
                vec![None, Some("vpc-here")],
                false,
            ),
        ];
        for (case, reported, expected) in rows {
            let contradicted = names_another_vpc(&reported, "vpc-here", |row| *row);
            assert_eq!(
                contradicted, expected,
                "case {case:?}: expected {expected}, got {contradicted} for {reported:?}"
            );
        }
    }
}
