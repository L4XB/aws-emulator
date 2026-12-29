// SPDX-License-Identifier: CC0-1.0

//! Network interfaces owned by a V2 link. All calls use the engine's EC2
//! callback. No service state lock may span one of those calls.

use super::network::ec2;
use ::smithy_server_runtime::OperationContext;

pub(crate) async fn provision(
    ctx: &OperationContext<'_>,
    region: &str,
    link: &str,
    subnets: &[String],
    groups: &[String],
) -> Result<Vec<String>, String> {
    let client = ec2(ctx, region).ok_or("Unable to resolve the link Region")?;
    let mut created = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for subnet in subnets.iter().filter(|id| seen.insert(id.as_str())) {
        let response = client
            .create_network_interface()
            .subnet_id(subnet)
            .description(format!("API Gateway VPC link {link}"))
            .set_groups((!groups.is_empty()).then(|| groups.to_vec()))
            .send()
            .await;
        let assigned = response
            .as_ref()
            .ok()
            .and_then(|r| r.network_interface())
            .and_then(|eni| eni.network_interface_id());
        if let Some(id) = assigned {
            created.push(id.to_owned());
        } else {
            release(ctx, region, &created).await?;
            return Err(format!(
                "EC2 could not provision a VPC link interface in {subnet}"
            ));
        }
    }
    Ok(created)
}

/// An already absent interface makes deletion idempotent after a partial failure.
pub(crate) async fn release(
    ctx: &OperationContext<'_>,
    region: &str,
    interfaces: &[String],
) -> Result<(), String> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
    if interfaces.is_empty() {
        return Ok(());
    }
    let client = ec2(ctx, region).ok_or("Unable to resolve the link Region")?;
    let mut failed = false;
    for id in interfaces {
        if let Err(error) = client
            .delete_network_interface()
            .network_interface_id(id)
            .send()
            .await
        {
            if error.code() != Some("InvalidNetworkInterfaceID.NotFound") {
                failed = true;
            }
        }
    }
    if failed {
        return Err("EC2 could not release a VPC link interface".to_owned());
    }
    Ok(())
}
