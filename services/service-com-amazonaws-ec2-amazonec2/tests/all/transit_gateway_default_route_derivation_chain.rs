// SPDX-License-Identifier: CC0-1.0

//! The transit-gateway default-route derivation chain, hop by hop, driven over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! RULE: every non-terminal state this chain passes through SETTLES on its terminal value, and
//! each hop is then derivable from the answer of the one before it. A transit gateway and a
//! transit gateway route table reach `available`, a VPC attachment reaches `available`, the
//! route-table association an `AssociateTransitGatewayRouteTable` writes leaves `associating`
//! for `associated` carrying the table it was made with
//! (`TransitGatewayAssociationState` = associating | associated | disassociating |
//! disassociated), a static route a `CreateTransitGatewayRoute` writes is `active` toward the
//! attachment it names (`TransitGatewayRouteState` = pending | active | blackhole | deleting |
//! deleted), and an instance a `RunInstances` launched becomes visible to `DescribeInstances` in
//! the subnet and VPC it was placed in. So a client can walk instance -> its subnet's route table
//! -> the transit gateway in the default route -> the attachment for that VPC -> the route table
//! the attachment is associated with -> that table's 0.0.0.0/0 route -> the attachment behind it
//! -> the VPC behind that, with every read answering a terminal value rather than spinning.
//!
//! The rows span what the rule generalises over — which side of the topology each hop is read
//! from. The chain is built once over two VPCs with one attachment each, and every hop is then
//! walked from BOTH ends: the workload side (whose subnet's table sends 0.0.0.0/0 at the gateway)
//! and the DMZ side (which the gateway's own default route resolves to), so no hop can pass by
//! being hard-wired to one attachment. Every wait is on the CONDITION the hop reports, never on a
//! span of time.

use std::time::Instant;

use ec2::state::{
    ImageSpec, TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED,
    TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE, TRANSIT_GATEWAY_ROUTE_STATE_ACTIVE,
    TRANSIT_GATEWAY_ROUTE_TABLE_STATE_AVAILABLE, TRANSIT_GATEWAY_STATE_AVAILABLE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{POLL_INTERVAL, call, element, elements, indexed, poll_deadline};
use super::wire::{Param, child, child_text, document, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The Availability Zone both subnets sit in — one zone, as the chain's topology has it.
const ZONE: &str = "us-west-2a";

/// The default route the workload subnet's table and the transit gateway route table both carry.
const DEFAULT_ROUTE: &str = "0.0.0.0/0";

/// One call that must succeed, as its body.
async fn served(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Look again until `action` reports `wanted` among its `name` elements, or [`poll_deadline`]
/// passes: what is waited on is the VALUE the hop reports, never a span of time.
async fn when_reported(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    name: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let body = served(case, router, action, params).await;
        let seen = elements(&body, name);
        if seen.iter().any(|value| value == wanted) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {action} never reported {name} {wanted:?}, last reported {seen:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One side of the topology: its VPC, the subnet in it and the transit gateway attachment of it.
struct Side {
    label: &'static str,
    cidr_block: &'static str,
    vpc: String,
    subnet: String,
    attachment: String,
}

/// The whole chain, built once: two VPCs, a transit gateway with its own route table, one VPC
/// attachment per side associated with that table, the gateway's static routes, the workload
/// subnet's default route at the gateway and one instance in the workload subnet.
struct Chain {
    router: MultiServiceRouter,
    transit_gateway: String,
    transit_gateway_route_table: String,
    workload_route_table: String,
    instance: String,
    workload: Side,
    dmz: Side,
}

impl Chain {
    async fn build() -> Self {
        let (router, engine) = super::ec2_query::emulator();
        let image_id = {
            let store = engine.state::<ec2::state::ComAmazonawsEc2Amazonec2State>();
            let mut guard = store.lock();
            guard.insert_image(ImageSpec {
                name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
                ..ImageSpec::default()
            })
        };

        // The transit gateway, with neither default route table role, so the attachments are
        // associated only by the explicit call this chain makes.
        let transit_gateway = element(
            &served(
                "the gateway",
                &router,
                "CreateTransitGateway",
                &[
                    param("Options.DefaultRouteTableAssociation", "disable"),
                    param("Options.DefaultRouteTablePropagation", "disable"),
                ],
            )
            .await,
            "transitGatewayId",
        )
        .expect("CreateTransitGateway reports the gateway it made");
        when_reported(
            "the gateway",
            &router,
            "DescribeTransitGateways",
            &indexed("TransitGatewayIds", &[transit_gateway.as_str()]),
            "state",
            TRANSIT_GATEWAY_STATE_AVAILABLE,
        )
        .await;

        let transit_gateway_route_table = element(
            &served(
                "the gateway's table",
                &router,
                "CreateTransitGatewayRouteTable",
                &[param("TransitGatewayId", &transit_gateway)],
            )
            .await,
            "transitGatewayRouteTableId",
        )
        .expect("CreateTransitGatewayRouteTable reports the table it made");
        when_reported(
            "the gateway's table",
            &router,
            "DescribeTransitGatewayRouteTables",
            &indexed(
                "TransitGatewayRouteTableIds",
                &[transit_gateway_route_table.as_str()],
            ),
            "state",
            TRANSIT_GATEWAY_ROUTE_TABLE_STATE_AVAILABLE,
        )
        .await;

        let mut sides = Vec::new();
        for (label, cidr_block, subnet_cidr) in [
            ("workload", "10.1.0.0/16", "10.1.0.0/24"),
            ("dmz", "10.2.0.0/16", "10.2.0.0/24"),
        ] {
            let vpc = element(
                &served(label, &router, "CreateVpc", &[param("CidrBlock", cidr_block)]).await,
                "vpcId",
            )
            .expect("CreateVpc reports the VPC it made");
            let subnet = element(
                &served(
                    label,
                    &router,
                    "CreateSubnet",
                    &[
                        param("VpcId", &vpc),
                        param("CidrBlock", subnet_cidr),
                        param("AvailabilityZone", ZONE),
                    ],
                )
                .await,
                "subnetId",
            )
            .expect("CreateSubnet reports the subnet it made");

            let mut params = vec![
                param("TransitGatewayId", &transit_gateway),
                param("VpcId", &vpc),
            ];
            params.extend(indexed("SubnetIds", &[subnet.as_str()]));
            let attachment = element(
                &served(
                    label,
                    &router,
                    "CreateTransitGatewayVpcAttachment",
                    &params,
                )
                .await,
                "transitGatewayAttachmentId",
            )
            .expect("the VPC attachment reports its id");
            when_reported(
                label,
                &router,
                "DescribeTransitGatewayAttachments",
                &indexed("TransitGatewayAttachmentIds", &[attachment.as_str()]),
                "state",
                TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            )
            .await;
            served(
                label,
                &router,
                "AssociateTransitGatewayRouteTable",
                &[
                    param(
                        "TransitGatewayRouteTableId",
                        &transit_gateway_route_table,
                    ),
                    param("TransitGatewayAttachmentId", &attachment),
                ],
            )
            .await;
            sides.push(Side {
                label,
                cidr_block,
                vpc,
                subnet,
                attachment,
            });
        }
        let dmz = sides.pop().expect("both sides were built");
        let workload = sides.pop().expect("both sides were built");

        // The gateway's own routes: the default route at the DMZ attachment, and each VPC's own
        // range at the attachment that fronts it.
        for (destination, attachment) in [
            (DEFAULT_ROUTE, &dmz.attachment),
            (workload.cidr_block, &workload.attachment),
            (dmz.cidr_block, &dmz.attachment),
        ] {
            served(
                "the gateway's routes",
                &router,
                "CreateTransitGatewayRoute",
                &[
                    param("DestinationCidrBlock", destination),
                    param(
                        "TransitGatewayRouteTableId",
                        &transit_gateway_route_table,
                    ),
                    param("TransitGatewayAttachmentId", attachment),
                ],
            )
            .await;
        }

        // The workload subnet's own table, explicitly associated with the subnet, sending
        // everything else at the transit gateway.
        let workload_route_table = element(
            &served(
                "the workload table",
                &router,
                "CreateRouteTable",
                &[param("VpcId", &workload.vpc)],
            )
            .await,
            "routeTableId",
        )
        .expect("CreateRouteTable reports the table it made");
        served(
            "the workload table",
            &router,
            "AssociateRouteTable",
            &[
                param("RouteTableId", &workload_route_table),
                param("SubnetId", &workload.subnet),
            ],
        )
        .await;
        served(
            "the workload table",
            &router,
            "CreateRoute",
            &[
                param("RouteTableId", &workload_route_table),
                param("DestinationCidrBlock", DEFAULT_ROUTE),
                param("TransitGatewayId", &transit_gateway),
            ],
        )
        .await;

        let instance = element(
            &served(
                "the workload instance",
                &router,
                "RunInstances",
                &[
                    param("ImageId", &image_id),
                    param("InstanceType", "t3.micro"),
                    param("MinCount", "1"),
                    param("MaxCount", "1"),
                    param("SubnetId", &workload.subnet),
                ],
            )
            .await,
            "instanceId",
        )
        .expect("RunInstances reports the instance it launched");

        Self {
            router,
            transit_gateway,
            transit_gateway_route_table,
            workload_route_table,
            instance,
            workload,
            dmz,
        }
    }

    /// The ONE attachment `DescribeTransitGatewayAttachments` reports for the gateway and the
    /// resource `resource_id`, as its (state of the association, associated route table,
    /// resource type, resource id).
    async fn attachment_of(&self, case: &str, resource_id: &str) -> (String, String, String, String) {
        let body = served(
            case,
            &self.router,
            "DescribeTransitGatewayAttachments",
            &[
                param("Filter.1.Name", "transit-gateway-id"),
                param("Filter.1.Value.1", &self.transit_gateway),
                param("Filter.2.Name", "resource-id"),
                param("Filter.2.Value.1", resource_id),
            ],
        )
        .await;
        let parsed = document(case, &body);
        let items = set_items(parsed.root_element(), "transitGatewayAttachments");
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: expected exactly one attachment for {resource_id}, got {} in {body}",
            items.len()
        );
        let item = items[0];
        let association = child(item, "association")
            .unwrap_or_else(|| panic!("case {case:?}: the attachment must report its association: {body}"));
        (
            child_text(association, "state").unwrap_or_default(),
            child_text(association, "transitGatewayRouteTableId").unwrap_or_default(),
            child_text(item, "resourceType").unwrap_or_default(),
            child_text(item, "resourceId").unwrap_or_default(),
        )
    }
}

/// Every hop of the chain, read from both sides: each reaches its terminal value and each is
/// derivable from the answer before it.
#[tokio::test]
async fn every_hop_of_the_derivation_chain_settles_on_its_terminal_value() {
    let chain = Chain::build().await;

    // HOP 1: the instance becomes visible in the subnet and VPC it was placed in.
    when_reported(
        "the instance",
        &chain.router,
        "DescribeInstances",
        &[param("InstanceId.1", &chain.instance)],
        "instanceId",
        &chain.instance,
    )
    .await;
    let described = served(
        "the instance",
        &chain.router,
        "DescribeInstances",
        &[param("InstanceId.1", &chain.instance)],
    )
    .await;
    for (name, expected) in [
        ("subnetId", chain.workload.subnet.as_str()),
        ("vpcId", chain.workload.vpc.as_str()),
    ] {
        let reported = elements(&described, name);
        assert!(
            reported.iter().any(|value| value == expected),
            "case {:?}: expected the instance to report {name} {expected:?}, got {reported:?}",
            "the instance"
        );
    }

    // HOP 2: the subnet's own route table, and the transit gateway its default route names.
    let tables = served(
        "the subnet's table",
        &chain.router,
        "DescribeRouteTables",
        &[
            param("Filter.1.Name", "association.subnet-id"),
            param("Filter.1.Value.1", &chain.workload.subnet),
        ],
    )
    .await;
    let parsed = document("the subnet's table", &tables);
    let items = set_items(parsed.root_element(), "routeTableSet");
    assert_eq!(
        items.len(),
        1,
        "case {:?}: expected exactly the explicitly associated table, got {} in {tables}",
        "the subnet's table",
        items.len()
    );
    let reported_table = child_text(items[0], "routeTableId").unwrap_or_default();
    assert_eq!(
        reported_table, chain.workload_route_table,
        "case {:?}: expected {:?}, got {reported_table:?}",
        "the subnet's table", chain.workload_route_table
    );
    let defaults: Vec<&str> = set_items(items[0], "routeSet")
        .into_iter()
        .filter(|route| child_text(*route, "destinationCidrBlock").as_deref() == Some(DEFAULT_ROUTE))
        .filter_map(|route| {
            route.children().find(|node| {
                node.is_element() && node.tag_name().name() == "transitGatewayId"
            })
        })
        .filter_map(|node| node.text())
        .collect();
    assert_eq!(
        defaults,
        vec![chain.transit_gateway.as_str()],
        "case {:?}: expected exactly one {DEFAULT_ROUTE} route at {:?}, got {defaults:?} in \
         {tables}",
        "the subnet's table", chain.transit_gateway
    );

    // HOP 3: the attachment of each VPC, whose association settles on `associated` naming the
    // table it was made with. Both sides, so no hop is hard-wired to one attachment.
    for side in [&chain.workload, &chain.dmz] {
        let case = format!("the {} attachment", side.label);
        let deadline = Instant::now() + poll_deadline();
        loop {
            let (state, table, _, _) = chain.attachment_of(&case, &side.vpc).await;
            if state == TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED {
                assert_eq!(
                    table, chain.transit_gateway_route_table,
                    "case {case:?}: expected the association to name \
                     {:?}, got {table:?}",
                    chain.transit_gateway_route_table
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the association never reached \
                 {TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED:?}, last reported {state:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    // HOP 4: the table's routes, searched by the exact destination — the default route resolving
    // to the DMZ attachment, and each VPC's own range resolving to its own attachment.
    for (destination, side) in [
        (DEFAULT_ROUTE, &chain.dmz),
        (chain.workload.cidr_block, &chain.workload),
        (chain.dmz.cidr_block, &chain.dmz),
    ] {
        let case = format!("the {destination} route");
        let body = served(
            &case,
            &chain.router,
            "SearchTransitGatewayRoutes",
            &[
                param(
                    "TransitGatewayRouteTableId",
                    &chain.transit_gateway_route_table,
                ),
                param("Filter.1.Name", "route-search.exact-match"),
                param("Filter.1.Value.1", destination),
            ],
        )
        .await;
        let parsed = document(&case, &body);
        let items = set_items(parsed.root_element(), "routeSet");
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: expected exactly one exact match, got {} in {body}",
            items.len()
        );
        let route = items[0];
        let reported = (
            child_text(route, "destinationCidrBlock").unwrap_or_default(),
            child_text(route, "state").unwrap_or_default(),
            set_items(route, "transitGatewayAttachments")
                .into_iter()
                .filter_map(|item| child_text(item, "transitGatewayAttachmentId"))
                .collect::<Vec<String>>(),
        );
        let expected = (
            destination.to_string(),
            TRANSIT_GATEWAY_ROUTE_STATE_ACTIVE.to_string(),
            vec![side.attachment.clone()],
        );
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }

    // HOP 5: the resource behind the attachment the default route resolved to, and that VPC's own
    // range — the end of the walk.
    let (_, _, resource_type, resource_id) = chain
        .attachment_of("the dmz attachment's resource", &chain.dmz.vpc)
        .await;
    assert_eq!(
        (resource_type.as_str(), resource_id.as_str()),
        ("vpc", chain.dmz.vpc.as_str()),
        "case {:?}: expected the attachment to front the DMZ VPC, got \
         {resource_type:?}/{resource_id:?}",
        "the dmz attachment's resource"
    );
    let vpcs = served(
        "the dmz vpc",
        &chain.router,
        "DescribeVpcs",
        &indexed("VpcIds", &[resource_id.as_str()]),
    )
    .await;
    let cidrs = elements(&vpcs, "cidrBlock");
    assert!(
        cidrs.iter().any(|cidr| cidr == chain.dmz.cidr_block),
        "case {:?}: expected {:?} among {cidrs:?}",
        "the dmz vpc", chain.dmz.cidr_block
    );
}
