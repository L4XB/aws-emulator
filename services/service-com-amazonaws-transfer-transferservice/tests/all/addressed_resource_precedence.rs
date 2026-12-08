// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a refusal names when the request addresses one the service does not hold.
//!
//! RULE under test: an operation addressed at a resource of this service resolves THAT
//! resource against this service's own state before it resolves any OTHER resource the
//! request references — the log group a structured logging destination names, the API an
//! `API_GATEWAY` identity provider's invocation role has to be able to invoke, the profiles
//! an agreement combines — so an identifier the store does not hold is refused as the
//! resource that is MISSING (`ResourceNotFoundException`, carrying the `Message` fixed for
//! that kind of resource, the identifier the request sent in `Resource` and the kind in
//! `ResourceType`, all three of which the model requires) rather than for a reference the
//! service would never have needed to look up. A reference the request makes is still
//! resolved, and still refused, once the addressed resource is there.
//!
//! The rows differ along what the rule generalises over: which other resource the request
//! references (a log group, an API-invoking role, a profile), how many it references at once,
//! the member that carries the reference, the identifier the request addresses (two values no
//! create minted), the operation (`UpdateServer`, `UpdateAgreement`), and the kind of resource
//! addressed (a server, an agreement).
//!
//! CloudWatch Logs is mounted beside this service, because a destination is resolved by
//! ASKING that service: an emulator assembled without it establishes nothing about a log
//! group and so refuses nothing. Every call goes over the real wire path through the shared
//! [`crate::harness`].

use serde_json::{json, Value};

use crate::harness::{member_of, Answer, Emulator, ACCOUNT, REGION, ROLE, UNMINTED_SERVER_ID};

/// A second `ServerId` satisfying the modelled `len 19..19`, pattern `^s-([0-9a-f]{17})$`
/// that no `CreateServer` minted either, so a row can show `Resource` carrying the
/// identifier THIS request sent.
const OTHER_UNMINTED_SERVER_ID: &str = "s-5f3a9c2e0d1b7a6c4";

/// An `AgreementId` satisfying the modelled `len 19..19`, pattern `^a-([0-9a-f]{17})$` that
/// no `CreateAgreement` minted.
const UNMINTED_AGREEMENT_ID: &str = "a-0000000000000beef";

/// A `ProfileId` satisfying the modelled `len 19..19`, pattern `^p-([0-9a-f]{17})$` that no
/// `CreateProfile` minted.
const UNMINTED_PROFILE_ID: &str = "p-0000000000000f00d";

/// A structured logging destination naming a log group CloudWatch Logs holds none of, in the
/// form `StructuredLogDestinations`' model doc states:
/// `arn:partition:logs:region-name:amazon-account-id:log-group:log-group-name:*`.
fn absent_destination(group: &str) -> String {
    format!("arn:aws:logs:{REGION}:{ACCOUNT}:log-group:{group}:*")
}

/// Assert `answer` is the not-found refusal for the `kind` of resource `resource` names: the
/// fixed `Message` for that kind, the identifier the request sent in `Resource`, and the kind
/// in `ResourceType`.
fn assert_not_found(case: &str, answer: &Answer, message: &str, resource: &str, kind: &str) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: expected 400 ResourceNotFoundException, got {} with body {}",
        answer.status,
        answer.body
    );
    for (member, expected) in [
        ("Message", message),
        ("Resource", resource),
        ("ResourceType", kind),
    ] {
        let actual = member_of(&answer.body, member)
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {member} {expected:?}, got {actual:?} in body {}",
            answer.body
        );
    }
}

/// The text a refused structured logging destination is reported with: the service's fixed
/// sentence for the condition, with the destination the request carried as its one variable
/// part.
fn destination_not_found_message(destination: &str) -> String {
    format!("Unable to create logging. Log destination resource {destination} was not found")
}

/// RULE: `UpdateServer` resolves the server it addresses before any reference the request
/// makes, so a `ServerId` the store does not hold is reported as the missing SERVER whatever
/// else the request carries.
#[tokio::test]
async fn an_update_of_an_unheld_server_reports_the_server_whatever_else_it_carries() {
    // (case, the request, the server id it addresses)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a logging destination naming a log group nothing holds",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "LoggingRole": ROLE,
                "StructuredLogDestinations": [absent_destination("/aws/transfer/absent")],
            }),
            UNMINTED_SERVER_ID,
        ),
        (
            "another server identifier nothing minted, and another absent group",
            json!({
                "ServerId": OTHER_UNMINTED_SERVER_ID,
                "StructuredLogDestinations": [absent_destination("sftp/transfer")],
            }),
            OTHER_UNMINTED_SERVER_ID,
        ),
        (
            "host key material the service cannot read",
            json!({"ServerId": UNMINTED_SERVER_ID, "HostKey": "not a private key at all"}),
            UNMINTED_SERVER_ID,
        ),
        (
            "an API_GATEWAY provider whose invocation role the account does not hold",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "IdentityProviderType": "API_GATEWAY",
                "IdentityProviderDetails": {
                    "Url": "https://api.example.com/prod",
                    "InvocationRole": ROLE,
                },
            }),
            UNMINTED_SERVER_ID,
        ),
        (
            "every one of those references at once",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "LoggingRole": ROLE,
                "StructuredLogDestinations": [absent_destination("/aws/transfer/absent")],
                "HostKey": "not a private key at all",
                "IdentityProviderType": "API_GATEWAY",
                "IdentityProviderDetails": {
                    "Url": "https://api.example.com/prod",
                    "InvocationRole": ROLE,
                },
            }),
            UNMINTED_SERVER_ID,
        ),
        (
            "no reference at all: the same refusal",
            json!({"ServerId": UNMINTED_SERVER_ID}),
            UNMINTED_SERVER_ID,
        ),
    ];

    for (case, request, addressed) in rows {
        let emulator = Emulator::with_logs();
        let answer = emulator.call("UpdateServer", request).await;
        assert_not_found(case, &answer, "Unknown server", addressed, "Server");
    }
}

/// RULE, the other half: a reference the request makes is still resolved once the addressed
/// server IS there, so nothing about the precedence drops the reference's own refusal.
#[tokio::test]
async fn an_update_of_a_held_server_still_resolves_the_references_it_carries() {
    let emulator = Emulator::with_logs();
    let server_id = emulator.create_server(json!({})).await;

    let destination = absent_destination("/aws/transfer/absent");
    let case = "a held server pointed at a log group nothing holds";
    let answer = emulator
        .call(
            "UpdateServer",
            json!({
                "ServerId": &server_id,
                "LoggingRole": ROLE,
                "StructuredLogDestinations": [&destination],
            }),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );
    let expected = destination_not_found_message(&destination);
    let actual = member_of(&answer.body, "Message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the Message {expected:?}, got {actual:?}"
    );

    let case = "a held server given host key material the service cannot read";
    let answer = emulator
        .call(
            "UpdateServer",
            json!({"ServerId": &server_id, "HostKey": "not a private key at all"}),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );

    // The refused updates wrote nothing: the server still carries no logging configuration.
    let described = emulator
        .call("DescribeServer", json!({"ServerId": &server_id}))
        .await;
    assert_eq!(
        described.status, 200,
        "expected DescribeServer 200, got {} with body {}",
        described.status, described.body
    );
    let server = described.get("Server");
    for member in ["LoggingRole", "StructuredLogDestinations"] {
        assert_eq!(
            member_of(server, member),
            &Value::Null,
            "expected the refused updates to leave {member} unconfigured, got {server}"
        );
    }
}

/// RULE, on another resource kind and another operation: `UpdateAgreement` resolves the
/// agreement it addresses before the profiles the request references, so a
/// `(ServerId, AgreementId)` the store does not hold is reported as the missing AGREEMENT
/// even when the request also names a profile nothing holds.
#[tokio::test]
async fn an_update_of_an_unheld_agreement_reports_the_agreement_not_its_profiles() {
    let emulator = Emulator::new();

    // (case, the request)
    let rows: Vec<(&str, Value)> = vec![
        (
            "an unresolvable local profile beside an agreement nothing created",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "AgreementId": UNMINTED_AGREEMENT_ID,
                "LocalProfileId": UNMINTED_PROFILE_ID,
            }),
        ),
        (
            "an unresolvable partner profile, on another server nothing minted",
            json!({
                "ServerId": OTHER_UNMINTED_SERVER_ID,
                "AgreementId": UNMINTED_AGREEMENT_ID,
                "PartnerProfileId": UNMINTED_PROFILE_ID,
            }),
        ),
        (
            "no profile at all: the same refusal",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "AgreementId": UNMINTED_AGREEMENT_ID,
            }),
        ),
    ];

    for (case, request) in rows {
        let answer = emulator.call("UpdateAgreement", request).await;
        assert_not_found(
            case,
            &answer,
            "Unknown agreement",
            UNMINTED_AGREEMENT_ID,
            "Agreement",
        );
    }
}
