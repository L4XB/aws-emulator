// SPDX-License-Identifier: CC0-1.0

//! Whether a VPC has an INTERNET GATEWAY attached, as the service that owns gateways reports
//! it.
//!
//! An internet gateway is not a resource of this service: it is Amazon EC2's. A client creates
//! one with `ec2:CreateInternetGateway` and attaches it with `ec2:AttachInternetGateway`, so
//! EC2 is the ONE answer to "can this VPC route to the internet at all" — reached the way any
//! emulated service reaches another, through the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so this crate names no other
//! service's crate and nothing leaves the process.
//!
//! It is what decides a PUBLICLY ACCESSIBLE database: "the specified VPC has no internet
//! gateway attached" is refused at the control plane rather than answered with an instance a
//! client is told is reachable from the internet while nothing can route to it.
//!
//! A hop that could not be made at all (no EC2 in this process, a Region label that names no
//! endpoint, an answer that could not be read) is evidence of nothing, so NOTHING is refused
//! from it: the refusal has to be grounded in what EC2 said.
//!
//! Nothing is cached: a gateway attached a moment ago resolves at once, and one that was
//! detached stops resolving at once.

/// The `DescribeInternetGateways` filter that selects the gateways attached to ONE VPC
/// (`attachment.vpc-id`, listed by that operation's own `Filters` documentation).
///
/// A filter is what asks the question rather than `InternetGatewayIds`: the question is which
/// gateways are attached to this VPC, and a VPC with none is then an empty answer instead of a
/// failure of the whole call.
const ATTACHMENT_VPC_ID_FILTER: &str = "attachment.vpc-id";

/// Whether the owner of internet gateways ANSWERED that `vpc_id` has none attached.
///
/// `true` only when EC2 answered and its answer named no gateway: that is the one reading a
/// refusal may be grounded in. `false` for a VPC that HAS one, and for every hop that could
/// not be made — this service then knows nothing about the VPC's gateways and refuses nothing.
pub async fn vpc_has_no_internet_gateway(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    vpc_id: &str,
) -> bool {
    if vpc_id.is_empty() {
        return false;
    }
    let Some(client) = super::ec2_subnets::ec2(ctx, region) else {
        ::tracing::warn!("the request names no Region label, so EC2 cannot be asked");
        return false;
    };
    let attached_to_the_vpc = ::aws_sdk_ec2::types::Filter::builder()
        .name(ATTACHMENT_VPC_ID_FILTER)
        .values(vpc_id)
        .build();
    match client
        .describe_internet_gateways()
        .filters(attached_to_the_vpc)
        .send()
        .await
    {
        Ok(output) => output.internet_gateways().is_empty(),
        Err(error) => {
            // At `warn` for the same reason the sibling hops log one: a deployment where this
            // fails is one where no publicly accessible database can be refused for its
            // network, and this is why.
            ::tracing::warn!(
                %region,
                %vpc_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the internet gateways of the VPC could not be resolved against EC2"
            );
            false
        }
    }
}

/// What a request asking for a publicly accessible DB instance in a VPC with no internet
/// gateway attached is refused with: the modelled `InvalidVPCNetworkStateFault`.
///
/// Recorded behavior: the one sentence pair, with no variable part at all — neither the VPC
/// nor the instance is named — and the missing space before "Update" is Amazon RDS's own.
pub fn no_internet_gateway_message() -> String {
    "Cannot create a publicly accessible DBInstance. The specified VPC has no internet \
     gateway attached.Update the VPC and then try again"
        .to_string()
}
