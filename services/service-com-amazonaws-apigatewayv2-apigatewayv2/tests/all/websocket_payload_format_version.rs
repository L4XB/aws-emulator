// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `PayloadFormatVersion` an integration of a WEBSOCKET api may
//! carry.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request` — so what is asserted is the wire behaviour a client sees.
//!
//! The rule, one level above the recorded request (`CreateIntegration(IntegrationType=
//! 'AWS_PROXY', PayloadFormatVersion='2.0')` on a WebSocket api):
//!
//! > **The two payload formats shape the HTTP api's integration event, so an api of any other
//! > protocol carries only `1.0`.** "Specifies the format of the payload sent to an
//! > integration. Required for HTTP APIs. Supported values for Lambda proxy integrations are
//! > 1.0 and 2.0. For all other integrations, 1.0 is the only supported value"
//! > (`smithy_query(query="doc",shape="Integration",member="PayloadFormatVersion")`) — the
//! > member's clause names the protocol those formats belong to, so on a WebSocket api the
//! > later one names no payload format at all and is refused as the unknown value it is: HTTP
//! > 400 / `BadRequestException` carrying `Unsupported PayloadFormatVersion: ` and the value
//! > the request sent, with nothing stored. The identical request at `1.0` is accepted and
//! > reads back.
//!
//! The rows span what the rule generalises over: the `IntegrationType` the api holds (every
//! type a WebSocket api may be associated with), the version asked for (the one every
//! integration supports, the one only an HTTP api's Lambda proxy supports, and values naming
//! no version at all), and which writer the request reached — the create and the patch. The
//! HTTP api's Lambda proxy is asserted beside them as the control the rule rests on: 2.0 is
//! refused for a WebSocket api because of its PROTOCOL, not because the service rejects 2.0.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The one payload format every integration supports, whatever its api's protocol.
const ONLY_SUPPORTED: &str = "1.0";

/// The format only an HTTP api's Lambda proxy integration carries.
const HTTP_API_EVENT: &str = "2.0";

/// API Gateway's refusal of a value naming no payload format at all: fixed text, then the
/// value the request sent.
fn unsupported(version: &str) -> String {
    format!("Unsupported PayloadFormatVersion: {version}")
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

/// One integration type a WEBSOCKET api may be associated with: the case it is named by in a
/// message, the type itself, and the members such an integration needs besides its type and
/// its payload format.
struct Kind {
    case: &'static str,
    integration_type: &'static str,
    extra: fn() -> Value,
}

/// Every integration type a WEBSOCKET api may be associated with.
///
/// The four are `IntegrationType`'s own values a WebSocket api admits
/// (`smithy_query(query="shape",shape="IntegrationType")`): the three marked "Supported only
/// for WebSocket APIs" and the Lambda proxy the recorded request used.
fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            case: "a Lambda proxy integration",
            integration_type: "AWS_PROXY",
            extra: || {
                json!({ "integrationUri": "arn:aws:lambda:eu-west-1:000000000000:function:ws" })
            },
        },
        Kind {
            case: "an AWS integration",
            integration_type: "AWS",
            extra: || {
                json!({ "integrationUri": "arn:aws:lambda:eu-west-1:000000000000:function:ws",
                        "integrationMethod": "POST" })
            },
        },
        Kind {
            case: "an HTTP integration",
            integration_type: "HTTP",
            extra: || {
                json!({ "integrationUri": "https://example.com/socket-backend",
                        "integrationMethod": "POST" })
            },
        },
        Kind {
            case: "a MOCK integration, which invokes nothing",
            integration_type: "MOCK",
            extra: || json!({}),
        },
    ]
}

/// The values a WEBSOCKET api's integration may not carry: the format that shapes the HTTP
/// api's event, and values naming no format at all (differing in form — a known version with
/// its minor dropped, a higher major, and a value that is no number).
const REFUSED_VERSIONS: &[&str] = &[HTTP_API_EVENT, "2", "3.0", "latest"];

#[tokio::test]
async fn a_websocket_api_integration_carries_only_the_one_payload_format() {
    let emulator = emulator();

    for (index, kind) in kinds().into_iter().enumerate() {
        let case = kind.case;
        let integration_type = kind.integration_type;
        let extra = kind.extra;
        let api_id = create_api(
            &emulator,
            case,
            &format!("ws-payload-{index}"),
            "WEBSOCKET",
        )
        .await;
        let integrations = format!("/v2/apis/{api_id}/integrations");

        for version in REFUSED_VERSIONS {
            let row = format!("{case} asking for {version:?}");
            let mut request = extra();
            request["integrationType"] = json!(integration_type);
            request["payloadFormatVersion"] = json!(version);
            let (status, refused) = call(&emulator, "POST", &integrations, Some(request)).await;
            assert_eq!(
                status, 400,
                "case {row:?}: expected 400 from CreateIntegration, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "BadRequestException",
                "case {row:?}: expected BadRequestException, got {refused}"
            );
            assert_eq!(
                as_str(&refused, "message"),
                unsupported(version),
                "case {row:?}: expected the unknown-value refusal, got {refused}"
            );
            let (status, listed) = call(&emulator, "GET", &integrations, None).await;
            assert_eq!(
                (status, listed.get("items")),
                (200, Some(&json!([]))),
                "case {row:?}: a refused create must leave the api holding no integration, got \
                 {status} {listed}"
            );
        }

        // The identical request at the one version such an api's integration carries is
        // accepted, and reads back through the integration's own reader.
        let mut request = extra();
        request["integrationType"] = json!(integration_type);
        request["payloadFormatVersion"] = json!(ONLY_SUPPORTED);
        let (status, created) = call(&emulator, "POST", &integrations, Some(request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 at {ONLY_SUPPORTED}, got {status} {created}"
        );
        let integration_id = as_str(&created, "integrationId");
        let addressed = format!("{integrations}/{integration_id}");
        let (status, fetched) = call(&emulator, "GET", &addressed, None).await;
        assert_eq!(
            (status, as_str(&fetched, "payloadFormatVersion")),
            (200, ONLY_SUPPORTED.to_string()),
            "case {case:?}: expected GetIntegration to report the stored version, got {status} \
             {fetched}"
        );

        // And the PATCH is held to the same rule, against the record it would leave behind: the
        // stored integration keeps the version it was created with.
        for version in REFUSED_VERSIONS {
            let row = format!("{case} patched to {version:?}");
            let (status, refused) = call(
                &emulator,
                "PATCH",
                &addressed,
                Some(json!({ "payloadFormatVersion": version })),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {row:?}: expected 400 from UpdateIntegration, got {status} {refused}"
            );
            assert_eq!(
                as_str(&refused, "message"),
                unsupported(version),
                "case {row:?}: expected the unknown-value refusal, got {refused}"
            );
        }
        let (_, after) = call(&emulator, "GET", &addressed, None).await;
        assert_eq!(
            as_str(&after, "payloadFormatVersion"),
            ONLY_SUPPORTED,
            "case {case:?}: a refused patch must leave the stored version, got {after}"
        );
    }
}

/// The control the rule rests on: the later format is refused on a WebSocket api because of the
/// api's PROTOCOL, so the SAME integration — a Lambda proxy against the same function — stores
/// it on an HTTP api and reads it back.
#[tokio::test]
async fn the_same_lambda_proxy_integration_carries_the_later_format_on_an_http_api() {
    let emulator = emulator();
    let api_id = create_api(&emulator, "the http api", "http-payload", "HTTP").await;
    let integrations = format!("/v2/apis/{api_id}/integrations");

    for version in [ONLY_SUPPORTED, HTTP_API_EVENT] {
        let case = format!("a Lambda proxy integration of an HTTP api at {version}");
        let (status, created) = call(
            &emulator,
            "POST",
            &integrations,
            Some(json!({
                "integrationType": "AWS_PROXY",
                "integrationUri": "arn:aws:lambda:eu-west-1:000000000000:function:ws",
                "payloadFormatVersion": version
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateIntegration, got {status} {created}"
        );
        let integration_id = as_str(&created, "integrationId");
        let (status, fetched) = call(
            &emulator,
            "GET",
            &format!("{integrations}/{integration_id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, as_str(&fetched, "payloadFormatVersion")),
            (200, version.to_string()),
            "case {case:?}: expected GetIntegration to report the stored version, got {status} \
             {fetched}"
        );
    }
}
