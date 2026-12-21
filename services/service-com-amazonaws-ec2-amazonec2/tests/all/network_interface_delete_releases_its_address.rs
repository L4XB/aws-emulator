// SPDX-License-Identifier: CC0-1.0

//! What DELETING a network interface does to the Elastic IP address associated with it, driven
//! over the wire the service actually speaks — `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! RULE: an Elastic IP association is a binding to one network interface, so it cannot outlive
//! that interface — deleting the interface disassociates the address, leaving it allocated to
//! the account with no association id, no interface and no private address, which is what makes
//! the allocation free to be associated again. The same rule holds whichever path takes the
//! interface away, so the address an instance's primary interface carried is free once that
//! instance's interfaces are gone.
//!
//! The rows below span that class rather than one recorded call: the association is made both
//! by interface id and with a private address named explicitly, on interfaces holding one and
//! several private addresses.

use std::time::{Duration, Instant};

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::param;

/// The Region every call here is signed for: the account's default VPC and its per-zone
/// subnets are seeded for the emulator's default Region.
const REGION: &str = "us-east-1";

/// How long a poll waits for a condition: generously past [`TRANSITION_DELAY`], so neither a
/// loaded nor a fast machine decides the outcome.
fn generous_deadline() -> Duration {
    TRANSITION_DELAY * 40
}

/// One subnet of the account's default VPC.
fn a_default_subnet(engine: &engine::InMemoryEngine) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .subnets
        .keys()
        .next()
        .cloned()
        .expect("a fresh account has the default VPC's subnets")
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

/// RULE: the allocation an interface carried reads as unassociated once that interface is
/// deleted, and can be associated with another interface afterwards.
#[tokio::test]
async fn deleting_a_network_interface_releases_its_elastic_ip() {
    let (router, engine) = super::ec2_query::emulator();
    let subnet_id = a_default_subnet(&engine);

    // (case, how many private addresses the interface holds, whether the association names
    //  the private address it binds to)
    let rows: [(&str, u32, bool); 3] = [
        ("an interface holding one private address", 1, false),
        (
            "an interface holding two, bound to its primary address",
            2,
            false,
        ),
        (
            "an interface holding two, bound to a named address",
            2,
            true,
        ),
    ];

    for (case, addresses, name_the_address) in rows {
        let mut create = vec![
            param("SubnetId", &subnet_id),
            param("Description", "an interface the address suite created"),
        ];
        if addresses > 1 {
            create.push(param(
                "SecondaryPrivateIpAddressCount",
                &(addresses - 1).to_string(),
            ));
        }
        let body = served(&router, case, "CreateNetworkInterface", &create).await;
        let interface_id = element(&body, "networkInterfaceId")
            .unwrap_or_else(|| panic!("case {case:?}: no networkInterfaceId in {body}"));
        let private_ip = element(&body, "privateIpAddress")
            .unwrap_or_else(|| panic!("case {case:?}: no privateIpAddress in {body}"));

        let body = served(&router, case, "AllocateAddress", &[param("Domain", "vpc")]).await;
        let allocation_id = element(&body, "allocationId")
            .unwrap_or_else(|| panic!("case {case:?}: no allocationId in {body}"));

        let mut associate = vec![
            param("AllocationId", &allocation_id),
            param("NetworkInterfaceId", &interface_id),
        ];
        if name_the_address {
            associate.push(param("PrivateIpAddress", &private_ip));
        }
        let body = served(&router, case, "AssociateAddress", &associate).await;
        let association_id = element(&body, "associationId")
            .unwrap_or_else(|| panic!("case {case:?}: no associationId in {body}"));
        assert!(
            !association_id.is_empty(),
            "case {case:?}: the association must have an id, got {body}"
        );

        // The address reads as held by the interface before the delete, so what follows is a
        // change this delete made rather than a state it was already in.
        let body = served(
            &router,
            case,
            "DescribeAddresses",
            &[param("AllocationId.1", &allocation_id)],
        )
        .await;
        assert_eq!(
            element(&body, "networkInterfaceId").as_deref(),
            Some(interface_id.as_str()),
            "case {case:?}: before the delete the address must name the interface, got {body}"
        );

        served(
            &router,
            case,
            "DeleteNetworkInterface",
            &[param("NetworkInterfaceId", &interface_id)],
        )
        .await;

        // Look again until the allocation reads as free, or a generous deadline passes: the
        // CONDITION is what is waited for, never a span of the clock.
        let deadline = Instant::now() + generous_deadline();
        let reported = loop {
            let body = served(
                &router,
                case,
                "DescribeAddresses",
                &[param("AllocationId.1", &allocation_id)],
            )
            .await;
            let bound = element(&body, "networkInterfaceId")
                .or_else(|| element(&body, "associationId"))
                .or_else(|| element(&body, "privateIpAddress"));
            if bound.is_none() {
                break body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {allocation_id} must read as released from {interface_id}, last \
                 report was {body}"
            );
            tokio::time::sleep(TRANSITION_DELAY / 10).await;
        };
        assert_eq!(
            element(&reported, "allocationId").as_deref(),
            Some(allocation_id.as_str()),
            "case {case:?}: the allocation must still be the account's, got {reported}"
        );

        // ... and a released allocation can be associated again, which is what "released"
        // means for a client: the address is usable rather than wedged on a dead interface.
        let body = served(
            &router,
            case,
            "CreateNetworkInterface",
            &[
                param("SubnetId", &subnet_id),
                param("Description", "the interface the address moves to"),
            ],
        )
        .await;
        let next_interface = element(&body, "networkInterfaceId")
            .unwrap_or_else(|| panic!("case {case:?}: no networkInterfaceId in {body}"));
        let body = served(
            &router,
            case,
            "AssociateAddress",
            &[
                param("AllocationId", &allocation_id),
                param("NetworkInterfaceId", &next_interface),
            ],
        )
        .await;
        assert!(
            element(&body, "associationId").is_some_and(|id| !id.is_empty()),
            "case {case:?}: the released address must associate again, got {body}"
        );
    }
}
