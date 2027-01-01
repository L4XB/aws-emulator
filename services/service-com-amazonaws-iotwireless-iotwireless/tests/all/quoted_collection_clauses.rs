// SPDX-License-Identifier: CC0-1.0

//! What a constraint clause of this service quotes at a COLLECTION member, end to end over
//! HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded request: a
//! clause the QUOTING front door states at a collection member quotes the COLLECTION the
//! request carried, `Value '[<element>, …]' at '<member path>' failed to satisfy constraint:
//! <requirement>` — a string element as its own text, a floating-point element with a
//! fractional part, and a STRUCTURE element printed over every member the printing layer prints
//! it with — every member its shape declares, with an unset one as `null`, and for a shape whose
//! printed form carries a member the published model does not declare that layer's own list.
//! The framework's validating walk checks a collection's `@length` on
//! the member, before it descends into the elements, so the collection is read back off the
//! request; the envelope, the member path and the requirement stay the framework's.
//!
//! The rows differ along what the rule generalises over: the element TYPE (string, float,
//! structure), which of a structure element's members the request set, how many elements the
//! collection carries, the bound broken (a maximum and a minimum), where the collection sits (a
//! top-level member, one nested under a structure, one nested under a list ELEMENT) and the
//! front door that answered — the other door states no value for a collection either, which is
//! the one row that is not about quoting.
//!
//! The wire harness is the one every suite in this crate shares: `tests/all/*.rs` are modules
//! of ONE test target, so `call`, `error_code` and `router` come from there rather than being
//! copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// The member the quoting front door carries a refusal's text in.
const RENDERED_MEMBER: &str = "message";

/// The member the other front door reports it in, which the model declares.
const MODELLED_MEMBER: &str = "Message";

/// The error code both doors answer a constraint refusal with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `ParticipatingGatewaysMulticast$GatewayList`'s declared maximum.
/// Source: `smithy_query(query="shape", shape="ParticipatingGatewaysMulticast")` — `@length`
/// 0..20.
const GATEWAY_LIST_MAX: usize = 20;

/// `TagList`'s declared maximum, which every tagged create of this model carries.
/// Source: `smithy_query(query="shape", shape="TagList")` — `@length` 0..200.
const TAG_LIST_MAX: usize = 200;

/// `CellTowers$Lte`'s declared maximum.
/// Source: `smithy_query(query="shape", shape="CellTowers")` — `@length` 1..16.
const LTE_CELL_MAX: usize = 16;

/// `TdscdmaObj$TdscdmaNmr`'s declared maximum.
/// Source: `smithy_query(query="shape", shape="TdscdmaObj")` — `@length` 1..32.
const TDSCDMA_NMR_MAX: usize = 32;

/// `Gnss$AssistPosition`'s declared bounds, a list of `Coordinate` floats fixed at two
/// elements. Source: `smithy_query(query="shape", shape="Gnss")` — `@length` 2..2.
const ASSIST_POSITION_LEN: usize = 2;

/// A firmware image URI `FirmwareUpdateImage` accepts.
const FIRMWARE_IMAGE: &str = "s3://iotwireless-firmware/image.bin";

/// A firmware update role `FirmwareUpdateRole` accepts.
const FIRMWARE_ROLE: &str = "arn:aws:iam::000000000000:role/iotwireless-fuota";

/// A wireless gateway id in the form `WirelessGatewayId` publishes.
const GATEWAY_ID: &str = "b879a619-2a4e-4f80-adec-21be20df9c64";

/// AWS's envelope over the one clause of a refusal that broke one constraint.
fn envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause the QUOTING front door states: the collection, the member path, the requirement.
fn quoted(collection: &str, member_path: &str, requirement: &str) -> String {
    envelope(&format!(
        "Value '{collection}' at '{member_path}' failed to satisfy constraint: {requirement}"
    ))
}

/// The clause the other front door states for the same collection: no value at all.
fn withheld(member_path: &str, requirement: &str) -> String {
    envelope(&format!(
        "Value at '{member_path}' failed to satisfy constraint: {requirement}"
    ))
}

/// The requirement a collection longer than its maximum broke.
fn at_most_length(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The requirement a collection shorter than its minimum broke.
fn at_least_length(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// `elements` as a clause renders a collection.
fn rendered(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// The text of a refusal body under `member`, or `None` when the body carries no such member.
fn text_under(body: &Value, member: &str) -> Option<String> {
    body.get(member).and_then(Value::as_str).map(str::to_string)
}

/// `count` gateway ids, which is what a multicast group's participating-gateway list holds.
fn gateway_ids(count: usize) -> Vec<String> {
    (0..count).map(|_| GATEWAY_ID.to_string()).collect()
}

/// `count` tags, as the request writes them.
fn tag_bodies(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| json!({ "Key": format!("key-{index}"), "Value": format!("value-{index}") }))
        .collect()
}

/// The same tags as a clause prints them: every member `Tag` declares, in declaration order.
/// Source: `smithy_query(query="shape", shape="Tag")`.
fn printed_tags(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("Tag(key=key-{index}, value=value-{index})"))
        .collect()
}

/// One LTE cell the model's `LteObj` accepts, as the request writes it.
fn lte_cell() -> Value {
    json!({ "Mcc": 310, "Mnc": 410, "EutranCid": 100_000, "Tac": 1200 })
}

/// That same cell as a clause prints it: every member `LteObj` declares, in declaration order,
/// with one the request left unset as `null` and `NrCapable` at the default the model declares,
/// followed by the new-radio report member the printing layer's own request type carries and the
/// published shape does not, which therefore always prints unset.
/// Source: `smithy_query(query="shape", shape="LteObj")`.
const PRINTED_LTE_CELL: &str = "LteObj(mcc=310, mnc=410, eutranCid=100000, tac=1200, \
                                lteLocalId=null, lteTimingAdvance=null, rsrp=null, rsrq=null, \
                                nrCapable=false, lteNmr=null, nrNmr=null)";

/// The same cell with every optional member the request CAN set carried — the defaulted boolean
/// overridden included — so the printed form is asserted over what a request sets as well as over
/// what it leaves unset.
fn lte_cell_set() -> Value {
    json!({
        "Mcc": 311,
        "Mnc": 480,
        "EutranCid": 100_001,
        "Tac": 1201,
        "LteTimingAdvance": 7,
        "Rsrp": -90,
        "Rsrq": -10.5,
        "NrCapable": true,
    })
}

/// That cell as a clause prints it, over the same member list in the same order.
const PRINTED_LTE_CELL_SET: &str = "LteObj(mcc=311, mnc=480, eutranCid=100001, tac=1201, \
                                    lteLocalId=null, lteTimingAdvance=7, rsrp=-90, rsrq=-10.5, \
                                    nrCapable=true, lteNmr=null, nrNmr=null)";

/// One TD-SCDMA network measurement report the model's `TdscdmaNmrObj` accepts.
fn tdscdma_report() -> Value {
    json!({ "Uarfcn": 10, "CellParams": 20 })
}

/// That report as a clause prints it, over every member `TdscdmaNmrObj` declares.
/// Source: `smithy_query(query="shape", shape="TdscdmaNmrObj")`.
const PRINTED_TDSCDMA_REPORT: &str =
    "TdscdmaNmrObj(uarfcn=10, cellParams=20, utranCid=null, rscp=null, pathLoss=null)";

/// RULE: a clause the quoting front door states at a collection member quotes the collection
/// the request carried, whatever its elements are and whichever bound it broke.
#[tokio::test]
async fn a_quoted_clause_states_the_collection_the_request_carried() {
    let over_gateways = GATEWAY_LIST_MAX + 1;
    let over_lte = LTE_CELL_MAX + 1;
    let far_over_lte = LTE_CELL_MAX * 2;
    let over_reports = TDSCDMA_NMR_MAX + 1;
    let over_tags = TAG_LIST_MAX + 1;

    // (case, method, target, body, the expected message)
    let rows: Vec<(&str, Method, &str, Value, String)> = vec![
        (
            "a list of STRINGS past its maximum, nested two structures deep",
            Method::POST,
            "/multicast-groups",
            json!({
                "Name": "QuotedGroup",
                "LoRaWAN": {
                    "RfRegion": "US915",
                    "ParticipatingGateways": { "GatewayList": gateway_ids(over_gateways) },
                },
            }),
            quoted(
                &rendered(&gateway_ids(over_gateways)),
                "loRaWAN.participatingGateways.gatewayList",
                &at_most_length(GATEWAY_LIST_MAX),
            ),
        ),
        (
            "the same list on the UPDATE of that group, the sibling member under one rule",
            Method::PATCH,
            "/multicast-groups/absent-group",
            json!({
                "LoRaWAN": {
                    "ParticipatingGateways": { "GatewayList": gateway_ids(over_gateways) },
                },
            }),
            quoted(
                &rendered(&gateway_ids(over_gateways)),
                "loRaWAN.participatingGateways.gatewayList",
                &at_most_length(GATEWAY_LIST_MAX),
            ),
        ),
        (
            "a list of STRUCTURES past its maximum, the recorded cell-count bound",
            Method::POST,
            "/position-estimate",
            json!({ "CellTowers": { "Lte": vec![lte_cell(); over_lte] } }),
            quoted(
                &rendered(&vec![PRINTED_LTE_CELL.to_string(); over_lte]),
                "cellTowers.lte",
                &at_most_length(LTE_CELL_MAX),
            ),
        ),
        (
            "the same list with every settable member SET, printed over the same members",
            Method::POST,
            "/position-estimate",
            json!({ "CellTowers": { "Lte": vec![lte_cell_set(); over_lte] } }),
            quoted(
                &rendered(&vec![PRINTED_LTE_CELL_SET.to_string(); over_lte]),
                "cellTowers.lte",
                &at_most_length(LTE_CELL_MAX),
            ),
        ),
        (
            "a longer list of the two cells together, quoted unabridged",
            Method::POST,
            "/position-estimate",
            json!({
                "CellTowers": {
                    "Lte": (0..far_over_lte)
                        .map(|index| if index % 2 == 0 { lte_cell() } else { lte_cell_set() })
                        .collect::<Vec<Value>>(),
                },
            }),
            quoted(
                &rendered(
                    &(0..far_over_lte)
                        .map(|index| {
                            if index % 2 == 0 {
                                PRINTED_LTE_CELL.to_string()
                            } else {
                                PRINTED_LTE_CELL_SET.to_string()
                            }
                        })
                        .collect::<Vec<String>>(),
                ),
                "cellTowers.lte",
                &at_most_length(LTE_CELL_MAX),
            ),
        ),
        (
            "a list of structures nested under a list ELEMENT, past its own maximum",
            Method::POST,
            "/position-estimate",
            json!({
                "CellTowers": {
                    "Tdscdma": [{
                        "Mcc": 310,
                        "Mnc": 410,
                        "UtranCid": 100,
                        "TdscdmaNmr": vec![tdscdma_report(); over_reports],
                    }],
                },
            }),
            quoted(
                &rendered(&vec![PRINTED_TDSCDMA_REPORT.to_string(); over_reports]),
                "cellTowers.tdscdma.1.member.tdscdmaNmr",
                &at_most_length(TDSCDMA_NMR_MAX),
            ),
        ),
        (
            "a list of FLOATS past its maximum, written with a fractional part",
            Method::POST,
            "/position-estimate",
            json!({ "Gnss": { "Payload": "ab12", "AssistPosition": [10.0, 20.0, 30.0] } }),
            quoted(
                "[10.0, 20.0, 30.0]",
                "gnss.assistPosition",
                &at_most_length(ASSIST_POSITION_LEN),
            ),
        ),
        (
            "a list of floats BELOW its minimum, the other bound of one member",
            Method::POST,
            "/position-estimate",
            json!({ "Gnss": { "Payload": "ab12", "AssistPosition": [10.5] } }),
            quoted(
                "[10.5]",
                "gnss.assistPosition",
                &at_least_length(ASSIST_POSITION_LEN),
            ),
        ),
        (
            "a list of structures at a TOP-LEVEL member, past its maximum",
            Method::POST,
            "/fuota-tasks",
            json!({
                "Name": "QuotedTask",
                "FirmwareUpdateImage": FIRMWARE_IMAGE,
                "FirmwareUpdateRole": FIRMWARE_ROLE,
                "Tags": tag_bodies(over_tags),
            }),
            quoted(
                &rendered(&printed_tags(over_tags)),
                "tags",
                &at_most_length(TAG_LIST_MAX),
            ),
        ),
    ];

    for (case, method, target, body, expected) in rows {
        let router = router();
        let (status, answered) = call(&router, method, target, Some(body)).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {case:?}: expected 400, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the refusal code, got {answered}"
        );
        assert_eq!(
            text_under(&answered, RENDERED_MEMBER).as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the collection quoted, got {answered}"
        );
    }
}

/// RULE: the OTHER front door states no value for a collection either, so the two doors still
/// differ in the value half alone — the same collection member, refused on each.
#[tokio::test]
async fn the_other_front_door_states_no_collection() {
    let over_tags = TAG_LIST_MAX + 1;
    let router = router();

    let (status, answered) = call(
        &router,
        Method::POST,
        "/wireless-devices",
        Some(json!({
            "Type": "LoRaWAN",
            "DestinationName": "QuotedDestination",
            "Tags": tag_bodies(over_tags),
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "expected 400 from the wireless-device create, got {status} {answered}"
    );
    assert_eq!(
        error_code(&answered),
        VALIDATION_EXCEPTION,
        "expected the refusal code, got {answered}"
    );
    assert_eq!(
        text_under(&answered, MODELLED_MEMBER).as_deref(),
        Some(withheld("tags", &at_most_length(TAG_LIST_MAX)).as_str()),
        "expected the member and the requirement alone, got {answered}"
    );
    assert!(
        answered.get(RENDERED_MEMBER).is_none(),
        "the text must be carried under ONE member, got {answered}"
    );
}
