// SPDX-License-Identifier: CC0-1.0

//! VPC connection placement over the emulator's local EC2 transport.
//! Subnet, zone, group and interface identities all come from EC2. This
//! synchronously provisions interfaces, without simulating a database session.

use crate::ops::types::{
    CreateVPCConnectionInput, NetworkInterface, VPCConnection, VPCConnectionSummary,
};
use smithy_server_runtime::OperationContext;
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub(crate) enum PlacementError {
    Invalid,
    Backend,
}

/// The embedded transport never opens a socket or resolves the endpoint host.
pub(crate) fn client(ctx: &OperationContext<'_>, region: &str) -> Option<aws_sdk_ec2::Client> {
    use aws_sdk_ec2::config::{
        retry::RetryConfig, timeout::TimeoutConfig, BehaviorVersion, IdentityCache, Region,
        StalledStreamProtectionConfig,
    };
    let label = service_common::arn::region_label(region)?;
    let config = aws_sdk_ec2::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(Region::new(label.to_string()))
        .endpoint_url(format!("https://ec2.{label}.amazonaws.com"))
        .retry_config(RetryConfig::disabled())
        .timeout_config(TimeoutConfig::disabled())
        .identity_cache(IdentityCache::no_cache())
        .stalled_stream_protection(StalledStreamProtectionConfig::disabled())
        .build();
    Some(aws_sdk_ec2::Client::from_conf(config))
}

/// Validate the entire requested topology before allocating the first interface.
async fn placement(
    ec2: &aws_sdk_ec2::Client,
    input: &CreateVPCConnectionInput,
) -> Result<(String, HashMap<String, String>), PlacementError> {
    use PlacementError::{Backend, Invalid};
    let groups = &input.security_group_ids;
    let subnets = &input.subnet_ids;
    if groups.iter().collect::<HashSet<_>>().len() != groups.len()
        || subnets.iter().collect::<HashSet<_>>().len() != subnets.len()
    {
        return Err(Invalid);
    }
    let network = ec2
        .describe_subnets()
        .set_subnet_ids(Some(subnets.clone()))
        .send()
        .await
        .map_err(|error| {
            use aws_smithy_types::error::metadata::ProvideErrorMetadata;
            match error.as_service_error().and_then(|e| e.code()) {
                Some("InvalidSubnetID.NotFound" | "InvalidSubnetID.Malformed") => Invalid,
                _ => Backend,
            }
        })?;
    let vpc = network
        .subnets()
        .first()
        .and_then(|row| row.vpc_id())
        .ok_or(Invalid)?;
    let mut zones = HashMap::new();
    for row in network.subnets() {
        let id = row.subnet_id().ok_or(Backend)?;
        if row.vpc_id() != Some(vpc) || !subnets.iter().any(|s| s == id) {
            return Err(Invalid);
        }
        zones.insert(
            id.to_owned(),
            row.availability_zone().ok_or(Backend)?.to_owned(),
        );
    }
    if zones.len() != subnets.len() || zones.values().collect::<HashSet<_>>().len() != zones.len() {
        return Err(Invalid);
    }
    let inventory = ec2
        .describe_security_groups()
        .set_group_ids(Some(groups.clone()))
        .send()
        .await
        .map_err(|error| {
            use aws_smithy_types::error::metadata::ProvideErrorMetadata;
            match error.as_service_error().and_then(|e| e.code()) {
                Some("InvalidGroup.NotFound" | "InvalidGroupId.Malformed") => Invalid,
                _ => Backend,
            }
        })?;
    if inventory.security_groups().len() != groups.len()
        || !groups.iter().all(|id| {
            inventory
                .security_groups()
                .iter()
                .any(|g| g.vpc_id() == Some(vpc) && g.group_id() == Some(id.as_str()))
        })
    {
        return Err(Invalid);
    }
    Ok((vpc.to_owned(), zones))
}

/// A retry after partial deletion may encounter an interface which is already gone.
pub(crate) async fn release(ec2: &aws_sdk_ec2::Client, interfaces: &[NetworkInterface]) -> bool {
    use aws_smithy_types::error::metadata::ProvideErrorMetadata;
    let mut complete = true;
    for entry in interfaces {
        let Some(id) = entry.network_interface_id.as_deref() else {
            complete = false;
            continue;
        };
        if let Err(error) = ec2
            .delete_network_interface()
            .network_interface_id(id)
            .send()
            .await
        {
            if error.as_service_error().and_then(|e| e.code())
                != Some("InvalidNetworkInterfaceID.NotFound")
            {
                complete = false;
            }
        }
    }
    complete
}

pub(crate) async fn allocate(
    ec2: &aws_sdk_ec2::Client,
    input: &CreateVPCConnectionInput,
) -> Result<(String, Vec<NetworkInterface>), PlacementError> {
    let (vpc, zones) = placement(ec2, input).await?;
    let mut created = Vec::new();
    for subnet in &input.subnet_ids {
        let reply = ec2
            .create_network_interface()
            .subnet_id(subnet)
            .description("Amazon QuickSight VPC connection")
            .set_groups(Some(input.security_group_ids.clone()))
            .send()
            .await;
        let eni = reply.as_ref().ok().and_then(|r| r.network_interface());
        if let Some(id) = eni
            .and_then(|e| e.network_interface_id())
            .filter(|id| !id.is_empty())
        {
            created.push(NetworkInterface {
                subnet_id: Some(subnet.clone()),
                availability_zone: zones.get(subnet).cloned(),
                status: Some("AVAILABLE".into()),
                network_interface_id: Some(id.to_owned()),
                error_message: None,
            });
            continue;
        }
        if !release(ec2, &created).await {
            tracing::warn!("Incomplete rollback of QuickSight network interfaces");
        }
        return Err(PlacementError::Backend);
    }
    Ok((vpc, created))
}

pub(crate) fn summary(row: &VPCConnection) -> VPCConnectionSummary {
    VPCConnectionSummary {
        vpc_connection_id: row.vpc_connection_id.clone(),
        arn: row.arn.clone(),
        name: row.name.clone(),
        vpc_id: row.vpc_id.clone(),
        security_group_ids: row.security_group_ids.clone(),
        dns_resolvers: row.dns_resolvers.clone(),
        status: row.status.clone(),
        availability_status: row.availability_status.clone(),
        network_interfaces: row.network_interfaces.clone(),
        role_arn: row.role_arn.clone(),
        created_time: row.created_time,
        last_updated_time: row.last_updated_time,
    }
}
