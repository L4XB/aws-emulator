// SPDX-License-Identifier: CC0-1.0

//! WHICH conflict sentence a refused create carries, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of creates rather than one recorded
//! request:
//!
//! * which precondition FAILED is what decides the 409's sentence: a create whose
//!   caller-supplied key is already held by a live resource is refused with this service's
//!   already-exists sentence naming the resource type and the identifier THE REQUEST
//!   carried, whatever `ClientRequestToken` the request came with — so a retry that
//!   changes a non-key member and keeps its token is told the name is taken, not that its
//!   token is;
//! * the documented `@idempotencyToken` replay still wins over that precondition: the same
//!   token with the SAME parameters returns the first call's answer rather than colliding
//!   with the resource it itself created;
//! * a token spent on DIFFERENT parameters, where nothing else about the request is
//!   refused, carries the refusing create's own FIXED token-conflict sentence, with no part
//!   of the request in it — the caller's token above all.
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are
//! modules of ONE test target, so `call`, `error_code` and `router` are shared from there
//! rather than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iotwireless_iotwireless::state::{
    DESTINATION_RESOURCE_TYPE, NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE,
    WIRELESS_GATEWAY_RESOURCE_TYPE,
};

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// The member every error shape of this model declares its text in.
/// Source: `smithy_query(query="shape", shape="ConflictException")`.
const MESSAGE_MEMBER: &str = "Message";

/// An IAM role ARN for a destination's `RoleArn`, whose published length is 20..2048.
/// Source: `smithy_query(query="operation", operation="CreateDestination")`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/iotwireless-destination";

/// The sentence this service refuses an already-held identifier with: fixed text, then the
/// resource type, then the identifier the request carried.
fn already_exists_message(resource_type: &str, resource_id: &str) -> String {
    format!(
        "Cannot complete the step because resource already exists, with resource type \
         {resource_type}, resource Id {resource_id}"
    )
}

/// The sentence a create refuses a `ClientRequestToken` spent on DIFFERENT parameters
/// with: fixed text around the record the create would have written, and nothing else.
///
/// RECORDED for `CreateWirelessGatewayTaskDefinition`, whose record is `Task Definition`.
fn token_conflict_message(record: &str) -> String {
    format!(
        "Failed to Create {record} due to conflicting record with the same client request \
         token"
    )
}

/// The `Update` payload `CreateWirelessGatewayTaskDefinition` requires.
fn task_definition_update() -> Value {
    json!({
        "UpdateDataSource": "s3://gateway-firmware/station-5.1.bin",
        "UpdateDataRole": "arn:aws:iam::000000000000:role/iotwireless-update",
        "LoRaWAN": {
            "CurrentVersion": { "PackageVersion": "1.0.0", "Model": "SX1301", "Station": "2.0.5" },
            "UpdateVersion": { "PackageVersion": "1.0.1", "Model": "SX1301", "Station": "2.0.6" },
        },
    })
}

/// A create whose token-conflict refusal is driven here: the first request, and a second
/// one that collides with NOTHING the first claimed, so only the spent token is left to
/// refuse it for.
struct TokenCase {
    case: &'static str,
    /// The record this create's own token-conflict sentence names.
    record: &'static str,
    collection: &'static str,
    first: Value,
    distinct: Value,
}

/// One row per create this service gives an `@idempotencyToken`, each with its own record
/// noun and its own way of differing from the first request (a name, an identifier, a whole
/// nested block).
fn token_cases() -> Vec<TokenCase> {
    vec![
        TokenCase {
            case: "a wireless gateway task definition",
            record: "Task Definition",
            collection: "/wireless-gateway-task-definitions",
            first: json!({
                "AutoCreateTasks": false,
                "Name": "rollout-a",
                "Update": task_definition_update(),
            }),
            distinct: json!({
                "AutoCreateTasks": false,
                "Name": "rollout-b",
                "Update": task_definition_update(),
            }),
        },
        TokenCase {
            case: "a destination",
            record: "Destination",
            collection: "/destinations",
            first: json!({
                "Name": "TokenConflictDestA",
                "ExpressionType": "RuleName",
                "Expression": "iot-rule-a",
                "RoleArn": ROLE_ARN,
            }),
            distinct: json!({
                "Name": "TokenConflictDestB",
                "ExpressionType": "MqttTopic",
                "Expression": "uplinks/b",
                "RoleArn": ROLE_ARN,
            }),
        },
        TokenCase {
            case: "a network analyzer configuration",
            record: "Network Analyzer Configuration",
            collection: "/network-analyzer-configurations",
            first: json!({ "Name": "TokenConflictNacA", "Description": "first" }),
            distinct: json!({ "Name": "TokenConflictNacB", "Description": "first" }),
        },
        TokenCase {
            case: "a wireless gateway",
            record: "Wireless Gateway",
            collection: "/wireless-gateways",
            first: json!({
                "Name": "TokenConflictGwA",
                "LoRaWAN": { "GatewayEui": "a84041000181be01", "RfRegion": "US915" },
            }),
            distinct: json!({
                "Name": "TokenConflictGwB",
                "LoRaWAN": { "GatewayEui": "a84041000181be02", "RfRegion": "EU868" },
            }),
        },
        TokenCase {
            case: "a device profile",
            record: "Device Profile",
            collection: "/device-profiles",
            first: json!({ "Name": "TokenConflictProfileA", "LoRaWAN": { "MacVersion": "1.0.3" } }),
            distinct: json!({
                "Name": "TokenConflictProfileB",
                "LoRaWAN": { "MacVersion": "1.0.3" },
            }),
        },
        TokenCase {
            case: "a service profile",
            record: "Service Profile",
            collection: "/service-profiles",
            first: json!({
                "Name": "TokenConflictServiceA",
                "LoRaWAN": { "AddGwMetadata": true },
            }),
            distinct: json!({
                "Name": "TokenConflictServiceB",
                "LoRaWAN": { "AddGwMetadata": false },
            }),
        },
        TokenCase {
            case: "a multicast group",
            record: "Multicast Group",
            collection: "/multicast-groups",
            first: json!({
                "Name": "TokenConflictGroupA",
                "LoRaWAN": { "RfRegion": "US915", "DlClass": "ClassC" },
            }),
            distinct: json!({
                "Name": "TokenConflictGroupB",
                "LoRaWAN": { "RfRegion": "EU868", "DlClass": "ClassB" },
            }),
        },
        TokenCase {
            case: "a wireless device",
            record: "Wireless Device",
            collection: "/wireless-devices",
            first: json!({
                "Type": "LoRaWAN",
                "Name": "token-conflict-device-a",
                "DestinationName": "TokenConflictDeviceDest",
            }),
            distinct: json!({
                "Type": "LoRaWAN",
                "Name": "token-conflict-device-b",
                "Description": "a different device altogether",
                "DestinationName": "TokenConflictDeviceDest",
            }),
        },
    ]
}

/// RULE: a `ClientRequestToken` spent on DIFFERENT parameters, where nothing else about the
/// request is refused, is a 409 carrying the refusing create's own fixed token-conflict
/// sentence — and never the token the caller chose.
#[tokio::test]
async fn a_token_spent_on_other_parameters_carries_this_creates_own_sentence() {
    let router = router();
    // The one reference a device create resolves, so the device row's second request is
    // refused for its token rather than for a destination that is not there.
    seed_destination(&router, "TokenConflictDeviceDest").await;

    for case in token_cases() {
        let token = format!("token-{}", case.case.replace(' ', "-"));
        let first = with_token(&case.first, &token);

        let (status, created) = call(&router, Method::POST, case.collection, Some(first.clone())).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {:?}: expected 201 from the first create, got {status} {created}",
            case.case
        );

        // The documented replay: the SAME token with the SAME parameters is the first
        // call's answer again, not a conflict with the resource it created.
        let (status, replay) = call(&router, Method::POST, case.collection, Some(first)).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {:?}: expected 201 from an identical replay, got {status} {replay}",
            case.case
        );
        assert_eq!(
            replay, created,
            "case {:?}: an identical replay must return the first answer {created}, got \
             {replay}",
            case.case
        );

        let (status, refused) = call(
            &router,
            Method::POST,
            case.collection,
            Some(with_token(&case.distinct, &token)),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CONFLICT,
            "case {:?}: expected 409 for a token spent on other parameters, got {status} \
             {refused}",
            case.case
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {:?}: expected ConflictException, got {refused}",
            case.case
        );
        let expected = token_conflict_message(case.record);
        assert_eq!(
            refused.get(MESSAGE_MEMBER).and_then(Value::as_str),
            Some(expected.as_str()),
            "case {:?}: expected {expected:?}, got {refused}",
            case.case
        );
        assert!(
            !refused.to_string().contains(&token),
            "case {:?}: the caller's token must stay out of the refusal, got {refused}",
            case.case
        );
        assert!(
            refused.get("Id").is_none() && refused.get("Arn").is_none(),
            "case {:?}: a refused create must mint nothing, got {refused}",
            case.case
        );
    }
}

/// A create whose caller-supplied key a live resource already holds, reached with the
/// token that created that resource and ONE non-key member changed.
struct CollisionCase {
    case: &'static str,
    /// The resource type the already-exists refusal names.
    resource_type: &'static str,
    /// The identifier the refusal must name: the one THIS request carries.
    resource_id: &'static str,
    collection: &'static str,
    first: Value,
    /// `first` with one member that is NOT the key changed.
    changed: Value,
    /// Where the holder reads back, and the member that must still carry its first value.
    read_uri: &'static str,
    read_member: &'static str,
    read_value: Value,
}

/// One row per create this service keys by an identifier the CALLER supplies: a name, and
/// a hardware identifier carried inside a nested block.
fn collision_cases() -> Vec<CollisionCase> {
    vec![
        CollisionCase {
            case: "a destination name, with the description changed",
            resource_type: DESTINATION_RESOURCE_TYPE,
            resource_id: "PrecedenceDest",
            collection: "/destinations",
            first: json!({
                "Name": "PrecedenceDest",
                "ExpressionType": "MqttTopic",
                "Expression": "uplinks/first",
                "Description": "uplinks for the first request",
                "RoleArn": ROLE_ARN,
            }),
            changed: json!({
                "Name": "PrecedenceDest",
                "ExpressionType": "MqttTopic",
                "Expression": "uplinks/first",
                "Description": "uplinks for a changed request",
                "RoleArn": ROLE_ARN,
            }),
            read_uri: "/destinations/PrecedenceDest",
            read_member: "Description",
            read_value: json!("uplinks for the first request"),
        },
        CollisionCase {
            case: "a network analyzer configuration name, with the description changed",
            resource_type: NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE,
            resource_id: "PrecedenceNac",
            collection: "/network-analyzer-configurations",
            first: json!({ "Name": "PrecedenceNac", "Description": "first" }),
            changed: json!({ "Name": "PrecedenceNac", "Description": "changed" }),
            read_uri: "/network-analyzer-configurations/PrecedenceNac",
            read_member: "Description",
            read_value: json!("first"),
        },
        CollisionCase {
            case: "a gateway EUI, with the gateway name changed",
            resource_type: WIRELESS_GATEWAY_RESOURCE_TYPE,
            resource_id: "a84041000181bf07",
            collection: "/wireless-gateways",
            first: json!({
                "Name": "PrecedenceGateway",
                "LoRaWAN": { "GatewayEui": "a84041000181bf07", "RfRegion": "US915" },
            }),
            changed: json!({
                "Name": "PrecedenceGatewayRenamed",
                "LoRaWAN": { "GatewayEui": "a84041000181bf07", "RfRegion": "US915" },
            }),
            read_uri: "/wireless-gateways/a84041000181bf07?identifierType=GatewayEui",
            read_member: "Name",
            read_value: json!("PrecedenceGateway"),
        },
    ]
}

/// RULE: the already-exists precondition is settled before the idempotency ledger's
/// differing-parameters refusal, so a request naming a key a live resource holds is refused
/// for THAT key — with the identifier it itself carried — whatever token it came with; the
/// holder is untouched and the original request still replays.
#[tokio::test]
async fn a_held_identifier_is_refused_for_the_identifier_not_for_the_token() {
    let router = router();

    for case in collision_cases() {
        let token = format!("precedence-{}", case.resource_id);
        let first = with_token(&case.first, &token);

        let (status, created) = call(&router, Method::POST, case.collection, Some(first.clone())).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {:?}: expected 201 from the first create, got {status} {created}",
            case.case
        );

        let (status, refused) = call(
            &router,
            Method::POST,
            case.collection,
            Some(with_token(&case.changed, &token)),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CONFLICT,
            "case {:?}: expected 409, got {status} {refused}",
            case.case
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {:?}: expected ConflictException, got {refused}",
            case.case
        );
        let expected = already_exists_message(case.resource_type, case.resource_id);
        assert_eq!(
            refused.get(MESSAGE_MEMBER).and_then(Value::as_str),
            Some(expected.as_str()),
            "case {:?}: expected {expected:?}, got {refused}",
            case.case
        );
        assert_eq!(
            refused.get("ResourceType").and_then(Value::as_str),
            Some(case.resource_type),
            "case {:?}: expected ResourceType {:?}, got {refused}",
            case.case,
            case.resource_type
        );
        assert_eq!(
            refused.get("ResourceId").and_then(Value::as_str),
            Some(case.resource_id),
            "case {:?}: expected the request's own identifier in ResourceId, got {refused}",
            case.case
        );
        assert!(
            !refused.to_string().contains(&token),
            "case {:?}: the caller's token must stay out of the refusal, got {refused}",
            case.case
        );

        // The refused request changed nothing: the holder still reads back as created.
        let (status, held) = call(&router, Method::GET, case.read_uri, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {:?}: the holder must still resolve, got {status} {held}",
            case.case
        );
        assert_eq!(
            held.get(case.read_member),
            Some(&case.read_value),
            "case {:?}: expected {} = {}, got {held}",
            case.case,
            case.read_member,
            case.read_value
        );

        // And the ORIGINAL request, token and all, still replays to the first answer.
        let (status, replay) = call(&router, Method::POST, case.collection, Some(first)).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {:?}: the original request must still replay, got {status} {replay}",
            case.case
        );
        assert_eq!(
            replay, created,
            "case {:?}: the replay must return the first answer {created}, got {replay}",
            case.case
        );
    }
}

/// `body` with `ClientRequestToken` set to `token`.
fn with_token(body: &Value, token: &str) -> Value {
    let mut body = body.clone();
    body.as_object_mut()
        .expect("an object body")
        .insert("ClientRequestToken".to_string(), json!(token));
    body
}

/// A destination a device create can reference.
async fn seed_destination(router: &MultiServiceRouter, name: &str) {
    let (status, created) = call(
        router,
        Method::POST,
        "/destinations",
        Some(json!({
            "Name": name,
            "ExpressionType": "RuleName",
            "Expression": "iot-rule",
            "RoleArn": ROLE_ARN,
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding destination {name:?}: got {status} {created}"
    );
}
