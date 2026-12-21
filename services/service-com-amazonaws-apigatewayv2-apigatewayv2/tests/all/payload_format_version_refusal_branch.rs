// SPDX-License-Identifier: CC0-1.0

//! Which of API Gateway's TWO `PayloadFormatVersion` refusals a write earns, driven end to end
//! over HTTP.
//!
//! RULE: "Supported values for Lambda proxy integrations are 1.0 and 2.0. For all other
//! integrations, 1.0 is the only supported value"
//! (`smithy_query(query="doc",shape="CreateIntegrationRequest",member="PayloadFormatVersion")`),
//! so the member can be wrong in two different ways and API Gateway words each one for what the
//! request got wrong:
//!
//! * a version the service KNOWS — one of the two the member documents — asked for by an
//!   integration of an HTTP api whose type has no behaviour for it is refused as unsupported
//!   FOR THAT TYPE: fixed text `PayloadFormatVersion ` and ` is not supported for integration
//!   of type `, with the version and the `IntegrationType` as the request wrote them;
//! * a value naming no version at all is refused as the unknown value it is: fixed text
//!   `Unsupported PayloadFormatVersion: ` and that value, naming neither the type nor the
//!   versions it supports — and on an api whose protocol is not HTTP the later version is such
//!   a value, because the two versions shape the HTTP api's integration event ("Required for
//!   HTTP APIs") and no other protocol has that event to deliver.
//!
//! Both carry HTTP 400 and `BadRequestException`
//! (`smithy_query(query="operation",operation="CreateIntegration")`).
//!
//! The rows span what the rule generalises over: whether the value names a known version,
//! which of the two known versions it is, which `IntegrationType` refused it (so the type in
//! the sentence is read off the request rather than fixed), the api's `ProtocolType`, and
//! which writer the request
//! reached — `CreateIntegration` and `UpdateIntegration`, which share the gate. The recorded
//! request that filed the issue — an `HTTP_PROXY` integration at 2.0 — is ONE row. The
//! positive controls are asserted beside them: the Lambda proxy integration the member admits
//! 2.0 for takes it, every type takes 1.0, and a refused patch leaves the stored integration
//! exactly as it was.
//!
//! The unknown-value half of the rule carries one more invariant, which the second test
//! below pins across every `IntegrationType` the service has and values of several forms: the
//! sentence an unknown value earns is INDEPENDENT of the type that was asked to carry it, so
//! the same value is refused with the same words whatever integration asked for it, and a
//! refused create stores nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The error code and status both refusals carry.
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The one version every integration type supports, which the rows create their integration
/// with so the refused patch has something to leave untouched.
const ONLY_SUPPORTED: &str = "1.0";

/// One refused write: the api's protocol, the integration that holds the version, the value
/// asked for, and the sentence that value earns — spelled out per row rather than computed, so
/// what is asserted is the sentence itself.
struct Row {
    case: &'static str,
    protocol_type: &'static str,
    integration_type: &'static str,
    /// The members such an integration needs besides its type and its payload format.
    extra: fn() -> Value,
    version: &'static str,
    expected: &'static str,
}

/// The rows the table drives: the two known versions and two values naming no version, across
/// the types that refuse them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded request: 2.0 is a version the service knows, and an HTTP proxy
            // integration has no behaviour for it.
            case: "an HTTP proxy integration asking for 2.0",
            protocol_type: "HTTP",
            integration_type: "HTTP_PROXY",
            extra: || {
                json!({ "integrationUri": "https://example.com/backend",
                        "integrationMethod": "GET" })
            },
            version: "2.0",
            expected: "PayloadFormatVersion 2.0 is not supported for integration of type \
                       HTTP_PROXY",
        },
        Row {
            // The same version on an api of the other protocol: a WebSocket api has no 2.0
            // event at all, so the value names no version there and earns the unknown-value
            // sentence rather than the type one.
            case: "a WebSocket AWS integration asking for 2.0",
            protocol_type: "WEBSOCKET",
            integration_type: "AWS",
            extra: || {
                json!({ "integrationUri":
                            "arn:aws:lambda:eu-west-1:000000000000:function:ws",
                        "integrationMethod": "POST" })
            },
            version: "2.0",
            expected: "Unsupported PayloadFormatVersion: 2.0",
        },
        Row {
            // And on the type that invokes nothing at all.
            case: "a WebSocket MOCK integration asking for 2.0",
            protocol_type: "WEBSOCKET",
            integration_type: "MOCK",
            extra: || json!({}),
            version: "2.0",
            expected: "Unsupported PayloadFormatVersion: 2.0",
        },
        Row {
            // A value naming no version the service knows: the other sentence, which names
            // neither the type nor the versions it supports.
            case: "an HTTP proxy integration asking for a version that does not exist",
            protocol_type: "HTTP",
            integration_type: "HTTP_PROXY",
            extra: || {
                json!({ "integrationUri": "https://example.com/backend",
                        "integrationMethod": "GET" })
            },
            version: "3.0",
            expected: "Unsupported PayloadFormatVersion: 3.0",
        },
        Row {
            // The same, on the type that DOES take 2.0: what the sentence turns on is the
            // value, not the type.
            case: "a Lambda proxy integration asking for a version that does not exist",
            protocol_type: "HTTP",
            integration_type: "AWS_PROXY",
            extra: || {
                json!({ "integrationUri":
                            "arn:aws:lambda:eu-west-1:000000000000:function:handler" })
            },
            version: "9.9",
            expected: "Unsupported PayloadFormatVersion: 9.9",
        },
        Row {
            // A value that is the known version written another way is no known version: `2`
            // names none of the two the member documents.
            case: "an HTTP proxy integration asking for a version written without its minor",
            protocol_type: "HTTP",
            integration_type: "HTTP_PROXY",
            extra: || {
                json!({ "integrationUri": "https://example.com/backend",
                        "integrationMethod": "GET" })
            },
            version: "2",
            expected: "Unsupported PayloadFormatVersion: 2",
        },
    ]
}

/// Create one api of `protocol_type` and answer its `ApiId`.
async fn create_api(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
    protocol_type: &str,
) -> String {
    let mut request = json!({ "name": name, "protocolType": protocol_type });
    if protocol_type == "WEBSOCKET" {
        // "This property is required for WebSocket APIs"
        // (`CreateApi$RouteSelectionExpression`).
        request["routeSelectionExpression"] = json!("$request.body.action");
    }
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi for a {protocol_type} api, got {status} \
         {created}"
    );
    as_str(&created, "apiId")
}

/// Assert one refusal: the status, the code and the whole sentence.
fn assert_refused(case: &str, expected: &str, answer: &(u16, Value)) {
    let (status, body) = answer;
    assert_eq!(
        *status, BAD_REQUEST_STATUS,
        "case {case:?}: expected {BAD_REQUEST_STATUS}, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {body}"
    );
    assert_eq!(
        as_str(body, "message"),
        expected,
        "case {case:?}: expected the refusal {expected:?}, got {body}"
    );
}

#[tokio::test]
async fn the_refusal_names_the_type_for_a_known_version_and_the_value_for_an_unknown_one() {
    // RULE: which of the two sentences a write earns turns on whether the value names a version
    // the service knows — the type-specific one when it does, the unknown-value one when it
    // does not — on the create and on the update alike.
    let emulator = emulator();
    for (index, row) in rows().iter().enumerate() {
        let api_id = create_api(
            &emulator,
            row.case,
            &format!("pfv-branch-{index}"),
            row.protocol_type,
        )
        .await;
        let integrations = format!("/v2/apis/{api_id}/integrations");

        // The create leg.
        let mut request = (row.extra)();
        request["integrationType"] = json!(row.integration_type);
        request["payloadFormatVersion"] = json!(row.version);
        let answer = call(&emulator, "POST", &integrations, Some(request.clone())).await;
        assert_refused(row.case, row.expected, &answer);

        // The same integration at the one version every type supports is accepted, so the
        // refusal is about the value rather than about the member...
        request["payloadFormatVersion"] = json!(ONLY_SUPPORTED);
        let (status, created) = call(&emulator, "POST", &integrations, Some(request)).await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 for the same integration at {ONLY_SUPPORTED}, got \
             {status} {created}",
            row.case
        );
        let integration_id = as_str(&created, "integrationId");

        // ...and the UPDATE leg answers the same sentence for the type the STORED integration
        // carries, which the patch never mentions.
        let patched = format!("{integrations}/{integration_id}");
        let answer = call(
            &emulator,
            "PATCH",
            &patched,
            Some(json!({ "payloadFormatVersion": row.version })),
        )
        .await;
        assert_refused(&format!("{} patched", row.case), row.expected, &answer);

        // The refused patch wrote nothing: the stored integration still carries the version it
        // was created with and the type it was created as.
        let (status, read) = call(&emulator, "GET", &patched, None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetIntegration, got {status} {read}",
            row.case
        );
        assert_eq!(
            (
                as_str(&read, "payloadFormatVersion"),
                as_str(&read, "integrationType")
            ),
            (ONLY_SUPPORTED.to_string(), row.integration_type.to_string()),
            "case {:?}: expected the refused patch to leave the stored integration, got {read}",
            row.case
        );
    }
}

/// One integration an unknown `PayloadFormatVersion` can be asked for on: the protocol of the
/// api that may carry the type, the type itself, and the members such a record needs besides
/// its payload format.
///
/// The five types are `IntegrationType`'s own values
/// (`smithy_query(query="shape",shape="IntegrationType")`), each under a protocol that admits
/// it: the three the member's documentation marks "Supported only for WebSocket APIs" under a
/// WebSocket api, the two proxy types under an HTTP one.
struct Carrier {
    integration_type: &'static str,
    protocol_type: &'static str,
    extra: fn() -> Value,
}

fn carriers() -> Vec<Carrier> {
    vec![
        Carrier {
            integration_type: "AWS_PROXY",
            protocol_type: "HTTP",
            extra: || {
                json!({ "integrationUri":
                            "arn:aws:lambda:eu-west-1:000000000000:function:handler" })
            },
        },
        Carrier {
            integration_type: "HTTP_PROXY",
            protocol_type: "HTTP",
            extra: || {
                json!({ "integrationUri": "https://example.com/backend",
                        "integrationMethod": "GET" })
            },
        },
        Carrier {
            integration_type: "AWS",
            protocol_type: "WEBSOCKET",
            extra: || {
                json!({ "integrationUri":
                            "arn:aws:lambda:eu-west-1:000000000000:function:ws",
                        "integrationMethod": "POST" })
            },
        },
        Carrier {
            integration_type: "HTTP",
            protocol_type: "WEBSOCKET",
            extra: || {
                json!({ "integrationUri": "https://example.com/socket-backend",
                        "integrationMethod": "POST" })
            },
        },
        Carrier {
            integration_type: "MOCK",
            protocol_type: "WEBSOCKET",
            extra: || json!({}),
        },
    ]
}

/// Values naming no version the service knows: none of them is one of the two
/// `Integration$PayloadFormatVersion` documents ("Supported values for Lambda proxy
/// integrations are 1.0 and 2.0", read through
/// `smithy_query(query="doc",shape="Integration",member="PayloadFormatVersion")`), and they
/// differ in FORM — a known version with its minor dropped (the recorded request's value), a
/// known version with a third component added, one carrying a prefix, a higher major, a lower
/// minor, and a value that is no number at all.
const UNKNOWN_VERSIONS: &[&str] = &["2", "1", "1.0.0", "v2.0", "10.0", "0.9", "latest"];

#[tokio::test]
async fn the_unknown_value_refusal_is_one_sentence_whatever_type_asked_for_it() {
    // RULE: a `PayloadFormatVersion` naming no version the service knows is refused as the
    // unknown VALUE it is, so the sentence is fixed text and that value copied as the request
    // wrote it — the same sentence for every `IntegrationType`, which it does not name.
    let emulator = emulator();
    for version in UNKNOWN_VERSIONS {
        let expected = format!("Unsupported PayloadFormatVersion: {version}");
        for (index, carrier) in carriers().iter().enumerate() {
            let case = format!(
                "a {} integration of a {} api asking for {version:?}",
                carrier.integration_type, carrier.protocol_type
            );
            let api_id = create_api(
                &emulator,
                &case,
                &format!("pfv-unknown-{index}-{}", version.len()),
                carrier.protocol_type,
            )
            .await;
            let integrations = format!("/v2/apis/{api_id}/integrations");

            let mut request = (carrier.extra)();
            request["integrationType"] = json!(carrier.integration_type);
            request["payloadFormatVersion"] = json!(version);
            let answer = call(&emulator, "POST", &integrations, Some(request)).await;
            assert_refused(&case, &expected, &answer);

            // The sentence does not name the type that refused the value: the value names no
            // version of any type, so there is no type-specific version list to report.
            let message = as_str(&answer.1, "message");
            assert!(
                !message.contains(carrier.integration_type),
                "case {case:?}: expected the sentence not to name the integration type, got \
                 {message:?}"
            );

            // And the refused create stored nothing: the api holds no integration at all.
            let (status, listed) = call(&emulator, "GET", &integrations, None).await;
            assert_eq!(
                (status, listed.get("items")),
                (200, Some(&json!([]))),
                "case {case:?}: expected the refused create to have stored no integration, got \
                 {status} {listed}"
            );
        }
    }
}

#[tokio::test]
async fn the_lambda_proxy_integration_the_member_admits_2_0_for_takes_it() {
    // The control the branch rule rests on: 2.0 is refused for the types above because of
    // THEIR type, not because the service rejects 2.0 — the Lambda proxy integration the
    // member's own sentence admits it for stores it and reads it back.
    let emulator = emulator();
    let api_id = create_api(&emulator, "the lambda proxy api", "pfv-branch-ok", "HTTP").await;
    for version in ["1.0", "2.0"] {
        let case = format!("a Lambda proxy integration at {version}");
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/integrations"),
            Some(json!({
                "integrationType": "AWS_PROXY",
                "integrationUri": "arn:aws:lambda:eu-west-1:000000000000:function:handler",
                "payloadFormatVersion": version
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201, got {status} {created}"
        );
        let integration_id = as_str(&created, "integrationId");
        let (status, read) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/integrations/{integration_id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, as_str(&read, "payloadFormatVersion")),
            (200, version.to_string()),
            "case {case:?}: expected the stored version to read back, got {status} {read}"
        );
    }
}
