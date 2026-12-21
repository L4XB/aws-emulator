// SPDX-License-Identifier: CC0-1.0

//! The network interface a NAT gateway is served through, driven over the wire the service
//! actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! RULE: an id a response hands a client has to RESOLVE — the `NetworkInterfaceId` a NAT
//! gateway reports for each of its addresses names a real interface of the gateway's subnet,
//! which `DescribeNetworkInterfaces` returns, by id and under that subnet's own filter, as an
//! interface of the gateway's type that the gateway HOLDS for as long as it exists. Deleting
//! the gateway takes that interface away with it, so the id stops resolving rather than naming
//! an interface no resource of the account owns.
//!
//! The rows below span that class rather than one recorded gateway: a public gateway (one that
//! associates an Elastic IP address) and a private one, and a gateway whose private address the
//! request names against one the service chooses.

use std::time::{Duration, Instant};

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, NETWORK_INTERFACE_TYPE_NAT_GATEWAY,
    TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::wire::param;

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// How long a poll waits for a condition: generously past [`TRANSITION_DELAY`].
fn generous_deadline() -> Duration {
    TRANSITION_DELAY * 40
}

/// One subnet of the account's default VPC, and the subnet's CIDR block.
fn a_default_subnet(engine: &engine::InMemoryEngine) -> (String, String) {
    let store = engine.state::<Ec2State>();
    let guard = store.lock();
    let subnet = guard
        .subnets
        .values()
        .next()
        .expect("a fresh account has the default VPC's subnets");
    (
        subnet.subnet_id.clone().unwrap_or_default(),
        subnet.cidr_block.clone().unwrap_or_default(),
    )
}

/// One call that must be served, as the body it answered.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must be served, got {status}: {body}"
    );
    body
}

/// The network interface ids `DescribeNetworkInterfaces` reports for `params`.
async fn listed_interfaces(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
) -> Vec<String> {
    let body = served(router, case, "DescribeNetworkInterfaces", params).await;
    elements(&body, "networkInterfaceId")
}

/// RULE: the interface a NAT gateway names is one every interface report resolves, and it goes
/// with the gateway.
#[tokio::test]
async fn a_nat_gateway_interface_is_one_the_interface_reports_resolve() {
    let (router, engine) = super::ec2_query::emulator();
    let (subnet_id, cidr_block) = a_default_subnet(&engine);
    // An address of the subnet that nothing holds, for the row that names one: the fourth
    // address of the block, well inside the assignable window AWS leaves.
    let named_private_ip = {
        let base = cidr_block
            .split_once('/')
            .map(|(address, _)| address.to_string())
            .unwrap_or_default();
        let octets: Vec<&str> = base.split('.').collect();
        format!(
            "{}.{}.{}.{}",
            octets.first().copied().unwrap_or("10"),
            octets.get(1).copied().unwrap_or("0"),
            octets.get(2).copied().unwrap_or("0"),
            9
        )
    };

    // (case, the connectivity type, whether the request names the private address)
    let rows: [(&str, &str, bool); 3] = [
        ("a public gateway", "public", false),
        ("a private gateway", "private", false),
        ("a private gateway at a named address", "private", true),
    ];

    for (case, connectivity, name_the_address) in rows {
        let mut create = vec![
            param("SubnetId", &subnet_id),
            param("ConnectivityType", connectivity),
        ];
        if connectivity == "public" {
            let body = served(&router, case, "AllocateAddress", &[param("Domain", "vpc")]).await;
            let allocation_id = element(&body, "allocationId")
                .unwrap_or_else(|| panic!("case {case:?}: no allocationId in {body}"));
            create.push(param("AllocationId", &allocation_id));
        }
        if name_the_address {
            create.push(param("PrivateIpAddress", &named_private_ip));
        }
        let body = served(&router, case, "CreateNatGateway", &create).await;
        let nat_gateway_id = element(&body, "natGatewayId")
            .unwrap_or_else(|| panic!("case {case:?}: no natGatewayId in {body}"));
        let interface_ids = elements(&body, "networkInterfaceId");
        assert!(
            !interface_ids.is_empty(),
            "case {case:?}: the gateway must report the interface it is served through, got \
             {body}"
        );

        for interface_id in &interface_ids {
            // By id: the id the gateway handed the client resolves to one interface.
            let by_id = listed_interfaces(
                &router,
                case,
                &[param("NetworkInterfaceId.1", interface_id)],
            )
            .await;
            assert_eq!(
                by_id,
                vec![interface_id.clone()],
                "case {case:?}: the gateway's interface {interface_id} must resolve by id, got \
                 {by_id:?}"
            );
            // ... and under the subnet filter, which is how every interface inventory of a
            // subnet is read.
            let under_subnet = listed_interfaces(
                &router,
                case,
                &[
                    param("Filter.1.Name", "subnet-id"),
                    param("Filter.1.Value.1", &subnet_id),
                ],
            )
            .await;
            assert!(
                under_subnet.contains(interface_id),
                "case {case:?}: NAT gateway interface {interface_id} is not among the subnet's \
                 interfaces {under_subnet:?}"
            );
            // ... as an interface of the gateway's own type, which a type filter selects.
            let body = served(
                &router,
                case,
                "DescribeNetworkInterfaces",
                &[param("NetworkInterfaceId.1", interface_id)],
            )
            .await;
            assert_eq!(
                element(&body, "interfaceType").as_deref(),
                Some(NETWORK_INTERFACE_TYPE_NAT_GATEWAY),
                "case {case:?}: the interface must be of the NAT gateway's own type, got {body}"
            );
            assert_eq!(
                element(&body, "subnetId").as_deref(),
                Some(subnet_id.as_str()),
                "case {case:?}: the interface must sit in the gateway's subnet, got {body}"
            );
            assert_eq!(
                element(&body, "requesterManaged").as_deref(),
                Some("true"),
                "case {case:?}: the gateway's interface is managed for the account, got {body}"
            );
            // A caller cannot delete an interface the gateway holds: it is in use until the
            // gateway that created it is gone.
            let (status, _body) = call(
                &router,
                REGION,
                "DeleteNetworkInterface",
                &[param("NetworkInterfaceId", interface_id)],
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: an interface the gateway holds must not be deletable, got \
                 {status}"
            );
        }

        // ... and the interface goes with the gateway that created it.
        served(
            &router,
            case,
            "DeleteNatGateway",
            &[param("NatGatewayId", &nat_gateway_id)],
        )
        .await;
        let deadline = Instant::now() + generous_deadline();
        loop {
            let under_subnet = listed_interfaces(
                &router,
                case,
                &[
                    param("Filter.1.Name", "subnet-id"),
                    param("Filter.1.Value.1", &subnet_id),
                ],
            )
            .await;
            if !interface_ids
                .iter()
                .any(|interface_id| under_subnet.contains(interface_id))
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the deleted gateway's interfaces {interface_ids:?} must leave \
                 the subnet's interfaces, which still hold {under_subnet:?}"
            );
            tokio::time::sleep(TRANSITION_DELAY / 10).await;
        }
    }
}
