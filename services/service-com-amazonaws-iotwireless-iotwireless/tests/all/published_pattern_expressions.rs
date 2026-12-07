// SPDX-License-Identifier: CC0-1.0

//! Which EXPRESSION a `@pattern` refusal of this service quotes back, end to end over HTTP.
//!
//! The rule under test: the expression a `@pattern` clause quotes is the one the service
//! publishes for the member's SHAPE — the model's text for a shape it publishes as declared,
//! and that text without the whole-value `^`…`$` pair Smithy wraps an expression in for every
//! other shape — so one shape is quoted the same way whichever operation carried the value and
//! whichever of the two stacks fronting this service answered. Only the VALUE half of the
//! clause belongs to the stack.
//!
//! Every case drives the real `restJson1` wire path, so what is asserted is what an SDK client
//! sees. The harness (`router`, `call`, `error_code`) is the destination/device suite's, since
//! `tests/all/*.rs` are modules of one test target.
//!
//! The rows span the class the rule generalises over: the shape the expression belongs to, the
//! stack the operation is fronted by (the value quoted in the generic envelope's `message` for
//! the LoRaWAN transfer plane, withheld in the modelled `Message` elsewhere), the operation and
//! binding the value arrived in, and the form of the rejected value.

use http::{Method, StatusCode};
use serde_json::{json, Value};

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// The error code both stacks answer a constraint refusal with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member the stack that WITHHOLDS the rejected value carries its text in: the one every
/// error shape of this model declares (`smithy_query(query="shape",
/// shape="ValidationException")`).
const MODELLED_MEMBER: &str = "Message";

/// The member the stack that QUOTES the rejected value carries its text in: the framework's own.
const RENDERED_MEMBER: &str = "message";

/// `GatewayEui`'s expression as the model writes it, which is also the expression this service
/// publishes for the shape. Source: `smithy_query(query="shape", shape="GatewayEui")`.
const GATEWAY_EUI_PATTERN: &str =
    r"^(([0-9A-Fa-f]{2}-){7}|([0-9A-Fa-f]{2}:){7}|([0-9A-Fa-f]{2}\s){7}|([0-9A-Fa-f]{2}){7})([0-9A-Fa-f]{2})$";

/// The base64 expression `PayloadData` and `FileDescriptor` share, as the model writes it and as
/// this service publishes it. Source: `smithy_query(query="shape",
/// shape="PayloadData,FileDescriptor")`.
const BASE64_PATTERN: &str = "^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$";

/// `DestinationName`'s expression as the model writes it, which this service publishes without
/// the whole-value pair. Source: `smithy_query(query="shape", shape="DestinationName")`.
const DESTINATION_NAME_PATTERN: &str = "^[a-zA-Z0-9-_]+$";

/// `ClientRequestToken`'s expression as the model writes it, published the same way.
/// Source: `smithy_query(query="shape", shape="ClientRequestToken")`.
const CLIENT_REQUEST_TOKEN_PATTERN: &str = "^[a-zA-Z0-9-_]+$";

/// A `TransmitMode` inside the published `@range` 0..1, so a send is refused for the member
/// under test and nothing else. Source: `smithy_query(query="operation",
/// operation="SendDataToWirelessDevice")`.
const TRANSMIT_MODE: i64 = 0;

/// The whole sentence a refusal of one member states, with the rejected value withheld.
fn withheld(member_path: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {expression}"
    )
}

/// The same sentence with the rejected value quoted.
fn quoted(value: &str, member_path: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {expression}"
    )
}

/// One refused request: where it goes, what it carries, and the sentence it must be answered
/// with.
struct Row {
    case: &'static str,
    target: &'static str,
    body: Value,
    /// The member the answering stack carries the text in.
    member: &'static str,
    message: String,
}

/// The rows: one expression per shape, asserted over both stacks, several operations and
/// several forms of rejected value.
fn rows() -> Vec<Row> {
    vec![
        // `GatewayEui`, published as the model declares it. The forms differ along what the
        // expression rejects: a value of the wrong alphabet, too few hex pairs, too many,
        // mixed separators, a trailing separator and the empty string.
        Row {
            case: "a gateway EUI of the wrong alphabet",
            target: "/wireless-gateways",
            body: json!({ "Name": "PatternGateway", "LoRaWAN": { "GatewayEui": "not-an-eui" } }),
            member: MODELLED_MEMBER,
            message: withheld("loRaWAN.gatewayEui", GATEWAY_EUI_PATTERN),
        },
        Row {
            case: "a gateway EUI one hex pair short",
            target: "/wireless-gateways",
            body: json!({ "Name": "PatternGateway", "LoRaWAN": { "GatewayEui": "010203040506" } }),
            member: MODELLED_MEMBER,
            message: withheld("loRaWAN.gatewayEui", GATEWAY_EUI_PATTERN),
        },
        Row {
            case: "a gateway EUI one hex pair long",
            target: "/wireless-gateways",
            body: json!({
                "Name": "PatternGateway",
                "LoRaWAN": { "GatewayEui": "010203040506070809" },
            }),
            member: MODELLED_MEMBER,
            message: withheld("loRaWAN.gatewayEui", GATEWAY_EUI_PATTERN),
        },
        Row {
            case: "a gateway EUI mixing two separators the expression admits apart",
            target: "/wireless-gateways",
            body: json!({
                "Name": "PatternGateway",
                "LoRaWAN": { "GatewayEui": "01-02:03-04:05-06:07-08" },
            }),
            member: MODELLED_MEMBER,
            message: withheld("loRaWAN.gatewayEui", GATEWAY_EUI_PATTERN),
        },
        Row {
            case: "a gateway EUI with a trailing separator",
            target: "/wireless-gateways",
            body: json!({
                "Name": "PatternGateway",
                "LoRaWAN": { "GatewayEui": "01:02:03:04:05:06:07:08:" },
            }),
            member: MODELLED_MEMBER,
            message: withheld("loRaWAN.gatewayEui", GATEWAY_EUI_PATTERN),
        },
        Row {
            case: "an empty gateway EUI",
            target: "/wireless-gateways",
            body: json!({ "Name": "PatternGateway", "LoRaWAN": { "GatewayEui": "" } }),
            member: MODELLED_MEMBER,
            message: withheld("loRaWAN.gatewayEui", GATEWAY_EUI_PATTERN),
        },
        // The base64 expression, published as declared too — carried on BOTH stacks by the
        // same shape, which is where a per-stack rendering and a per-shape one differ.
        Row {
            case: "a device downlink payload outside the base64 expression, the withholding stack",
            target: "/wireless-devices/id-1/data",
            body: json!({ "TransmitMode": TRANSMIT_MODE, "PayloadData": "not base64!" }),
            member: MODELLED_MEMBER,
            message: withheld("payloadData", BASE64_PATTERN),
        },
        Row {
            case: "a multicast payload outside the same expression, the quoting stack",
            target: "/multicast-groups/id-1/data",
            body: json!({
                "PayloadData": "not base64!",
                "WirelessMetadata": { "LoRaWAN": { "FPort": 1 } },
            }),
            member: RENDERED_MEMBER,
            message: quoted("not base64!", "payloadData", BASE64_PATTERN),
        },
        Row {
            case: "a FUOTA descriptor outside the same expression, a third member of it",
            target: "/fuota-tasks",
            body: json!({
                "FirmwareUpdateImage": "s3://iotwireless-firmware/image.bin",
                "FirmwareUpdateRole": "arn:aws:iam::000000000000:role/iotwireless-fuota",
                "Descriptor": "pad=ding=",
            }),
            member: RENDERED_MEMBER,
            message: quoted("pad=ding=", "descriptor", BASE64_PATTERN),
        },
        // `DestinationName`, published WITHOUT the pair the model writes around it: the same
        // expression, stated the other way, on each of the two members that carry the shape.
        Row {
            case: "a destination name outside its expression",
            target: "/destinations",
            body: json!({
                "Name": "bad name!",
                "ExpressionType": "RuleName",
                "Expression": "iot-rule",
                "RoleArn": "arn:aws:iam::000000000000:role/iotwireless-destination",
            }),
            member: MODELLED_MEMBER,
            message: withheld("name", unanchored(DESTINATION_NAME_PATTERN)),
        },
        Row {
            case: "an import task destination name outside the same expression",
            target: "/wireless_device_import_task",
            body: json!({
                "DestinationName": "bad name!",
                "Sidewalk": { "DeviceCreationFile": "s3://iotwireless-import/devices.csv" },
            }),
            member: MODELLED_MEMBER,
            message: withheld("destinationName", unanchored(DESTINATION_NAME_PATTERN)),
        },
        // `ClientRequestToken`, the same published form on both stacks.
        Row {
            case: "a device profile idempotency token outside its expression",
            target: "/device-profiles",
            body: json!({ "Name": "PatternProfile", "ClientRequestToken": "bad token!" }),
            member: MODELLED_MEMBER,
            message: withheld("clientRequestToken", unanchored(CLIENT_REQUEST_TOKEN_PATTERN)),
        },
        Row {
            case: "a FUOTA task idempotency token outside the same expression",
            target: "/fuota-tasks",
            body: json!({
                "FirmwareUpdateImage": "s3://iotwireless-firmware/image.bin",
                "FirmwareUpdateRole": "arn:aws:iam::000000000000:role/iotwireless-fuota",
                "ClientRequestToken": "bad token!",
            }),
            member: RENDERED_MEMBER,
            message: quoted(
                "bad token!",
                "clientRequestToken",
                unanchored(CLIENT_REQUEST_TOKEN_PATTERN),
            ),
        },
    ]
}

/// The model's text without the whole-value `^`…`$` pair, which is what the service publishes
/// for a shape it does not publish as declared. Written here so a row states the MODEL's
/// expression and the suite derives the published form from it rather than restating it.
fn unanchored(pattern: &str) -> &str {
    pattern
        .strip_prefix('^')
        .and_then(|body| body.strip_suffix('$'))
        .unwrap_or(pattern)
}

/// RULE: a `@pattern` clause quotes the expression the service publishes for the member's
/// shape, in the envelope of the stack that answered.
#[tokio::test]
async fn a_pattern_clause_quotes_the_published_expression_of_the_shape() {
    for row in rows() {
        let router = router();
        let (status, answered) =
            call(&router, Method::POST, row.target, Some(row.body.clone())).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {:?}: expected 400, got {status} {answered}",
            row.case
        );
        assert_eq!(
            error_code(&answered),
            VALIDATION_EXCEPTION,
            "case {:?}: expected the refusal code, got {answered}",
            row.case
        );
        assert_eq!(
            answered.get(row.member).and_then(Value::as_str),
            Some(row.message.as_str()),
            "case {:?}: expected the text under {:?}, got {answered}",
            row.case,
            row.member
        );
    }
}

/// RULE: the quoting is the only thing the published expression decides — the CHECK is the
/// model's pattern as written, so every value the pattern admits as a WHOLE is still accepted
/// and every value it admits only as a substring is still refused, whichever way the expression
/// is quoted back.
#[tokio::test]
async fn the_published_expression_does_not_move_what_the_check_admits() {
    let router = router();

    // Every separator form `GatewayEui`'s expression admits, including mixed hex case.
    for (index, admitted) in [
        "0102030405060708",
        "01:02:03:04:05:06:07:08",
        "01-02-03-04-05-06-07-aB",
        "AA BB CC DD EE FF 00 11",
    ]
    .into_iter()
    .enumerate()
    {
        let (status, answered) = call(
            &router,
            Method::POST,
            "/wireless-gateways",
            Some(json!({
                "Name": format!("AdmittedGateway{index}"),
                "LoRaWAN": { "GatewayEui": admitted },
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {admitted:?}: a value the expression admits as a whole must be created, got \
             {status} {answered}"
        );
    }

    // A value the expression matches only as a SUBSTRING is refused, which is what the
    // whole-value pair the quoted expression carries states.
    for surrounded in ["x0102030405060708", "0102030405060708x", " 0102030405060708 "] {
        let (status, answered) = call(
            &router,
            Method::POST,
            "/wireless-gateways",
            Some(json!({
                "Name": "SurroundedGateway",
                "LoRaWAN": { "GatewayEui": surrounded },
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {surrounded:?}: a value the expression matches only inside must be refused, \
             got {status} {answered}"
        );
        assert_eq!(
            answered.get(MODELLED_MEMBER).and_then(Value::as_str),
            Some(withheld("loRaWAN.gatewayEui", GATEWAY_EUI_PATTERN).as_str()),
            "case {surrounded:?}: expected the published expression quoted back, got {answered}"
        );
    }
}
