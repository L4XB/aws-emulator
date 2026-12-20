// SPDX-License-Identifier: CC0-1.0

//! Which outcome `iotwireless:AssociateWirelessGatewayWithThing` answers when the two
//! questions it asks disagree, across the two services that own the two halves of the
//! binding.
//!
//! The operation asks TWO things: whether the AWS IoT control plane holds the thing the
//! request names — a record of that plane, not of AWS IoT Wireless — and whether some other
//! wireless gateway already holds it. Only a configuration with the AWS IoT control plane
//! mounted beside this service on ONE engine, as `core/router` ships them, can answer the
//! first, so only there can the two disagree.
//!
//! The rule these rows pin: **existence of the named thing is settled FIRST — a thing that
//! plane holds nothing under is refused 404 `ResourceNotFoundException` whatever any gateway
//! holds — and only a thing it does hold is then weighed against the holder: one already held
//! by ANOTHER gateway is refused 409 `ConflictException`, and one held by nobody is stored
//! (204), replacing whatever thing the addressed gateway carried.**
//!
//! What the single service decides on its own — the forms a `ThingArn` names a thing in, the
//! gateway end of the binding, and what the refusals persist — is pinned by
//! `wireless_gateway_thing_association.rs` beside this file.
//!
//! The two-service assembly, the signed call and the parsed answer are the DEVICE end's
//! harness, shared from `iot_registry_device_thing_association` rather than copied: the suites
//! of `tests/all` are modules of one test target.

use serde_json::json;

use crate::iot_registry_device_thing_association::{thing_arn, Answer, Emulator, IOTWIRELESS};

/// The sentences AWS answers each refusal with, written here as the literals AWS answers
/// rather than read from the implementation, so a wording that drifts away from one fails
/// this suite.
const THING_NOT_FOUND_MESSAGE: &str = "ThingName doesn't exist";
const THING_ATTACHED_TO_OTHER_GATEWAY: &str = "ThingName was attached to other WirelessGateway";

/// `iotwireless:CreateWirelessGateway`; answers the `Id` it minted.
async fn create_gateway(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .call(
            IOTWIRELESS,
            "POST",
            "/wireless-gateways",
            Some(json!({ "Name": name, "LoRaWAN": {} })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "setup: CreateWirelessGateway must answer 201, got {} {:?}",
        created.status, created.body
    );
    created.text("/Id")
}

/// `iotwireless:AssociateWirelessGatewayWithThing`.
async fn associate(emulator: &Emulator, gateway_id: &str, thing_arn: &str) -> Answer {
    emulator
        .call(
            IOTWIRELESS,
            "PUT",
            &format!("/wireless-gateways/{gateway_id}/thing"),
            Some(json!({ "ThingArn": thing_arn })),
        )
        .await
}

/// What `iotwireless:GetWirelessGateway` reports for the gateway `id`.
async fn read_gateway(emulator: &Emulator, id: &str) -> Answer {
    emulator
        .call(
            IOTWIRELESS,
            "GET",
            &format!("/wireless-gateways/{id}?identifierType=WirelessGatewayId"),
            None,
        )
        .await
}

/// One row: the thing a case names, which of the two planes holds it, and the answer AWS
/// gives for it.
struct Row {
    case: &'static str,
    /// The thing's name, which its ARN spells.
    name: &'static str,
    /// Whether the AWS IoT registry still holds the thing when the call is made.
    registry_keeps: bool,
    /// Whether the FIRST gateway takes the thing before the call is made.
    gateway_holds: bool,
    expected_status: u16,
    expected_message: &'static str,
}

/// RULE: the two questions in order — a thing the registry does not hold is refused 404
/// whatever gateway holds it, a thing it holds that another gateway holds is refused 409, and
/// a thing nobody holds is stored.
#[tokio::test]
async fn the_registry_decides_before_the_holder_does() {
    let emulator = Emulator::new();
    let holder = create_gateway(&emulator, "HoldingGateway").await;
    let taker = create_gateway(&emulator, "TakingGateway").await;

    // The rows differ along the two answers the operation weighs: whether the AWS IoT
    // registry holds the named thing, and whether the first gateway holds it. The last row is
    // the case where the two disagree — a thing a gateway holds that the registry no longer
    // does — which is the one that tells the order apart.
    let rows = [
        Row {
            case: "a thing the registry holds and no gateway does",
            name: "gw-free-sensor",
            registry_keeps: true,
            gateway_holds: false,
            expected_status: 204,
            expected_message: "",
        },
        Row {
            case: "a thing the registry holds and another gateway holds",
            name: "gw-held-sensor",
            registry_keeps: true,
            gateway_holds: true,
            expected_status: 409,
            expected_message: THING_ATTACHED_TO_OTHER_GATEWAY,
        },
        Row {
            case: "a thing the registry holds nothing under and no gateway holds",
            name: "gw-absent-sensor",
            registry_keeps: false,
            gateway_holds: false,
            expected_status: 404,
            expected_message: THING_NOT_FOUND_MESSAGE,
        },
        Row {
            case: "a thing another gateway holds that the registry no longer holds",
            name: "gw-vanished-sensor",
            registry_keeps: false,
            gateway_holds: true,
            expected_status: 404,
            expected_message: THING_NOT_FOUND_MESSAGE,
        },
    ];

    for row in rows {
        let case = row.case;
        let arn = thing_arn(row.name);
        // The thing exists in the registry for as long as the setup needs it: a gateway can
        // only take a thing the registry answered for, and a row that asks for a thing the
        // registry no longer holds has it deleted afterwards.
        let created = emulator.create_thing(row.name).await;
        assert_eq!(
            created.status, 200,
            "setup {case:?}: CreateThing({}) must answer 200, got {} {:?}",
            row.name, created.status, created.body
        );
        if row.gateway_holds {
            let taken = associate(&emulator, &holder, &arn).await;
            assert_eq!(
                taken.status, 204,
                "setup {case:?}: the first gateway must take {arn:?}, got {} {:?}",
                taken.status, taken.body
            );
        }
        if !row.registry_keeps {
            let deleted = emulator.delete_thing(row.name).await;
            assert_eq!(
                deleted.status, 200,
                "setup {case:?}: DeleteThing({}) must answer 200, got {} {:?}",
                row.name, deleted.status, deleted.body
            );
        }

        let answered = associate(&emulator, &taker, &arn).await;
        assert_eq!(
            answered.status, row.expected_status,
            "case {case:?}: expected {}, got {} {:?}",
            row.expected_status, answered.status, answered.body
        );
        if row.expected_status == 204 {
            let read = read_gateway(&emulator, &taker).await;
            assert_eq!(
                (read.status, read.text("/ThingArn"), read.text("/ThingName")),
                (200, arn.clone(), row.name.to_string()),
                "case {case:?}: the gateway must report the thing it took, got {} {:?}",
                read.status,
                read.body
            );
        } else {
            let expected_code = if row.expected_status == 409 {
                "ConflictException"
            } else {
                "ResourceNotFoundException"
            };
            assert_eq!(
                answered.error_code, expected_code,
                "case {case:?}: expected {expected_code}, got {:?}",
                answered.error_code
            );
            assert_eq!(
                answered.text("/Message"),
                row.expected_message,
                "case {case:?}: expected {:?}, got {:?}",
                row.expected_message,
                answered.body
            );
        }

        // A refused call wrote nothing, so the gateway that took the thing still holds it —
        // the registry forgetting a thing does not release the binding a served call wrote.
        if row.gateway_holds {
            let read = read_gateway(&emulator, &holder).await;
            assert_eq!(
                read.text("/ThingName"),
                row.name,
                "case {case:?}: the holding gateway must keep its thing, got {:?}",
                read.body
            );
        }
    }
}
