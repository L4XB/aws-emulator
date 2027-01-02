// SPDX-License-Identifier: CC0-1.0

//! A multicast group's PARTICIPATING GATEWAYS are resolved against gateway state, end to
//! end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * `LoRaWAN.ParticipatingGateways.GatewayList` names the wireless gateways a group's
//!   downlinks go out through, so every id in it must resolve to a gateway this account
//!   holds — a list that names one it does not is refused 404
//!   `ResourceNotFoundException` naming the offending id, wherever in the list it sits and
//!   whether it was deleted or never minted;
//! * the refused write creates and changes nothing: no group is minted and a patched group
//!   keeps the list it had;
//! * a list of gateways that DO resolve, and an empty list (the member's published minimum
//!   length), are accepted and read back.
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are
//! modules of ONE test target, so `call`, `error_code`, `router` and `get_group` are shared
//! from there rather than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router, ACCOUNT};
use super::multicast_group_device_association::seed_gateway;
use super::multicast_group_lifecycle::get_group;

/// The member every error shape of this model declares its text in.
/// Source: `smithy_query(query="shape", shape="ResourceNotFoundException")`.
const MESSAGE_MEMBER: &str = "Message";

/// `GatewayListMulticast`'s published length range — the member the rules below are about.
/// Source: `smithy_query(query="shape", shape="ParticipatingGatewaysMulticast")`.
const GATEWAY_LIST_MIN_LEN: usize = 0;
const GATEWAY_LIST_MAX_LEN: usize = 20;

/// A `WirelessGatewayId` the service's own id form admits but no create here ever minted.
const UNMINTED_GATEWAY_ID: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";

/// The sentence a multicast-group write refuses a listed gateway the account does not hold
/// with: the refusing operation's name joined to the calling account, then the clause
/// naming the offending id from the request's own list.
fn missing_gateway_message(operation: &str, gateway_id: &str) -> String {
    format!(
        "{operation}-{ACCOUNT} wireless gateway doesn't exist, wireless gateway ID = \
         {gateway_id}"
    )
}

/// The `LoRaWAN` block a multicast group is created or patched with, naming `gateways`.
fn lorawan_naming(gateways: &[&str]) -> Value {
    json!({
        "RfRegion": "US915",
        "DlClass": "ClassC",
        "ParticipatingGateways": {
            "GatewayList": gateways,
            "TransmissionInterval": 500,
        },
    })
}

/// Delete gateway `id` and confirm its reader no longer holds it.
async fn delete_gateway(router: &MultiServiceRouter, id: &str) {
    let (status, deleted) = call(
        router,
        Method::DELETE,
        &format!("/wireless-gateways/{id}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "deleting gateway {id:?}: got {status} {deleted}"
    );
    let (status, gone) = call(
        router,
        Method::GET,
        &format!("/wireless-gateways/{id}?identifierType=WirelessGatewayId"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the deleted gateway {id:?} must no longer resolve, got {status} {gone}"
    );
}

/// How many multicast groups the account holds right now.
async fn group_count(router: &MultiServiceRouter) -> usize {
    let (status, listed) = call(router, Method::GET, "/multicast-groups", None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "listing multicast groups: got {status} {listed}"
    );
    listed["MulticastGroupList"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// RULE: a `GatewayList` whose every id resolves is accepted and reads back, including the
/// empty list the member's published minimum admits and a list at its published maximum.
#[tokio::test]
async fn a_gateway_list_of_gateways_the_account_holds_is_accepted() {
    let router = router();

    let mut live = Vec::new();
    for index in 0..GATEWAY_LIST_MAX_LEN {
        live.push(
            seed_gateway(
                &router,
                &format!("LiveGateway{index}"),
                &format!("a84041000181c0{index:02x}"),
            )
            .await,
        );
    }
    let live: Vec<&str> = live.iter().map(String::as_str).collect();

    // (case, the list the create carries)
    let lists: Vec<(&str, Vec<&str>)> = vec![
        ("the empty list, the published minimum", Vec::new()),
        ("one live gateway", live[..1].to_vec()),
        ("three live gateways", live[..3].to_vec()),
        ("the published maximum", live.clone()),
    ];

    for (case, list) in lists {
        assert!(
            list.len() <= GATEWAY_LIST_MAX_LEN,
            "case {case:?}: the case itself must stay inside the published length range \
             {GATEWAY_LIST_MIN_LEN}..{GATEWAY_LIST_MAX_LEN}, got {}",
            list.len()
        );
        let lorawan = lorawan_naming(&list);
        let (status, created) = call(
            &router,
            Method::POST,
            "/multicast-groups",
            Some(json!({ "Name": format!("Live{}", list.len()), "LoRaWAN": lorawan })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: expected 201, got {status} {created}"
        );

        let id = created["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no Id in {created}"));
        let (status, fetched) = get_group(&router, id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from the reader, got {status} {fetched}"
        );
        assert_eq!(
            fetched["LoRaWAN"]["ParticipatingGateways"]["GatewayList"],
            json!(list),
            "case {case:?}: expected the stored list {list:?}, got {fetched}"
        );
    }
}

/// RULE: a `GatewayList` naming a gateway the account does not hold is refused 404, naming
/// the offending id, and no group is created — whether that id was deleted or never minted,
/// and wherever in the list it sits.
#[tokio::test]
async fn a_gateway_list_naming_a_gateway_the_account_does_not_hold_is_refused() {
    let router = router();

    let live_one = seed_gateway(&router, "ListedLiveOne", "a84041000181c101").await;
    let live_two = seed_gateway(&router, "ListedLiveTwo", "a84041000181c102").await;
    let deleted = seed_gateway(&router, "ListedDeleted", "a84041000181c103").await;

    // A live gateway reads back through the group it is named in, so the refusals below
    // are about the gateway's absence and not about the member being rejected outright.
    let (status, accepted) = call(
        &router,
        Method::POST,
        "/multicast-groups",
        Some(json!({
            "Name": "BeforeTheDelete",
            "LoRaWAN": lorawan_naming(&[deleted.as_str()]),
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "a list naming a live gateway must be accepted, got {status} {accepted}"
    );
    let accepted_id = accepted["Id"].as_str().expect("an Id").to_string();
    let (status, dropped) = call(
        &router,
        Method::DELETE,
        &format!("/multicast-groups/{accepted_id}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "deleting the first group: got {status} {dropped}"
    );

    delete_gateway(&router, &deleted).await;

    // (case, the list the create carries, the id the refusal must name)
    let rows: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "a deleted gateway, alone in the list",
            vec![deleted.as_str()],
            deleted.as_str(),
        ),
        (
            "a deleted gateway, first of three",
            vec![deleted.as_str(), live_one.as_str(), live_two.as_str()],
            deleted.as_str(),
        ),
        (
            "a deleted gateway, last of three",
            vec![live_one.as_str(), live_two.as_str(), deleted.as_str()],
            deleted.as_str(),
        ),
        (
            "an id nothing ever minted, in the middle",
            vec![live_one.as_str(), UNMINTED_GATEWAY_ID, live_two.as_str()],
            UNMINTED_GATEWAY_ID,
        ),
        (
            "two absent ids: the refusal names the first",
            vec![UNMINTED_GATEWAY_ID, deleted.as_str()],
            UNMINTED_GATEWAY_ID,
        ),
    ];

    for (case, list, named) in rows {
        let before = group_count(&router).await;
        let (status, refused) = call(
            &router,
            Method::POST,
            "/multicast-groups",
            Some(json!({
                "Name": format!("Refused{}", case.len()),
                "LoRaWAN": lorawan_naming(&list),
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "case {case:?}: expected 404, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {refused}"
        );
        let expected = missing_gateway_message("CreateMulticastGroup", named);
        assert_eq!(
            refused.get(MESSAGE_MEMBER).and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {refused}"
        );
        assert!(
            refused.get("Id").is_none() && refused.get("Arn").is_none(),
            "case {case:?}: a refused create must mint nothing, got {refused}"
        );
        assert_eq!(
            group_count(&router).await,
            before,
            "case {case:?}: a refused create must leave the group store as it was"
        );
    }
}

/// RULE: the same question is asked of a PATCH that re-points the list, and a refused patch
/// leaves the group with the gateways it had.
#[tokio::test]
async fn patching_a_gateway_list_with_a_gateway_that_is_gone_is_refused() {
    let router = router();

    let live_one = seed_gateway(&router, "PatchLiveOne", "a84041000181c201").await;
    let live_two = seed_gateway(&router, "PatchLiveTwo", "a84041000181c202").await;
    let doomed = seed_gateway(&router, "PatchDoomed", "a84041000181c203").await;

    let (status, created) = call(
        &router,
        Method::POST,
        "/multicast-groups",
        Some(json!({
            "Name": "PatchedGroup",
            "LoRaWAN": lorawan_naming(&[live_one.as_str()]),
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "expected 201 from the create, got {status} {created}"
    );
    let id = created["Id"].as_str().expect("an Id").to_string();

    // A patch naming gateways that resolve is accepted, so the refusals below are about
    // the gateway's absence and not about the member being rejected outright.
    let held = [live_one.as_str(), live_two.as_str()];
    let (status, patched) = call(
        &router,
        Method::PATCH,
        &format!("/multicast-groups/{id}"),
        Some(json!({ "LoRaWAN": lorawan_naming(&held) })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "a patch naming live gateways must be accepted, got {status} {patched}"
    );

    delete_gateway(&router, &doomed).await;

    // (case, the list the patch carries, the id the refusal must name)
    let rows: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "the deleted gateway alone",
            vec![doomed.as_str()],
            doomed.as_str(),
        ),
        (
            "the deleted gateway beside a live one",
            vec![live_one.as_str(), doomed.as_str()],
            doomed.as_str(),
        ),
        (
            "an id nothing ever minted",
            vec![UNMINTED_GATEWAY_ID],
            UNMINTED_GATEWAY_ID,
        ),
    ];

    for (case, list, named) in rows {
        let (status, refused) = call(
            &router,
            Method::PATCH,
            &format!("/multicast-groups/{id}"),
            Some(json!({ "LoRaWAN": lorawan_naming(&list) })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "case {case:?}: expected 404, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {refused}"
        );
        let expected = missing_gateway_message("UpdateMulticastGroup", named);
        assert_eq!(
            refused.get(MESSAGE_MEMBER).and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {refused}"
        );

        // The refused patch wrote nothing: the group keeps the gateways the accepted
        // patch gave it.
        let (status, fetched) = get_group(&router, &id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from the reader, got {status} {fetched}"
        );
        assert_eq!(
            fetched["LoRaWAN"]["ParticipatingGateways"]["GatewayList"],
            json!(held),
            "case {case:?}: a refused patch must leave the stored list alone, got {fetched}"
        );
    }
}
