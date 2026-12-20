// SPDX-License-Identifier: CC0-1.0

//! VPC topic rule destinations use the embedded EC2 service for subnet placement.
//! Each transition reserves its record before releasing the IoT lock to make callbacks.
//! The returned create snapshot is IN_PROGRESS. Readers see the completed placement
//! or its error once all local EC2 calls have finished.

use std::{collections::BTreeSet, time::SystemTime};

use aws_sdk_ec2::{
    types::{ResourceType, Tag, TagSpecification},
    Client,
};
use service_common::iam_authorization::{self as iam, Decision};
use smithy_server_runtime::OperationContext;

use super::topic_rule_destinations::{
    RegisteredTopicRuleDestination as Destination, DESTINATION_DELETING, DESTINATION_DISABLED,
    DESTINATION_ENABLED, DESTINATION_ERROR, DESTINATION_IN_PROGRESS, MAX_TOPIC_RULE_DESTINATIONS,
};
use crate::ops::types::{
    TopicRuleDestination, VpcDestinationConfiguration as Config, VpcDestinationProperties,
    VpcDestinationSummary,
};

#[derive(Debug, Clone)]
pub(crate) struct Placement {
    config: Config,
    region: String,
    interfaces: Vec<String>,
}

impl Placement {
    pub(crate) fn properties(&self) -> VpcDestinationProperties {
        let c = &self.config;
        VpcDestinationProperties {
            subnet_ids: Some(c.subnet_ids.clone()),
            security_groups: c.security_groups.clone(),
            role_arn: Some(c.role_arn.clone()),
            vpc_id: Some(c.vpc_id.clone()),
        }
    }

    pub(crate) fn summary(&self) -> VpcDestinationSummary {
        let p = self.properties();
        VpcDestinationSummary {
            subnet_ids: p.subnet_ids,
            security_groups: p.security_groups,
            role_arn: p.role_arn,
            vpc_id: p.vpc_id,
        }
    }
}

pub(crate) fn visible(destination: &Destination, region: &str) -> bool {
    destination.vpc.as_ref().is_none_or(|p| p.region == region)
}

fn client(ctx: &OperationContext<'_>, region: &str) -> Result<Client, String> {
    use aws_sdk_ec2::config::{
        retry::RetryConfig, timeout::TimeoutConfig, BehaviorVersion, IdentityCache, Region,
        StalledStreamProtectionConfig,
    };
    let label = service_common::arn::region_label(region).ok_or("Invalid Region")?;
    let config = aws_sdk_ec2::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(Region::new(region.to_owned()))
        .endpoint_url(format!("https://ec2.{label}.amazonaws.com"))
        .retry_config(RetryConfig::disabled())
        .timeout_config(TimeoutConfig::disabled())
        .identity_cache(IdentityCache::no_cache())
        .stalled_stream_protection(StalledStreamProtectionConfig::disabled())
        .build();
    Ok(Client::from_conf(config))
}

fn validate(config: &Config) -> Result<(), String> {
    let groups = config.security_groups.as_deref().unwrap_or_default();
    // Bound fan-out before making any calls, independently of EC2 account quotas.
    let distinct = |ids: &[String], prefix: &str| {
        ids.len() <= 64
            && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
            && ids
                .iter()
                .all(|id| id.starts_with(prefix) && id.len() > prefix.len())
    };
    if !config.vpc_id.starts_with("vpc-")
        || config.vpc_id.len() == 4
        || config.subnet_ids.is_empty()
        || !distinct(&config.subnet_ids, "subnet-")
        || !distinct(groups, "sg-")
    {
        return Err("Supply a VPC, distinct subnets and distinct security groups".into());
    }
    Ok(())
}

fn role_ready<Eng: Send + Sync + 'static>(engine: &Eng, config: &Config) -> bool {
    let Some(state) = super::rule_action_role::iam_state(engine) else {
        return false;
    };
    let store = state.lock();
    let arn = config.role_arn.as_str();
    let trusted = store
        .roles
        .values()
        .find(|r| r.arn == arn)
        .and_then(|r| r.assume_role_policy_document.as_deref())
        .and_then(|doc| {
            service_common::iam_trust_policy::admits_service_principal(doc, "iot.amazonaws.com")
        });
    if trusted != Some(true) {
        return false;
    }
    let Some(policies) = store.principal_policies(arn) else {
        return false;
    };
    let docs = iam::prepare_documents(&policies.documents);
    let boundary = store
        .permissions_boundary_document(arn)
        .map(|doc| iam::prepare_documents(std::slice::from_ref(&doc)));
    // Evaluate the documented service-role actions, including tag context on ENI creation.
    // Unknown policy bodies cannot establish a grant.
    let allows = |action: &str, context: &[(String, String)]| {
        let request = iam::Request::new(action, "*", &[]).with_context(context);
        iam::identity_decision_prepared(&docs, &request) == Decision::Allowed
            && boundary
                .as_ref()
                .is_none_or(|b| iam::identity_decision_prepared(b, &request) == Decision::Allowed)
    };
    [
        "ec2:CreateNetworkInterface",
        "ec2:DeleteNetworkInterface",
        "ec2:DescribeSubnets",
        "ec2:DescribeSecurityGroups",
        "ec2:DescribeNetworkInterfaces",
        "ec2:DescribeVpcs",
        "ec2:DescribeVpcAttribute",
    ]
    .iter()
    .all(|a| allows(a, &[]))
        && allows(
            "ec2:CreateTags",
            &[
                ("ec2:CreateAction".into(), "CreateNetworkInterface".into()),
                ("aws:RequestTag/VPCDestinationENI".into(), "true".into()),
            ],
        )
        && allows(
            "ec2:CreateNetworkInterfacePermission",
            &[("ec2:ResourceTag/VPCDestinationENI".into(), "true".into())],
        )
}

async fn release(ec2: &Client, interfaces: &mut Vec<String>) {
    // Retain failed IDs for a subsequent cleanup attempt. Removing a destination
    // must not lose track of an interface still owned by it.
    let mut remaining = Vec::new();
    for id in interfaces.drain(..) {
        if let Err(e) = ec2
            .delete_network_interface()
            .network_interface_id(&id)
            .send()
            .await
        {
            use aws_smithy_types::error::metadata::ProvideErrorMetadata;
            if e.as_service_error().and_then(|err| err.code())
                != Some("InvalidNetworkInterfaceID.NotFound")
            {
                remaining.push(id);
            }
        }
    }
    *interfaces = remaining;
}

async fn allocate(ec2: &Client, p: &mut Placement, arn: &str) -> Result<(), &'static str> {
    let c = &p.config;
    let groups = c.security_groups.as_deref().unwrap_or_default();
    let requested = groups.iter().map(String::as_str).collect::<BTreeSet<_>>();
    for subnet in &c.subnet_ids {
        let tags = TagSpecification::builder()
            .resource_type(ResourceType::NetworkInterface)
            .tags(
                Tag::builder()
                    .key("VPCDestinationENI")
                    .value("true")
                    .build(),
            )
            .build();
        let reply = ec2
            .create_network_interface()
            .subnet_id(subnet)
            .set_groups((!groups.is_empty()).then(|| groups.to_vec()))
            .description(format!("IoT VPC destination {arn}"))
            .tag_specifications(tags)
            .send()
            .await
            .map_err(|_| "Could not create the EC2 network interface")?;
        let nic = reply.network_interface().ok_or("Missing EC2 interface")?;
        let id = nic
            .network_interface_id()
            .ok_or("Missing EC2 interface identifier")?;
        p.interfaces.push(id.to_owned());
        let attached = nic
            .groups()
            .iter()
            .filter_map(|g| g.group_id())
            .collect::<BTreeSet<_>>();
        if nic.vpc_id() != Some(c.vpc_id.as_str())
            || nic.subnet_id() != Some(subnet.as_str())
            || (!groups.is_empty() && requested != attached)
        {
            return Err("Network interface is outside the configured VPC, subnet or groups");
        }
    }
    Ok(())
}

pub(crate) async fn create<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    config: &Config,
) -> Result<TopicRuleDestination, String> {
    validate(config)?;
    if !role_ready(engine, config) {
        return Err(
            "IoT requires a usable VPC destination role with network interface permissions".into(),
        );
    }
    let region = super::request_region(ctx.parts());
    let ec2 = client(ctx, &region)?;
    let state = super::service_state(engine).ok_or("Missing IoT state")?;
    let arn = emulator_server::emulator_arn(
        "iot",
        &region,
        &format!("ruledestination/vpc/{}", super::fresh_uuid()),
    );
    let placement = Placement {
        config: config.clone(),
        region,
        interfaces: Vec::new(),
    };
    let now = SystemTime::now();
    let mut item = Destination::new(arn.clone(), String::new(), String::new(), now);
    item.status_reason = None;
    item.vpc = Some(placement.clone());
    let snapshot = item.view();
    {
        let mut store = state.lock();
        if store.topic_rule_destinations.len() >= MAX_TOPIC_RULE_DESTINATIONS {
            return Err("Topic rule destination limit reached".into());
        }
        store.topic_rule_destinations.insert(arn.clone(), item);
    }
    finish(engine, &ec2, &arn, placement, Some(DESTINATION_ENABLED)).await?;
    Ok(snapshot)
}

async fn finish<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ec2: &Client,
    arn: &str,
    mut placement: Placement,
    target: Option<&str>,
) -> Result<(), String> {
    let state = super::service_state(engine).ok_or("Missing IoT state")?;
    release(ec2, &mut placement.interfaces).await;
    let mut issue = None;
    if !placement.interfaces.is_empty() {
        issue = Some("Could not remove all EC2 network interfaces");
    } else if target == Some(DESTINATION_ENABLED) {
        if let Err(reason) = allocate(ec2, &mut placement, arn).await {
            release(ec2, &mut placement.interfaces).await;
            issue = Some(reason);
        }
    }
    let mut store = state.lock();
    if target.is_none() && issue.is_none() {
        store.topic_rule_destinations.remove(arn);
    } else {
        let item = store
            .topic_rule_destinations
            .get_mut(arn)
            .ok_or("Destination disappeared")?;
        item.vpc = Some(placement);
        if let Some(reason) = issue {
            item.set_status(DESTINATION_ERROR, SystemTime::now());
            item.status_reason = Some(reason.to_owned());
            if target.is_none() {
                return Err(reason.to_owned());
            }
        } else if let Some(next) = target {
            item.set_status(next, SystemTime::now());
        }
    }
    Ok(())
}

/// Route only VPC transitions through EC2. Other destinations retain the HTTP state machine.
pub(crate) async fn change<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    arn: &str,
    target: Option<&str>,
) -> Result<bool, String> {
    let state = super::service_state(engine).ok_or("Missing IoT state")?;
    let region = super::request_region(ctx.parts());
    let placement = {
        let store = state.lock();
        let Some(item) = store.topic_rule_destinations.get(arn) else {
            return Ok(false);
        };
        let Some(placement) = &item.vpc else {
            return Ok(false);
        };
        if !visible(item, &region) {
            return Err("VPC destination belongs to another region".into());
        }
        placement.clone()
    };
    if !matches!(
        target,
        None | Some(DESTINATION_DISABLED | DESTINATION_ENABLED)
    ) {
        return Err("VPC destinations support only ENABLED and DISABLED".into());
    }
    if target == Some(DESTINATION_ENABLED) && !role_ready(engine, &placement.config) {
        return Err("IoT cannot enable this VPC destination with the configured role".into());
    }
    let ec2 = client(ctx, &region)?;
    let reserved = {
        let mut store = state.lock();
        let item = store
            .topic_rule_destinations
            .get_mut(arn)
            .ok_or("Unknown VPC destination")?;
        if matches!(
            item.status.as_str(),
            DESTINATION_IN_PROGRESS | DESTINATION_DELETING
        ) {
            return Err("A VPC destination update is already in progress".into());
        }
        if target == Some(item.status.as_str()) {
            return Ok(true);
        }
        item.set_status(
            if target.is_none() {
                DESTINATION_DELETING
            } else {
                DESTINATION_IN_PROGRESS
            },
            SystemTime::now(),
        );
        item.vpc.clone().ok_or("Unknown VPC destination")?
    };
    finish(engine, &ec2, arn, reserved, target).await?;
    Ok(true)
}
