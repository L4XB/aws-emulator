// SPDX-License-Identifier: CC0-1.0

//! The ONE judgement that turns a value an `AttachPoint` member cannot carry into a
//! refusal, driven over the wire through the shared `crate::emulator` harness.
//!
//! RULE: the value an `AttachPoint` carries is held to its own member's modelled
//! `@length`/`@pattern` by ONE judgement, whose verdict every part of the attach-point
//! judgement reports the same way — HTTP 400 with the modelled
//! `InterconnectValidationException`, worded by the sentence this crate owns for a value
//! that is not an identifier of that member's kind — while a value those constraints
//! admit passes that judgement and is then RESOLVED as the resource it names, by the
//! store for the `arn` member and by the account's gateways for the
//! `directConnectGateway` one.
//!
//! Both parts of that judgement are reached by ONE request: the store half runs under
//! the store's lock and the gateway half off it, so the two operations driven here —
//! `CreateConnection`, which allocates a connection's first attach point, and
//! `AcceptConnectionProposal`, which associates one — each drive both, and neither may
//! refuse what the other accepts or word a refusal its own way.
//!
//! The rows differ along what the rule generalises over: the member the value arrived in,
//! the WAY the value leaves that member's constraints (its length past each published
//! bound, its field structure, its alphabet, the resource id it ends in), the operation
//! that carried the union, and the Region the request is signed for.

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::{
    attach_point_not_valid_message, not_a_connection_arn_message,
    not_a_gateway_identifier_message,
};

use crate::emulator::{
    available_bandwidths, code, creatable_environments, message, remote_account_for, text,
    Emulator, SIGNING_NAME,
};

/// The two Regions the rows sign their requests for, so the rule is checked across the
/// Region the request addresses as well as across the value.
const REGIONS: [&str; 2] = ["us-east-1", "eu-west-1"];

/// The account every ARN this emulator mints carries.
const ACCOUNT_ID: &str = engine::EMULATOR_ACCOUNT_ID;

/// The `@length` the model gives `AttachPoint$arn`
/// (`smithy_query(query="shape",shape="AttachPoint")`: `@length(59, 150)`).
const ARN_LENGTH: (usize, usize) = (59, 150);

/// The `@length` the model gives `AttachPoint$directConnectGateway` — one value, because
/// that member is modelled `@length(36, 36)`
/// (`smithy_query(query="shape",shape="AttachPoint")`).
const GATEWAY_LENGTH: usize = 36;

/// A gateway id of the modelled length spelled the way the member's pattern spells one,
/// which the account does not hold: well-formed, and naming nothing.
const WELL_FORMED_GATEWAY: &str = "4c1d2e3f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";

/// The error the service answers input it cannot accept with.
const VALIDATION_CODE: &str = "InterconnectValidationException";

/// The error the service answers an identifier that names no attach point with.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// A connection ARN spelled the way `AttachPoint$arn`'s pattern spells one.
fn connection_arn(region: &str, account: &str, id: &str) -> String {
    format!("arn:aws:{SIGNING_NAME}:{region}:{account}:connection/{id}")
}

/// An otherwise well-formed connection ARN of exactly `length` characters: every field
/// but the Region is fixed and the pattern lets the Region field be any run of non-colon
/// characters, so the length a row wants is reached by padding that field alone.
fn arn_of_length(length: usize, id: &str) -> String {
    let fixed = connection_arn("", ACCOUNT_ID, id).chars().count();
    connection_arn(&"r".repeat(length.saturating_sub(fixed)), ACCOUNT_ID, id)
}

/// A hyphenated gateway id of `length` characters: the modelled spelling with its last
/// group shortened or lengthened, so only the LENGTH differs from a well-formed one.
fn gateway_of_length(length: usize) -> String {
    let head = "00000000-0000-4000-8000-";
    format!("{head}{}", "0".repeat(length.saturating_sub(head.len())))
}

/// The identifier an `attachPoint` carries, whichever member carries it.
fn identifier_of(attach_point: &Value) -> String {
    attach_point
        .as_object()
        .and_then(|members| members.values().next())
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// How the service words the refusal of a value its member cannot carry: the sentence
/// this crate owns for a value that is not an identifier of that member's kind.
fn expected_message(attach_point: &Value) -> String {
    let identifier = identifier_of(attach_point);
    if attach_point.get("arn").is_some() {
        not_a_connection_arn_message(&identifier)
    } else {
        not_a_gateway_identifier_message(&identifier)
    }
}

/// `(what makes the value impossible for its member, the attachPoint to send)`: each row
/// leaves its member's own `@length` or `@pattern` in a different way, over both members.
fn impossible_values() -> Vec<(&'static str, Value)> {
    let well_formed_id = "mcc-0a1b2c3d";
    let well_formed = connection_arn(REGIONS[0], ACCOUNT_ID, well_formed_id);
    vec![
        (
            "an arn that is not an ARN at all",
            json!({ "arn": "attach-point" }),
        ),
        (
            "an arn of another service's resource",
            json!({ "arn": well_formed.replace(SIGNING_NAME, "directconnect") }),
        ),
        (
            "an arn whose account field is not twelve digits",
            json!({ "arn": connection_arn(REGIONS[0], "1234567890", well_formed_id) }),
        ),
        (
            "an arn whose id prefix is neither the pattern allows",
            json!({ "arn": connection_arn(REGIONS[0], ACCOUNT_ID, "zcc-0a1b2c3d") }),
        ),
        (
            "an arn one character below the modelled length floor",
            json!({ "arn": arn_of_length(ARN_LENGTH.0 - 1, well_formed_id) }),
        ),
        (
            "an arn one character past the modelled length ceiling",
            json!({ "arn": arn_of_length(ARN_LENGTH.1 + 1, well_formed_id) }),
        ),
        (
            "a gateway id that is not a UUID at all",
            json!({ "directConnectGateway": "gateway" }),
        ),
        (
            "a gateway id with a character outside the hex alphabet",
            json!({ "directConnectGateway": "0000000z-0000-4000-8000-000000000000" }),
        ),
        (
            "a gateway id with its hyphens stripped",
            json!({ "directConnectGateway": WELL_FORMED_GATEWAY.replace('-', "") }),
        ),
        (
            "a gateway id one character short of the modelled length",
            json!({ "directConnectGateway": gateway_of_length(GATEWAY_LENGTH - 1) }),
        ),
        (
            "a gateway id one character past the modelled length",
            json!({ "directConnectGateway": gateway_of_length(GATEWAY_LENGTH + 1) }),
        ),
    ]
}

/// `(what the value is, the attachPoint to send)`: values every one of their member's
/// constraints ADMITS that still name no attach point of the account — one per member,
/// at a published length bound and in the member's full alphabet.
fn well_formed_values_naming_nothing() -> Vec<(&'static str, Value)> {
    vec![
        (
            "an arn at the modelled length floor",
            json!({ "arn": arn_of_length(ARN_LENGTH.0, "mcc-0a1b2c3d") }),
        ),
        (
            "an arn at the modelled length ceiling",
            json!({ "arn": arn_of_length(ARN_LENGTH.1, "lmcc-9z8y7x6w") }),
        ),
        (
            "a gateway id the account does not hold",
            json!({ "directConnectGateway": WELL_FORMED_GATEWAY }),
        ),
        (
            "an upper-cased gateway id the account does not hold",
            json!({ "directConnectGateway": WELL_FORMED_GATEWAY.to_ascii_uppercase() }),
        ),
    ]
}

/// `CreateConnection`, as a `(status, body)` pair so a refusal is readable.
async fn create(
    emulator: &Emulator,
    region: &str,
    environment: &Value,
    bandwidth: &str,
    attach_point: &Value,
) -> (u16, Value) {
    let mut request = Map::new();
    request.insert(
        "environmentId".to_string(),
        json!(text(environment, "environmentId")),
    );
    request.insert("bandwidth".to_string(), json!(bandwidth));
    request.insert("attachPoint".to_string(), attach_point.clone());
    if let Some(remote_account) = remote_account_for(environment) {
        request.insert("remoteAccount".to_string(), remote_account);
    }
    emulator
        .ic_in(region, "CreateConnection", Value::Object(request))
        .await
}

/// `AcceptConnectionProposal`, as a `(status, body)` pair.
async fn accept(
    emulator: &Emulator,
    region: &str,
    activation_key: &str,
    attach_point: &Value,
) -> (u16, Value) {
    emulator
        .ic_in(
            region,
            "AcceptConnectionProposal",
            json!({ "activationKey": activation_key, "attachPoint": attach_point }),
        )
        .await
}

/// A proposal awaiting acceptance on a gateway the account holds — the record the
/// acceptances below are made against.
async fn proposal(
    emulator: &Emulator,
    region: &str,
    environment: &Value,
    bandwidth: &str,
    gateway: &str,
) -> Value {
    let (status, body) = create(
        emulator,
        region,
        environment,
        bandwidth,
        &json!({ "directConnectGateway": gateway }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup {region:?}: expected a proposal on the held gateway {gateway:?}, got {status} with {body:?}"
    );
    body["connection"].clone()
}

/// The first placement `region`'s endpoint offers: the Environment record a create needs
/// (it says what identifying information the create is asked for) and a bandwidth it
/// offers, read from the live catalog rather than from a copy of it.
async fn placement(emulator: &Emulator, region: &str) -> (Value, String) {
    let catalog = emulator.environments_in(region).await;
    let creatable = creatable_environments(&catalog);
    assert!(
        !creatable.is_empty(),
        "case {region:?}: expected the catalog to offer an environment that takes connections, got {} entries",
        catalog.len()
    );
    let environment = creatable[0].clone();
    let bandwidths = available_bandwidths(&environment);
    assert!(
        !bandwidths.is_empty(),
        "case {region:?}: expected a creatable environment to offer a bandwidth, got {bandwidths:?}"
    );
    (environment, bandwidths[0].clone())
}

/// RULE: a value an `AttachPoint` member cannot carry is refused by the one judgement
/// both halves of the attach-point judgement share, so both operations that carry the
/// union answer it with HTTP 400, the modelled validation error and the same sentence —
/// and a value those same constraints admit is not refused by that judgement at all but
/// RESOLVED, reaching the absent-resource refusal that names the value and the
/// Environment, or being accepted when the account does hold it.
#[tokio::test]
async fn one_judgement_refuses_an_impossible_attach_point_value_for_every_writer() {
    let emulator = Emulator::new();
    // A gateway the account holds ready, so what the rows refuse is the value and not an
    // account holding no attach point at all.
    let held = emulator.attach_point().await;

    for region in REGIONS {
        let (environment, bandwidth) = placement(&emulator, region).await;
        let environment_id = text(&environment, "environmentId");
        // ONE proposal per Region: every acceptance below is refused, so none of them
        // consumes it.
        let awaiting = proposal(&emulator, region, &environment, &bandwidth, &held).await;
        let activation_key = text(&awaiting, "activationKey");

        for (shape, attach_point) in impossible_values() {
            let case = format!("{region} / {environment_id} / {bandwidth} / {shape}");
            let (created_status, created_body) =
                create(&emulator, region, &environment, &bandwidth, &attach_point).await;
            let (accepted_status, accepted_body) =
                accept(&emulator, region, &activation_key, &attach_point).await;

            for (operation, status, body) in [
                ("CreateConnection", created_status, &created_body),
                ("AcceptConnectionProposal", accepted_status, &accepted_body),
            ] {
                assert_eq!(
                    status, 400,
                    "case {case:?} / {operation}: expected HTTP 400 for a value the member cannot carry, got {status} with {body:?}"
                );
                assert!(
                    code(body).contains(VALIDATION_CODE),
                    "case {case:?} / {operation}: expected {VALIDATION_CODE}, got {:?} with {body:?}",
                    code(body)
                );
                assert_eq!(
                    message(body),
                    expected_message(&attach_point),
                    "case {case:?} / {operation}: expected the one invalid-value wording, got {:?}",
                    message(body)
                );
            }
        }

        // The same constraints, admitted: the value is resolved rather than refused as
        // input, so it reaches the absent-resource refusal naming it and the Environment.
        for (shape, attach_point) in well_formed_values_naming_nothing() {
            let case = format!("{region} / {environment_id} / {bandwidth} / {shape}");
            let (created_status, created_body) =
                create(&emulator, region, &environment, &bandwidth, &attach_point).await;
            let (accepted_status, accepted_body) =
                accept(&emulator, region, &activation_key, &attach_point).await;

            for (operation, status, body) in [
                ("CreateConnection", created_status, &created_body),
                ("AcceptConnectionProposal", accepted_status, &accepted_body),
            ] {
                assert!(
                    code(body).contains(NOT_FOUND_CODE),
                    "case {case:?} / {operation}: expected {NOT_FOUND_CODE} for a well-formed value naming nothing, got {:?} with {body:?}",
                    code(body)
                );
                assert_eq!(
                    message(body),
                    attach_point_not_valid_message(&identifier_of(&attach_point), &environment_id),
                    "case {case:?} / {operation}: expected the not-an-attach-point wording, got {:?}",
                    message(body)
                );
                assert_eq!(
                    status, 400,
                    "case {case:?} / {operation}: expected the client-fault status, got {status} with {body:?}"
                );
            }
        }

        // Positive control: the attach point the account DOES hold is accepted by both
        // writers, so the refusals above are about the values and not about the rule.
        let valid = json!({ "directConnectGateway": held });
        let (status, body) = create(&emulator, region, &environment, &bandwidth, &valid).await;
        assert_eq!(
            status, 200,
            "case {region:?} / CreateConnection: expected the held attach point to be accepted, got {status} with {body:?}"
        );
        let fresh = proposal(&emulator, region, &environment, &bandwidth, &held).await;
        let (status, body) = accept(
            &emulator,
            region,
            &text(&fresh, "activationKey"),
            &valid,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {region:?} / AcceptConnectionProposal: expected the held attach point to be accepted, got {status} with {body:?}"
        );
        assert_eq!(
            body["connection"]["attachPoint"], valid,
            "case {region:?}: expected the accepted connection to carry the attach point selected, got {:?}",
            body["connection"]["attachPoint"]
        );

        // Neither refusal wrote anything: the proposal still awaits acceptance on the
        // attach point it was created on.
        let stored = emulator
            .ic_ok_in(
                region,
                "GetConnection",
                json!({ "identifier": text(&awaiting, "id") }),
            )
            .await;
        assert_eq!(
            stored["connection"]["attachPoint"], awaiting["attachPoint"],
            "case {region:?}: expected the refused requests to leave the proposal's attach point alone, got {:?}",
            stored["connection"]["attachPoint"]
        );
    }
}
