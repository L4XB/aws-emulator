// SPDX-License-Identifier: CC0-1.0

//! What an HTTP api's `execute-api` endpoint answers a request to an `AWS_IAM` route whose
//! SigV4 signature covers a BODY OTHER THAN THE ONE DELIVERED — a payload replaced, emptied,
//! filled or appended to after the request was signed.
//!
//! RULE: a route whose `AuthorizationType` is `AWS_IAM` — "AWS_IAM for using AWS IAM
//! permissions" (`smithy_query(query="shape", shape="AuthorizationType")`, reached from
//! `CreateRoute`'s `AuthorizationType` member) — admits its caller only on a signature the
//! emulator serving the request can VERIFY over the request AS DELIVERED, the payload among the
//! parts that signature covers; and every credential such a route does not admit earns the
//! GATEWAY's own refusal — `403` carrying exactly `{"message":"Forbidden"}` — with the route's
//! integration never reached and nothing of the verification disclosed: neither the sentence a
//! SigV4 verifier words a mismatch with nor either of the values such a verifier quotes back
//! (the canonical request it derived and the string-to-sign), both of which carry the request as
//! it arrived and the address that served it.
//!
//! The `execute-api` data plane is not modelled in Smithy, so the statuses and the envelope it
//! answers are recorded behaviour; what the model fixes is the route
//! (`CreateRoute`/`Route$AuthorizationType`, `Route$RouteKey`), the integration it fronts
//! (`CreateIntegration`, `Integration$IntegrationType` `AWS_PROXY`) and the stage that serves it
//! (`CreateStage`, `Stage$AutoDeploy`).
//!
//! The rows span what the rule generalises over: HOW the delivered payload differs from the
//! signed one (replaced with a longer one, replaced with one of the SAME length, removed,
//! added where none was signed, appended to), WHICH stage addressing reaches the route (the
//! reserved stage that serves the api's root, so no stage segment is written, and a stage named
//! in the path), and WHICH `AuthorizationType` the route declares. Two controls keep the table
//! honest: the same signed request DELIVERED UNCHANGED reaches the integration, and a route open
//! to everyone is reached with an altered payload too — so a `403` here is the authorization
//! decision and not something the payload did to the routing.
//!
//! The suite lives in this crate because one service decides all of it: the api's own records
//! and this emulator's own verifier, driven over `MultiServiceRouter::dispatch`. The sibling
//! suite `http_api_signed_invoke` covers the other halves of the canonical request (the query
//! and a signed field rewritten in flight) and is where the assertion both share lives.

use serde_json::{json, Value};
use smithy_server_runtime::{http, EmbeddedEmulator, MultiServiceRouter};

use crate::api_lifecycle::{as_str, call, emulator, error_code, REGION};
use crate::http_api_signed_invoke::assert_gateway_sentence;
use crate::websocket_handshake_data_plane::{message, send_with_body, Answer};

/// The signing name an invoke of a deployed stage is signed under: the `execute-api` service
/// AWS publishes the invoke endpoint and the `execute-api:Invoke` action under, which is NOT
/// this service's own signing name (its control plane's, `apigateway`).
const INVOKE_SIGNING_NAME: &str = "execute-api";

/// The status and sentence an `AWS_IAM` route answers a caller it does not admit.
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The status and sentence an ADMITTED request earns here: its route's integration names a
/// function this emulator cannot call, so the gateway answers as it does for an integration that
/// produced no response. Reading it is how a row observes that the request reached the
/// integration at all — which is what a refusal taken before the integration never does.
const INTEGRATION_REACHED: u16 = 500;
const INTEGRATION_REACHED_MESSAGE: &str = "Internal Server Error";

/// The code the emulator's own credential gate refuses an unverifiable MODELLED request with,
/// asserted on a control-plane call so the table's rows are evidence of something: a pass with
/// request authentication off would admit every credential as presented.
const CREDENTIAL_GATE_CODE: &str = "AccessDenied";

/// The reserved stage "that serves an api's root", reached with no stage segment in the path,
/// and a stage a client names in the path instead.
const ROOT_STAGE: &str = "$default";
const NAMED_STAGE: &str = "live";

/// The route the payload is delivered to, and the route open to everyone beside it.
const IAM_ROUTE_PATH: &str = "/transfers";
const OPEN_ROUTE_PATH: &str = "/open";

/// The payload a row signs for when it signs for a payload at all, and the ones it delivers
/// instead. `REPLACED_SAME_LENGTH` is [`SIGNED`] with one digit changed, so a reader that
/// weighed the payload's LENGTH rather than its bytes would admit it.
const SIGNED: &[u8] = br#"{"amount":1,"to":"alice"}"#;
const REPLACED: &[u8] = br#"{"amount":999999999,"to":"mallory","memo":"after signing"}"#;
const REPLACED_SAME_LENGTH: &[u8] = br#"{"amount":9,"to":"alice"}"#;

/// What a client needs to address the deployed api.
struct Deployed {
    endpoint_host: String,
}

/// One row: how the request is addressed, which payload its signature covers, which payload is
/// DELIVERED, and the answer that earns.
struct Row<'c> {
    case: &'c str,
    /// The path as sent, stage segment included where the row names a stage.
    path: String,
    /// The payload the signature is computed over.
    signed_body: &'c [u8],
    /// The payload the request is SENT with.
    sent_body: &'c [u8],
    answered: (u16, &'c str),
}

/// Create an HTTP api with a Lambda-backed `AWS_PROXY` integration behind two `POST` routes —
/// one `AWS_IAM`, one `NONE` — and two auto-deploying stages: the reserved one that serves the
/// api's root and a named one.
async fn deploy(emulator: &MultiServiceRouter) -> Deployed {
    let (status, api) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "altered-body-api", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case CreateApi: expected 201, got {status} {api}"
    );
    let api_id = as_str(&api, "apiId");
    let endpoint = as_str(&api, "apiEndpoint");
    let endpoint_host = endpoint
        .split_once("://")
        .map_or(endpoint.as_str(), |(_scheme, host)| host)
        .to_string();

    let (status, integration) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "AWS_PROXY",
            "integrationUri": format!("arn:aws:lambda:{REGION}:000000000000:function:transfers"),
            "payloadFormatVersion": "2.0"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case CreateIntegration: expected 201, got {status} {integration}"
    );
    let integration_id = as_str(&integration, "integrationId");

    for (route_key, authorization_type) in [
        (format!("POST {IAM_ROUTE_PATH}"), "AWS_IAM"),
        (format!("POST {OPEN_ROUTE_PATH}"), "NONE"),
    ] {
        let (status, route) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(json!({
                "routeKey": route_key,
                "target": format!("integrations/{integration_id}"),
                "authorizationType": authorization_type,
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case CreateRoute({route_key:?}): expected 201, got {status} {route}"
        );
    }

    for stage_name in [ROOT_STAGE, NAMED_STAGE] {
        let (status, stage) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/stages"),
            Some(json!({ "stageName": stage_name, "autoDeploy": true })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case CreateStage({stage_name:?}): expected 201, got {status} {stage}"
        );
        assert!(
            stage.get("deploymentId").and_then(Value::as_str).is_some(),
            "case CreateStage({stage_name:?}): an auto-deploying stage must carry a deployment, \
             got {stage}"
        );
    }

    Deployed { endpoint_host }
}

/// Assert this emulator really does verify credentials: a modelled control-plane operation
/// carrying an unresolvable credential is refused by its gate, with the status and code that
/// gate answers — not merely with some non-success a routing failure would also produce.
async fn assert_authenticating(emulator: &MultiServiceRouter) {
    let (status, body) = call(emulator, "GET", "/v2/apis", None).await;
    // This wire names a failure's error SHAPE in `x-amzn-errortype` rather than in the body,
    // which is what `error_code` reads (`crate::api_lifecycle`).
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (403, CREDENTIAL_GATE_CODE),
        "case \"the control: request authentication is on\": expected the credential gate's \
         403 {CREDENTIAL_GATE_CODE}, got {status} {body}"
    );
}

/// Sign a `POST` of `signed_body` to `path` with the credential this emulator vends, under the
/// data plane's own signing name, and DELIVER it with `sent_body` instead.
///
/// The signature is the one this emulator's own verifier re-computes (`in_process_sigv4`, the
/// tree's one signer for an in-process caller), so a row that delivers the payload it signed for
/// is admitted and a row that delivers another one is refused by the verification itself rather
/// than by a value written into a test.
async fn invoke(
    emulator: &MultiServiceRouter,
    callback: &EmbeddedEmulator,
    host: &str,
    case: &str,
    path: &str,
    signed_body: &[u8],
    sent_body: &[u8],
) -> Answer {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .body(signed_body.to_vec())
        .expect("a well-formed request");
    ::service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        INVOKE_SIGNING_NAME,
        REGION,
        callback,
    )
    .await
    .unwrap_or_else(|error| panic!("case {case:?}: the request must sign: {error}"));
    let signed: Vec<(String, String)> = request
        .headers()
        .iter()
        // `send_with_body` carries the `Host` itself, and a field line stated twice is a
        // different canonical request from the one the signature was computed over.
        .filter(|(name, _)| name.as_str() != "host")
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let headers: Vec<(&str, &str)> = signed
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    send_with_body(emulator, host, "POST", path, &headers, sent_body.to_vec()).await
}

#[tokio::test]
async fn an_aws_iam_route_refuses_a_body_altered_after_signing_with_the_gateways_own_forbidden() {
    let mut emulator = emulator();
    let deployed = deploy(&emulator).await;

    // From here on the SAME emulator verifies request signatures, as it does when it is started
    // with request authentication on.
    emulator.set_request_authentication(true);
    assert_authenticating(&emulator).await;
    // A handle onto that emulator, which carries the credential it accepts: the one identity an
    // in-process caller can sign as, and the one its own verifier resolves.
    let callback = EmbeddedEmulator::from_router(emulator.clone());

    let rows: &[Row<'_>] = &[
        Row {
            case: "a JSON payload replaced with a longer one after signing",
            path: IAM_ROUTE_PATH.to_string(),
            signed_body: SIGNED,
            sent_body: REPLACED,
            answered: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "a payload replaced with one of the same length after signing",
            path: IAM_ROUTE_PATH.to_string(),
            signed_body: SIGNED,
            sent_body: REPLACED_SAME_LENGTH,
            answered: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "the payload removed after signing",
            path: IAM_ROUTE_PATH.to_string(),
            signed_body: SIGNED,
            sent_body: b"",
            answered: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "a payload delivered where an empty one was signed for",
            path: IAM_ROUTE_PATH.to_string(),
            signed_body: b"",
            sent_body: SIGNED,
            answered: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "one byte appended to the signed payload",
            path: IAM_ROUTE_PATH.to_string(),
            signed_body: SIGNED,
            sent_body: br#"{"amount":1,"to":"alice"} "#,
            answered: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        Row {
            case: "a payload replaced after signing, on a stage named in the path",
            path: format!("/{NAMED_STAGE}{IAM_ROUTE_PATH}"),
            signed_body: SIGNED,
            sent_body: REPLACED,
            answered: (FORBIDDEN, FORBIDDEN_MESSAGE),
        },
        // The controls: the same signed request DELIVERED UNCHANGED reaches the integration, and
        // a route open to everyone is reached with an altered payload too.
        Row {
            case: "the control: the signed payload delivered unchanged",
            path: IAM_ROUTE_PATH.to_string(),
            signed_body: SIGNED,
            sent_body: SIGNED,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
        },
        Row {
            case: "the control: the signed payload delivered unchanged, on a stage named in the \
                   path",
            path: format!("/{NAMED_STAGE}{IAM_ROUTE_PATH}"),
            signed_body: SIGNED,
            sent_body: SIGNED,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
        },
        Row {
            case: "the control: a payload replaced after signing, on a route open to everyone",
            path: OPEN_ROUTE_PATH.to_string(),
            signed_body: SIGNED,
            sent_body: REPLACED,
            answered: (INTEGRATION_REACHED, INTEGRATION_REACHED_MESSAGE),
        },
    ];

    let refused = json!({ "message": FORBIDDEN_MESSAGE });
    for row in rows {
        let case = row.case;
        let (status, sentence) = row.answered;
        let answer = invoke(
            &emulator,
            &callback,
            &deployed.endpoint_host,
            case,
            &row.path,
            row.signed_body,
            row.sent_body,
        )
        .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected {status}, got {}",
            answer.summary()
        );
        // The gateway's own sentence, and nothing of the verification behind it.
        assert_gateway_sentence(case, &message(&answer), sentence);
        if status == FORBIDDEN {
            assert_eq!(
                answer.body, refused,
                "case {case:?}: expected the gateway's own refusal body {refused} and nothing \
                 else, got {}",
                answer.summary()
            );
        }
    }
}
