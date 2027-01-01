// SPDX-License-Identifier: CC0-1.0

//! How many Connect peers one transit gateway Connect attachment carries, driven over the wire
//! the service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose
//! body carries `Action=CreateTransitGatewayConnectPeer`, answered with XML (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! RULE: a Connect peer is admitted only while its Connect attachment carries fewer than the
//! number of peers the transit gateway quotas publish for one attachment
//! ([`ec2::state::MAX_CONNECT_PEERS_PER_CONNECT_ATTACHMENT`], "Connect peers (GRE tunnels) per
//! Connect attachment"); the create past that count is refused with EC2's own code and sentence
//! and writes nothing, and the count is PER ATTACHMENT and is of the peers the attachment still
//! carries — so a second Connect attachment gets its own allowance and a peer whose deletion has
//! settled frees its place.
//!
//! The rows span what the rule generalises over: every position in the allowance (the first peer,
//! each peer up to the published maximum, and the one past it), each of the two Connect
//! attachments the fixture builds on one transit gateway, and the allowance AFTER a peer of a full
//! attachment has been deleted.

use std::time::Instant;

use ec2::state::{
    CONNECT_PEER_STATE_AVAILABLE, CONNECT_PEER_STATE_DELETED, CONNECT_PEER_STATE_PENDING,
    MAX_CONNECT_PEERS_PER_CONNECT_ATTACHMENT, TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
    TRANSIT_GATEWAY_CONNECT_PEER_LIMIT_EXCEEDED,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    POLL_INTERVAL, call, element, elements, error_code, error_message, indexed, poll_deadline,
};
use super::wire::{Param, param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The transit gateway CIDR block the fixture's gateway publishes, so a Connect peer that names
/// no `TransitGatewayAddress` is given one out of it ("If not specified, Amazon automatically
/// assigns the first available IP address from the transit gateway CIDR block",
/// `CreateTransitGatewayConnectPeerRequest$TransitGatewayAddress`).
const GATEWAY_CIDR_BLOCK: &str = "192.168.200.0/24";

/// One call that must succeed, as its body.
async fn served(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Look again until `action` reports `wanted` for `name`, or [`poll_deadline`] passes: what is
/// waited on is the STATE the resource reports, never a span of time.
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

/// The emulator with one transit gateway carrying two Connect attachments, each over its own VPC
/// attachment, every one of them in service.
struct Fixture {
    router: MultiServiceRouter,
    /// The two Connect attachments, each with its own peer allowance.
    connects: [String; 2],
}

impl Fixture {
    async fn new() -> Self {
        let (router, _engine) = super::ec2_query::emulator();
        let gateway = element(
            &served(
                "the gateway",
                &router,
                "CreateTransitGateway",
                &[
                    param("Options.DefaultRouteTableAssociation", "disable"),
                    param("Options.DefaultRouteTablePropagation", "disable"),
                    param("Options.TransitGatewayCidrBlocks.1", GATEWAY_CIDR_BLOCK),
                ],
            )
            .await,
            "transitGatewayId",
        )
        .expect("CreateTransitGateway reports the gateway it made");

        let mut connects = Vec::new();
        for (index, (vpc_cidr, subnet_cidr)) in
            [("10.60.0.0/16", "10.60.1.0/24"), ("10.61.0.0/16", "10.61.1.0/24")]
                .into_iter()
                .enumerate()
        {
            let case = format!("the transport network {index}");
            let vpc = element(
                &served(
                    &case,
                    &router,
                    "CreateVpc",
                    &[param("CidrBlock", vpc_cidr)],
                )
                .await,
                "vpcId",
            )
            .expect("CreateVpc reports the VPC it made");
            let subnet = element(
                &served(
                    &case,
                    &router,
                    "CreateSubnet",
                    &[
                        param("VpcId", &vpc),
                        param("CidrBlock", subnet_cidr),
                        param("AvailabilityZone", "us-west-2a"),
                    ],
                )
                .await,
                "subnetId",
            )
            .expect("CreateSubnet reports the subnet it made");

            let mut params = vec![param("TransitGatewayId", &gateway), param("VpcId", &vpc)];
            params.extend(indexed("SubnetIds", &[subnet.as_str()]));
            let transport = element(
                &served(
                    &case,
                    &router,
                    "CreateTransitGatewayVpcAttachment",
                    &params,
                )
                .await,
                "transitGatewayAttachmentId",
            )
            .expect("the VPC attachment reports its id");
            when_reported(
                &case,
                &router,
                "DescribeTransitGatewayAttachments",
                &indexed("TransitGatewayAttachmentIds", &[transport.as_str()]),
                "state",
                TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            )
            .await;

            let connect = element(
                &served(
                    &case,
                    &router,
                    "CreateTransitGatewayConnect",
                    &[
                        param("TransportTransitGatewayAttachmentId", &transport),
                        param("Options.Protocol", "gre"),
                    ],
                )
                .await,
                "transitGatewayAttachmentId",
            )
            .expect("the Connect attachment reports its id");
            when_reported(
                &case,
                &router,
                "DescribeTransitGatewayConnects",
                &indexed("TransitGatewayAttachmentIds", &[connect.as_str()]),
                "state",
                TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            )
            .await;
            connects.push(connect);
        }

        Self {
            router,
            connects: [connects[0].clone(), connects[1].clone()],
        }
    }

    /// One `CreateTransitGatewayConnectPeer` on `connect`, with the `nth` distinct appliance
    /// address and inside range of this suite — each peer of a gateway needs its own, which is
    /// another rule of this operation and not the one under test.
    async fn create_peer(&self, connect: &str, nth: usize) -> (u16, String) {
        call(
            &self.router,
            REGION,
            "CreateTransitGatewayConnectPeer",
            &[
                param("TransitGatewayAttachmentId", connect),
                param("PeerAddress", &format!("10.70.{nth}.10")),
                param("InsideCidrBlocks.1", &format!("169.254.{nth}.0/29")),
            ],
        )
        .await
    }

    /// The ids of the peers `DescribeTransitGatewayConnectPeers` reports for `connect`, which is
    /// what "nothing was written" is read back through.
    async fn peers_of(&self, case: &str, connect: &str) -> Vec<String> {
        let body = served(
            case,
            &self.router,
            "DescribeTransitGatewayConnectPeers",
            &[
                param("Filter.1.Name", "transit-gateway-attachment-id"),
                param("Filter.1.Value.1", connect),
            ],
        )
        .await;
        let mut reported = elements(&body, "transitGatewayConnectPeerId");
        reported.sort();
        reported
    }
}

/// Every position of the allowance, on each of the two Connect attachments: the peers up to the
/// published maximum are admitted and the one past it is refused, with nothing written for it.
#[tokio::test]
async fn a_connect_attachment_carries_only_its_published_number_of_peers() {
    let fixture = Fixture::new().await;
    let mut nth = 0usize;

    for (index, connect) in fixture.connects.iter().enumerate() {
        let mut admitted: Vec<String> = Vec::new();
        for position in 1..=MAX_CONNECT_PEERS_PER_CONNECT_ATTACHMENT {
            nth += 1;
            let case = format!("attachment {index}, peer {position} of the allowance");
            let (status, body) = fixture.create_peer(connect, nth).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 inside the allowance, got {status} with body \
                 {body}"
            );
            let reported_state = element(&body, "state");
            assert_eq!(
                reported_state.as_deref(),
                Some(CONNECT_PEER_STATE_PENDING),
                "case {case:?}: expected a peer answered in {CONNECT_PEER_STATE_PENDING:?}, got \
                 {reported_state:?}"
            );
            let mut peer = element(&body, "transitGatewayConnectPeerId")
                .unwrap_or_else(|| panic!("case {case:?}: the peer must report its id: {body}"));
            admitted.push(std::mem::take(&mut peer));
            admitted.sort();
            let held = fixture.peers_of(&case, connect).await;
            assert_eq!(
                held, admitted,
                "case {case:?}: expected the attachment to hold {admitted:?}, got {held:?}"
            );
        }

        // The one past the allowance: EC2's own code and sentence, and NOTHING written.
        nth += 1;
        let case = format!(
            "attachment {index}, peer {} past the allowance",
            MAX_CONNECT_PEERS_PER_CONNECT_ATTACHMENT + 1
        );
        let (status, body) = fixture.create_peer(connect, nth).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 past the allowance, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, TRANSIT_GATEWAY_CONNECT_PEER_LIMIT_EXCEEDED,
            "case {case:?}: expected {TRANSIT_GATEWAY_CONNECT_PEER_LIMIT_EXCEEDED:?}, got {code:?}"
        );
        let message = error_message(&body);
        let expected_message = "The maximum number of Connect peers has been reached.";
        assert_eq!(
            message, expected_message,
            "case {case:?}: expected {expected_message:?}, got {message:?}"
        );
        let held = fixture.peers_of(&case, connect).await;
        assert_eq!(
            held, admitted,
            "case {case:?}: the refusal must write nothing, so the attachment still holds \
             {admitted:?}, got {held:?}"
        );
    }
}

/// The allowance is of the peers the attachment STILL CARRIES: once a peer's deletion has
/// settled, the next create is admitted again — and until it has settled, it is not.
#[tokio::test]
async fn a_deleted_peer_frees_its_place_in_the_allowance() {
    let fixture = Fixture::new().await;
    let connect = fixture.connects[0].clone();
    let case = "the full attachment";

    let mut peers: Vec<String> = Vec::new();
    for position in 1..=MAX_CONNECT_PEERS_PER_CONNECT_ATTACHMENT {
        let (status, body) = fixture.create_peer(&connect, position).await;
        assert_eq!(
            status, 200,
            "case {case:?}: peer {position} is inside the allowance, got {status} with body {body}"
        );
        peers.push(
            element(&body, "transitGatewayConnectPeerId")
                .unwrap_or_else(|| panic!("case {case:?}: the peer must report its id: {body}")),
        );
    }

    let over_the_allowance = MAX_CONNECT_PEERS_PER_CONNECT_ATTACHMENT + 1;
    let (status, _) = fixture.create_peer(&connect, over_the_allowance).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a full attachment refuses another peer, got {status}"
    );

    // A peer on its way out is still carried, so the place is not free yet.
    let going = peers.last().expect("the allowance is not empty").clone();
    let deleting = served(
        case,
        &fixture.router,
        "DeleteTransitGatewayConnectPeer",
        &[param("TransitGatewayConnectPeerId", &going)],
    )
    .await;
    let deleting_state = element(&deleting, "state");
    assert_ne!(
        deleting_state.as_deref(),
        Some(CONNECT_PEER_STATE_AVAILABLE),
        "case {case:?}: the delete must leave the peer out of service, got {deleting_state:?}"
    );
    let (status, body) = fixture.create_peer(&connect, over_the_allowance).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a peer whose deletion has not settled is still carried, got {status} \
         with body {body}"
    );

    // Once the deletion has settled, the place is free and the next peer is admitted.
    when_reported(
        case,
        &fixture.router,
        "DescribeTransitGatewayConnectPeers",
        &indexed("TransitGatewayConnectPeerIds", &[going.as_str()]),
        "state",
        CONNECT_PEER_STATE_DELETED,
    )
    .await;
    let (status, body) = fixture.create_peer(&connect, over_the_allowance).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the settled deletion frees a place, got {status} with body {body}"
    );

    // And the attachment is full again at the same count.
    let (status, body) = fixture
        .create_peer(&connect, over_the_allowance + 1)
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the allowance is the same count again, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, TRANSIT_GATEWAY_CONNECT_PEER_LIMIT_EXCEEDED,
        "case {case:?}: expected {TRANSIT_GATEWAY_CONNECT_PEER_LIMIT_EXCEEDED:?}, got {code:?}"
    );

    // The published allowance itself, so a row above cannot pass by testing a different count.
    assert_eq!(
        MAX_CONNECT_PEERS_PER_CONNECT_ATTACHMENT, 4,
        "the transit gateway quotas publish four Connect peers per Connect attachment, this \
         emulator admits {MAX_CONNECT_PEERS_PER_CONNECT_ATTACHMENT}"
    );
}
