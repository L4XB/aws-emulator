// SPDX-License-Identifier: CC0-1.0

//! A route whose target is a VPC PEERING CONNECTION carries traffic only once that peering is
//! ACTIVE.
//!
//! The rule: "the `blackhole` state indicates that the route's target isn't available"
//! (`Route$State`), and the two VPCs of a peering are joined in exactly one state — `active`,
//! which is also the only state both sides' address space is reported in ("CIDR block
//! information is only returned when describing an ACTIVE VPC peering connection",
//! `VpcPeeringConnection$AccepterVpcInfo`). So a route pointed at a peering nobody has accepted
//! yet reads `blackhole`, and it reads `active` only from the moment the accepted peering is.
//!
//! The states a request passes through on its way there are the rows: the `initiating-request`
//! every create is TAKEN in, the `pending-acceptance` it waits in, the `provisioning` an
//! acceptance starts, and the `active` it reaches — read off the ONE route the suite writes, so
//! the state reported for it is derived from the peering each time it is answered for and never
//! frozen at the instant the route was created.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{Param, child_text, document, param, set_items};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// How long a poll of this suite keeps looking for the state the clock owes: far past the
/// service's own transition span, so a loaded or slow host never decides an outcome.
fn poll_deadline() -> Duration {
    ec2::state::TRANSITION_DELAY * 40
}

/// How long one look waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One call that must answer HTTP 200, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The `Status.Code` `DescribeVpcPeeringConnections` reports for one connection.
async fn peering_status(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let body = ok(
        router,
        case,
        "DescribeVpcPeeringConnections",
        &[param("VpcPeeringConnectionId.1", id)],
    )
    .await;
    element(&body, "code").unwrap_or_default()
}

/// Look again until the peering `id` reports `wanted`, or [`poll_deadline`] passes.
async fn poll_until_status(router: &MultiServiceRouter, case: &str, id: &str, wanted: &str) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let seen = peering_status(router, case, id).await;
        if seen == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the peering {id} never reached {wanted:?}, last read {seen:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `state` `DescribeRouteTables` reports for the route to `destination`.
async fn route_state(
    router: &MultiServiceRouter,
    case: &str,
    route_table_id: &str,
    destination: &str,
) -> Option<String> {
    let body = ok(
        router,
        case,
        "DescribeRouteTables",
        &[param("RouteTableId.1", route_table_id)],
    )
    .await;
    let parsed = document(case, &body);
    set_items(parsed.root_element(), "routeTableSet")
        .into_iter()
        .flat_map(|table| set_items(table, "routeSet"))
        .find(|route| child_text(*route, "destinationCidrBlock").as_deref() == Some(destination))
        .and_then(|route| child_text(route, "state"))
}

/// A peering route is a blackhole until the peering it targets is active.
#[tokio::test]
async fn a_route_to_a_peering_is_a_blackhole_until_the_peering_is_active() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a peering nobody has accepted";
    let requester_cidr = "10.32.0.0/16";
    let accepter_cidr = "10.33.0.0/16";

    let mut vpcs: Vec<String> = Vec::new();
    for cidr_block in [requester_cidr, accepter_cidr] {
        let body = ok(&router, case, "CreateVpc", &[param("CidrBlock", cidr_block)]).await;
        vpcs.push(
            element(&body, "vpcId")
                .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no VPC: {body}")),
        );
    }
    let body = ok(
        &router,
        case,
        "CreateVpcPeeringConnection",
        &[param("VpcId", &vpcs[0]), param("PeerVpcId", &vpcs[1])],
    )
    .await;
    let peering_id = element(&body, "vpcPeeringConnectionId")
        .unwrap_or_else(|| panic!("case {case:?}: the create reported no connection: {body}"));
    // Every request is TAKEN in the state EC2 takes one in, whatever the two sides' address
    // space does: the create itself establishes nothing more than that.
    assert_eq!(
        element(&body, "code").as_deref(),
        Some(ec2::state::VPC_PEERING_CONNECTION_STATE_INITIATING_REQUEST),
        "case {case:?}: the create must answer the state a request is taken in, got {body}"
    );

    let body = ok(
        &router,
        case,
        "CreateRouteTable",
        &[param("VpcId", &vpcs[0])],
    )
    .await;
    let route_table_id = element(&body, "routeTableId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRouteTable reported no table: {body}"));
    ok(
        &router,
        case,
        "CreateRoute",
        &[
            param("RouteTableId", &route_table_id),
            param("DestinationCidrBlock", accepter_cidr),
            param("VpcPeeringConnectionId", &peering_id),
        ],
    )
    .await;

    // The route is written while the peering is still being taken in, and reads back as a
    // blackhole straight away: nothing is on the other end of it yet.
    let seen = route_state(&router, case, &route_table_id, accepter_cidr).await;
    assert_eq!(
        seen.as_deref(),
        Some(ec2::state::ROUTE_STATE_BLACKHOLE),
        "case {case:?}: a route to a peering being taken in must be a blackhole, got {seen:?}"
    );

    // And through every state the request passes on its way to being accepted.
    poll_until_status(
        &router,
        case,
        &peering_id,
        ec2::state::VPC_PEERING_CONNECTION_STATE_PENDING_ACCEPTANCE,
    )
    .await;
    let seen = route_state(&router, "a peering waiting for its accepter", &route_table_id, accepter_cidr).await;
    assert_eq!(
        seen.as_deref(),
        Some(ec2::state::ROUTE_STATE_BLACKHOLE),
        "a peering waiting for its accepter: the route must still be a blackhole, got {seen:?}"
    );

    let body = ok(
        &router,
        "the acceptance",
        "AcceptVpcPeeringConnection",
        &[param("VpcPeeringConnectionId", &peering_id)],
    )
    .await;
    // The acceptance STARTS the work of joining the two sides; it does not finish it.
    assert_eq!(
        element(&body, "code").as_deref(),
        Some(ec2::state::VPC_PEERING_CONNECTION_STATE_PROVISIONING),
        "the acceptance: expected the state a peering is set up in, got {body}"
    );
    let seen = route_state(&router, "a peering being set up", &route_table_id, accepter_cidr).await;
    assert_eq!(
        seen.as_deref(),
        Some(ec2::state::ROUTE_STATE_BLACKHOLE),
        "a peering being set up: the route must still be a blackhole, got {seen:?}"
    );

    // Only once the peering carries traffic does the route to it.
    poll_until_status(
        &router,
        "an active peering",
        &peering_id,
        ec2::state::VPC_PEERING_CONNECTION_STATE_ACTIVE,
    )
    .await;
    let seen = route_state(&router, "an active peering", &route_table_id, accepter_cidr).await;
    assert_eq!(
        seen.as_deref(),
        Some(ec2::state::ROUTE_STATE_ACTIVE),
        "an active peering: the route to it must be active, got {seen:?}"
    );

    // The table's own local route is a fact of the VPC and is untouched by any of this.
    let seen = route_state(&router, "the local route", &route_table_id, requester_cidr).await;
    assert_eq!(
        seen.as_deref(),
        Some(ec2::state::ROUTE_STATE_ACTIVE),
        "the local route: expected it active throughout, got {seen:?}"
    );
}
