// SPDX-License-Identifier: CC0-1.0

//! Cover for the state a route propagation stands in the moment it is written, driven over
//! `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: a transit gateway route propagation is in force as soon as the
//! attachment whose routes it propagates carries traffic, so
//! `EnableTransitGatewayRouteTablePropagation` of an attachment already in service answers
//! with the propagation SETTLED in `enabled` — there is nothing left for such a pair to wait
//! out — while a propagation written for an attachment that is still being made reports the
//! transient `enabling` until the clock brings that attachment into service. Which word the
//! response carries is also what the reader reports and what the store holds, so the call, the
//! report and the record cannot disagree.
//!
//! Each row is a distinct input along what that rule generalises over: the kind of attachment
//! that propagates (every kind shares one id space and every kind can propagate), and the
//! state that attachment is in when the propagation is written — in service, or one of the
//! states an attachment passes through before and after it.

use std::time::{Duration, Instant};

use ec2::ops::types::{
    PeeringTgwInfo, TransitGatewayClientVpnAttachment, TransitGatewayPeeringAttachment,
    TransitGatewayVpcAttachment,
};
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, PROPAGATION_STATE_ENABLED,
    PROPAGATION_STATE_ENABLING, TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
    TRANSIT_GATEWAY_ATTACHMENT_STATE_MODIFYING, TRANSIT_GATEWAY_ATTACHMENT_STATE_PENDING,
    TRANSIT_GATEWAY_ATTACHMENT_STATE_PENDING_ACCEPTANCE, TransitGatewayAttachmentView,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, filters};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// How long a poll for a clock-owed move waits before it gives up: far longer than the span
/// this service owes such a move, so a loaded or slow host does not turn a due transition into
/// a failure. Nothing here asserts on how long the wait actually took.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One form field.
fn param(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One call of `action` signed for the Region above.
async fn invoke(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// A transit gateway created through the wire, as the id of the default PROPAGATION route
/// table the create owes it ("we create a default transit gateway route table and use it as …
/// the default propagation route table" — `CreateTransitGateway`).
async fn propagation_route_table(router: &MultiServiceRouter) -> String {
    let (status, body) = invoke(router, "CreateTransitGateway", &[]).await;
    assert_eq!(
        status, 200,
        "CreateTransitGateway must succeed, got {status} with body {body}"
    );
    element(&body, "propagationDefaultRouteTableId")
        .expect("a gateway created with the documented defaults has a propagation route table")
}

/// A VPC attachment in `state`.
fn vpc_attachment(state: &str) -> TransitGatewayAttachmentView {
    TransitGatewayAttachmentView::Vpc(TransitGatewayVpcAttachment {
        transit_gateway_id: Some("tgw-0123456789abcdef0".to_string()),
        vpc_id: Some("vpc-0123456789abcdef0".to_string()),
        vpc_owner_id: Some("210987654321".to_string()),
        state: Some(state.to_string()),
        subnet_ids: Some(vec!["subnet-0123456789abcdef0".to_string()]),
        ..Default::default()
    })
}

/// A transit gateway peering attachment in `state`.
fn peering_attachment(state: &str) -> TransitGatewayAttachmentView {
    TransitGatewayAttachmentView::Peering(TransitGatewayPeeringAttachment {
        requester_tgw_info: Some(PeeringTgwInfo {
            transit_gateway_id: Some("tgw-0123456789abcdef0".to_string()),
            owner_id: Some("210987654321".to_string()),
            region: Some(REGION.to_string()),
            ..Default::default()
        }),
        accepter_tgw_info: Some(PeeringTgwInfo {
            transit_gateway_id: Some("tgw-00000000000000aaa".to_string()),
            owner_id: Some("210987654321".to_string()),
            region: Some("us-west-2".to_string()),
            ..Default::default()
        }),
        state: Some(state.to_string()),
        ..Default::default()
    })
}

/// A Client VPN attachment in `state`.
fn client_vpn_attachment(state: &str) -> TransitGatewayAttachmentView {
    TransitGatewayAttachmentView::ClientVpn(TransitGatewayClientVpnAttachment {
        transit_gateway_id: Some("tgw-0123456789abcdef0".to_string()),
        client_vpn_endpoint_id: Some("cvpn-endpoint-0123456789abcdef0".to_string()),
        client_vpn_owner_id: Some("210987654321".to_string()),
        state: Some(state.to_string()),
        ..Default::default()
    })
}

/// One row: an attachment of some kind in some state, and the propagation state enabling a
/// propagation of it must answer with.
struct Row {
    /// The case name every assertion of the row carries.
    case: &'static str,
    /// The attachment, as the store holds it.
    view: fn(&str) -> TransitGatewayAttachmentView,
    /// The `TransitGatewayAttachmentState` that attachment is in.
    attachment_state: &'static str,
    /// The `TransitGatewayPropagationState` the enable's own response must carry.
    expected: &'static str,
}

/// The rows: every attachment kind this crate stores, in service, and the states an attachment
/// stands in while it is NOT in service — the member names come from
/// `smithy_query(query="shape",shape="TransitGatewayAttachmentState")`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a VPC attachment in service",
            view: vpc_attachment,
            attachment_state: TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            expected: PROPAGATION_STATE_ENABLED,
        },
        Row {
            case: "a peering attachment in service",
            view: peering_attachment,
            attachment_state: TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            expected: PROPAGATION_STATE_ENABLED,
        },
        Row {
            case: "a Client VPN attachment in service",
            view: client_vpn_attachment,
            attachment_state: TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            expected: PROPAGATION_STATE_ENABLED,
        },
        Row {
            case: "a VPC attachment still being made",
            view: vpc_attachment,
            attachment_state: TRANSIT_GATEWAY_ATTACHMENT_STATE_PENDING,
            expected: PROPAGATION_STATE_ENABLING,
        },
        Row {
            case: "a peering attachment waiting to be accepted",
            view: peering_attachment,
            attachment_state: TRANSIT_GATEWAY_ATTACHMENT_STATE_PENDING_ACCEPTANCE,
            expected: PROPAGATION_STATE_ENABLING,
        },
        Row {
            case: "a VPC attachment being modified",
            view: vpc_attachment,
            attachment_state: TRANSIT_GATEWAY_ATTACHMENT_STATE_MODIFYING,
            expected: PROPAGATION_STATE_ENABLING,
        },
    ]
}

/// Store the attachment `row` describes and answer its `TransitGatewayAttachmentId`.
fn seed_attachment(engine: &engine::InMemoryEngine, row: &Row) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_transit_gateway_attachment((row.view)(row.attachment_state))
        .expect("the store holds the seeded attachment")
}

/// The state the store holds for one (route table, attachment) pair, or `None` when it holds
/// no propagation for it at all.
fn stored_state(
    engine: &engine::InMemoryEngine,
    route_table_id: &str,
    attachment_id: &str,
) -> Option<String> {
    engine
        .state::<Ec2State>()
        .lock()
        .transit_gateway_propagations
        .get(&(route_table_id.to_string(), attachment_id.to_string()))
        .map(|record| record.state.clone())
}

/// The states `GetTransitGatewayRouteTablePropagations` reports for one attachment of
/// `route_table_id`.
async fn reported_states(
    router: &MultiServiceRouter,
    route_table_id: &str,
    attachment_id: &str,
) -> Vec<String> {
    let mut params = vec![param("TransitGatewayRouteTableId", route_table_id)];
    params.extend(filters(&[("transit-gateway-attachment-id", &[attachment_id])]));
    let (status, body) = invoke(router, "GetTransitGatewayRouteTablePropagations", &params).await;
    assert_eq!(
        status, 200,
        "GetTransitGatewayRouteTablePropagations must succeed, got {status} with body {body}"
    );
    elements(&body, "state")
}

/// RULE: the enable's own response reports the propagation settled in `enabled` when the
/// attachment it propagates from is in service, and the transient `enabling` only while that
/// attachment is not — a propagation of an attachment still being made reaches `enabled` on
/// the clock, with nobody asking for it.
#[tokio::test]
async fn an_enable_answers_the_state_its_attachment_allows() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let route_table_id = propagation_route_table(&router).await;
        let attachment_id = seed_attachment(&engine, &row);
        let request = vec![
            param("TransitGatewayRouteTableId", &route_table_id),
            param("TransitGatewayAttachmentId", &attachment_id),
        ];

        let (status, body) =
            invoke(&router, "EnableTransitGatewayRouteTablePropagation", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the enable, got {status} with body {body}"
        );
        assert_eq!(
            element(&body, "state").as_deref(),
            Some(row.expected),
            "case {case:?}: expected the enable to answer {expected:?}, got body {body}",
            expected = row.expected
        );
        assert_eq!(
            element(&body, "transitGatewayAttachmentId").as_deref(),
            Some(attachment_id.as_str()),
            "case {case:?}: expected the propagating attachment's id, got {body}"
        );
        assert_eq!(
            element(&body, "transitGatewayRouteTableId").as_deref(),
            Some(route_table_id.as_str()),
            "case {case:?}: expected the propagation route table's id, got {body}"
        );

        // The store holds exactly what the call answered, and the reader reports it: a word
        // the response invented would show up as a disagreement here.
        assert_eq!(
            stored_state(&engine, &route_table_id, &attachment_id).as_deref(),
            Some(row.expected),
            "case {case:?}: the store must hold the state the response reported"
        );
        assert_eq!(
            reported_states(&router, &route_table_id, &attachment_id).await,
            vec![row.expected.to_string()],
            "case {case:?}: the reader must report the state the response reported"
        );

        // And a propagation that did report a transient state is carried to `enabled` by the
        // clock alone — polled for the CONDITION, never for a span, so the row holds on a host
        // of any speed.
        if row.expected == PROPAGATION_STATE_ENABLING {
            let give_up_at = Instant::now() + CLOCK_DEADLINE;
            loop {
                let reported = reported_states(&router, &route_table_id, &attachment_id).await;
                if reported == vec![PROPAGATION_STATE_ENABLED.to_string()] {
                    break;
                }
                assert!(
                    Instant::now() < give_up_at,
                    "case {case:?}: the clock owed this propagation its enabled state, still \
                     reporting {reported:?}"
                );
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        }
    }
}

/// RULE, read the other way round: a pair the enable settled needs no second call and no wait
/// — the very first read after the enable already reports `enabled`, and the pair is refused a
/// second enable with the propagation's own duplicate code because it already propagates.
#[tokio::test]
async fn a_settled_propagation_is_in_force_at_the_first_read() {
    for row in rows()
        .into_iter()
        .filter(|row| row.expected == PROPAGATION_STATE_ENABLED)
    {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let route_table_id = propagation_route_table(&router).await;
        let attachment_id = seed_attachment(&engine, &row);
        let request = vec![
            param("TransitGatewayRouteTableId", &route_table_id),
            param("TransitGatewayAttachmentId", &attachment_id),
        ];

        let (status, body) =
            invoke(&router, "EnableTransitGatewayRouteTablePropagation", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the enable, got {status} with body {body}"
        );
        assert_eq!(
            reported_states(&router, &route_table_id, &attachment_id).await,
            vec![PROPAGATION_STATE_ENABLED.to_string()],
            "case {case:?}: a settled propagation is in force at the first read"
        );

        let (status, body) =
            invoke(&router, "EnableTransitGatewayRouteTablePropagation", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a pair that already propagates cannot be enabled again, got \
             {status} with body {body}"
        );
        assert_eq!(
            super::ec2_query::error_code(&body),
            ec2::state::TRANSIT_GATEWAY_ROUTE_TABLE_PROPAGATION_DUPLICATE,
            "case {case:?}: expected the propagation's own duplicate code, got {body}"
        );
        assert_eq!(
            stored_state(&engine, &route_table_id, &attachment_id).as_deref(),
            Some(PROPAGATION_STATE_ENABLED),
            "case {case:?}: a refused enable must leave the settled propagation as it was"
        );
    }
}
