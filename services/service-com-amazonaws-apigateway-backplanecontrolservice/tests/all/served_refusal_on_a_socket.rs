// SPDX-License-Identifier: CC0-1.0

//! What a client reading a refusal OFF THE WIRE sees: the bytes a deployed stage writes for a
//! gateway-response refusal, and the field the exception class travels in, read from a real
//! socket rather than from a dispatched response value.
//!
//! THE RULE UNDER TEST: a refusal the `execute-api` data plane serves is sent as the rendered
//! document terminated by exactly one LF, whichever response type it is answered through
//! (`crate::default_gateway_response_body_terminator` spans that rule) — under the
//! `Content-Length` the answer announces, and the response
//! NAMES the exception class the refusal is the wire form of in the error-type field, for every
//! refusal whose class is known. Both are what a client that byte-compares a body, reads its
//! length, or classifies a failure by its error type reads; neither is visible to a test that
//! only parses the JSON.
//!
//! Why a socket: every other suite over this plane dispatches in process and asserts on the
//! response VALUE, so the bytes the HTTP layer writes for it — the body framing and the header
//! fields that survive serialization — are asserted nowhere. This suite serves the same emulator
//! on a loopback port and speaks HTTP/1.1 to it by hand, so what every row reads is the response
//! as it came off the connection.
//!
//! The rows span what the rule generalises over: WHICH refusal the request earns (a call the
//! api's own resource policy does not allow, whose body is the IAM-shaped `Message` envelope and
//! whose class is the IAM one; a key-required method reached with no key; a route the deployment
//! holds no method for; a stage the api does not hold) — so three exception classes and both
//! members a refusal carries its sentence under — and HOW the client addressed the stage: the
//! api's own `{api-id}.execute-api.{region}.amazonaws.com` host, and the
//! `/_aws/execute-api/{api-id}/{stage}/{path}` address this emulator hands a client that resolves
//! no AWS hostname. One answer per refusal per addressing, since both are the same published
//! endpoint of the same stage.

use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::execute_api_data_plane::{
    deploy, integration_response, json_template, method_response, mock_resource, put_integration,
    put_method,
};
use crate::rest_api_lifecycle::{create_api_with_policy, resource_under, Gateway};
use crate::stage_invoke_identity_policy::reported_resource;

/// The Region the shared control-plane harness creates an api in, and so the Region of the
/// method ARN a refusal reports.
const REGION: &str = "us-east-1";

/// The stage every api below is deployed to.
const STAGE: &str = "live";

/// The resources the two apis deploy: the one a closed api's policy is read for, and the
/// key-required one of the open api.
const PROBE: &str = "probe";
const KEYED: &str = "keyed";

/// The body the `MOCK` routes answer when they are reached at all: what proves a request got
/// past the refusal, so no row below may carry it.
const SERVED_BODY: &str = r#"{"served":true}"#;

/// The header the exception class travels in, as this plane sends it. HTTP field names compare
/// case-insensitively, so every row reads it that way ([`Answered::header`]).
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The classes the rows below are owed: the IAM one an authorization refusal carries, the one
/// every `Forbidden` envelope is the wire form of, and the one an unplaceable request earns.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const FORBIDDEN_EXCEPTION: &str = "ForbiddenException";
const MISSING_TOKEN_EXCEPTION: &str = "MissingAuthenticationTokenException";

/// The action a resource policy states about an invoke of a deployed method.
const INVOKE_ACTION: &str = "execute-api:Invoke";

/// How long one exchange on the loopback socket is given. Generous on purpose: it bounds a
/// hang, and nothing about the outcome depends on how fast the host is.
const EXCHANGE_BUDGET: Duration = Duration::from_secs(60);

/// A document whose only statement ALLOWS this account's own root principal — the shape a
/// developer attaches to pin an api to its own account. A request that authenticates nobody is
/// not that principal, so the document states nothing about it, which is what the refusal below
/// reports.
fn account_only_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
            "Action": INVOKE_ACTION,
            "Resource": "execute-api:/*",
        }],
    })
}

/// The ARN of the deployed `GET /{resource}` of `api`: the resource an authorization decision
/// about such a call is taken about, which a refusal reports with its account masked
/// ([`reported_resource`], the one masking every suite asserting that sentence reads it through).
fn method_arn(api: &str, resource: &str) -> String {
    format!(
        "arn:aws:execute-api:{REGION}:{account}:{api}/{STAGE}/GET/{resource}",
        account = ::engine::emulator_account_id(),
    )
}

/// The body an authorization refusal carries: the sentence under the `Message` member API
/// Gateway answers an authorization failure with, compact and terminated by its one LF.
fn authorization_body(sentence: &str) -> String {
    format!(
        "{{\"Message\":{}}}\n",
        Value::String(sentence.to_owned())
    )
}

/// The body every gateway response's own default template renders: the sentence under
/// `message`, compact and terminated by its one LF.
fn gateway_body(sentence: &str) -> String {
    format!("{{\"message\":{}}}\n", Value::String(sentence.to_owned()))
}

/// A `MOCK` `GET` route under `root` at `route` whose method REQUIRES AN API KEY: the one shape
/// the shared [`mock_resource`] cannot stand up, since it declares every method it builds with
/// `authorizationType` `NONE` and no key requirement.
async fn keyed_mock_route(gateway: &Gateway, api: &str, root: &str, route: &str) {
    let resource = resource_under(gateway, api, root, route).await;
    put_method(
        gateway,
        api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE", "apiKeyRequired": true }),
    )
    .await;
    put_integration(gateway, api, &resource, "GET", json!({ "type": "MOCK" })).await;
    method_response(gateway, api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "GET",
        "200",
        json!({ "responseTemplates": json_template(SERVED_BODY) }),
    )
    .await;
}

/// One answer read off the connection: the status the status line states, every field the head
/// carried, and the body's bytes exactly as they arrived.
struct Answered {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answered {
    /// One field of the head, matched as HTTP compares a field name — case-insensitively — so a
    /// row asserts the VALUE the server sent rather than the casing it spelled the name in.
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(sent, _)| sent.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// `GET path` stating `host`, sent to the emulator's own loopback port and read on a plain
/// socket.
///
/// `Connection: close` so the server ends the body with the connection, which is what lets the
/// whole answer be read without framing it a second way here.
async fn exchange(case: &str, port: u16, host: &str, path: &str) -> Answered {
    let exchanged = tokio::time::timeout(EXCHANGE_BUDGET, async {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap_or_else(|error| panic!("case {case}: dialling 127.0.0.1:{port} failed: {error}"));
        let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream
            .write_all(request.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("case {case}: sending the request failed: {error}"));
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .await
            .unwrap_or_else(|error| panic!("case {case}: reading the answer failed: {error}"));
        raw
    })
    .await
    .unwrap_or_else(|_| panic!("case {case}: the emulator did not answer within the budget"));
    answered(case, &exchanged)
}

/// One raw answer, split into its status, its fields and its body.
fn answered(case: &str, raw: &[u8]) -> Answered {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("case {case}: the answer has no header terminator: {raw:?}"));
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let body = raw[split + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .unwrap_or_else(|| panic!("case {case}: the answer has no status line"));
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case}: {status_line:?} states no status code"));
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    Answered {
        status,
        headers,
        body,
    }
}

/// WHICH address of the stage a request is sent to: both are the same published data plane.
#[derive(Clone, Copy, Debug)]
enum Address {
    /// The api's own invoke host, where the api travels in the leading DNS label.
    ExecuteApiHost,
    /// This emulator's own endpoint, where the api travels behind the reserved data-plane
    /// prefix — the address handed to a client that resolves no AWS hostname.
    EmulatorPath,
}

/// The reserved prefix the emulator's own endpoint carries the api behind.
const EMULATOR_PREFIX: &str = "/_aws/execute-api";

/// What one row expects of the answer: the api and path addressed, and the status, body and
/// class the refusal owes.
struct Row {
    case: &'static str,
    /// The api the request addresses, chosen per row.
    api: ApiUnderTest,
    /// The path within the invoke host, stage segment included.
    path: String,
    status: u16,
    /// The body VERBATIM — every byte of it, so an appended terminator fails the row.
    body: String,
    /// The exception class the answer must name.
    class: &'static str,
}

/// WHICH of the two apis a row addresses.
#[derive(Clone, Copy)]
enum ApiUnderTest {
    /// The api whose own resource policy allows nothing but this account's root principal.
    Closed,
    /// The api carrying no document at all.
    Open,
}

#[tokio::test]
async fn a_served_refusal_carries_its_document_and_its_class_on_the_wire() {
    let gateway = Gateway::new();
    let (closed, closed_root) = create_api_with_policy(
        &gateway,
        "socket-refusal-closed",
        Some(&account_only_policy()),
    )
    .await;
    mock_resource(
        &gateway,
        &closed,
        &closed_root,
        PROBE,
        "GET",
        "200",
        json_template(SERVED_BODY),
    )
    .await;
    deploy(&gateway, &closed, STAGE).await;

    let (open, open_root) = create_api_with_policy(&gateway, "socket-refusal-open", None).await;
    keyed_mock_route(&gateway, &open, &open_root, KEYED).await;
    deploy(&gateway, &open, STAGE).await;

    // The SAME emulator the control plane above was driven through, now answering on a loopback
    // port of its own: the rows read its answers off that socket.
    let (endpoint, _served) =
        ::emulator_server::serve_on_ephemeral_port(gateway.router.clone()).await;
    let authority = endpoint
        .split_once("://")
        .map_or(endpoint.as_str(), |(_scheme, rest)| rest)
        .to_owned();
    let port: u16 = authority
        .rsplit_once(':')
        .and_then(|(_host, port)| port.parse().ok())
        .unwrap_or_else(|| panic!("the served endpoint {endpoint:?} states no port"));

    let denial = format!(
        "User: anonymous is not authorized to perform: {INVOKE_ACTION} on resource: {resource} \
         because no resource-based policy allows the {INVOKE_ACTION} action",
        resource = reported_resource(&method_arn(&closed, PROBE)),
    );
    let rows = [
        Row {
            case: "a call the api's own resource policy does not allow",
            api: ApiUnderTest::Closed,
            path: format!("/{STAGE}/{PROBE}"),
            status: 403,
            body: authorization_body(&denial),
            class: ACCESS_DENIED_EXCEPTION,
        },
        Row {
            case: "a key-required method reached with no key",
            api: ApiUnderTest::Open,
            path: format!("/{STAGE}/{KEYED}"),
            status: 403,
            body: gateway_body("Forbidden"),
            class: FORBIDDEN_EXCEPTION,
        },
        Row {
            case: "a route the deployment holds no method for",
            api: ApiUnderTest::Open,
            path: format!("/{STAGE}/nowhere"),
            status: 403,
            body: gateway_body("Missing Authentication Token"),
            class: MISSING_TOKEN_EXCEPTION,
        },
        Row {
            case: "a stage the api does not hold",
            api: ApiUnderTest::Open,
            path: format!("/undeployed/{KEYED}"),
            status: 403,
            body: gateway_body("Forbidden"),
            class: FORBIDDEN_EXCEPTION,
        },
    ];

    for row in &rows {
        let api = match row.api {
            ApiUnderTest::Closed => &closed,
            ApiUnderTest::Open => &open,
        };
        for addressed in [Address::ExecuteApiHost, Address::EmulatorPath] {
            let case = format!("{} addressed on {addressed:?}", row.case);
            let (host, path) = match addressed {
                Address::ExecuteApiHost => (
                    format!("{api}.execute-api.{REGION}.amazonaws.com"),
                    row.path.clone(),
                ),
                Address::EmulatorPath => (
                    authority.clone(),
                    format!("{EMULATOR_PREFIX}/{api}{}", row.path),
                ),
            };
            let answered = exchange(&case, port, &host, &path).await;
            let served = String::from_utf8_lossy(&answered.body).into_owned();
            assert_eq!(
                answered.status, row.status,
                "case {case}: expected {}, got {} with {served:?}",
                row.status, answered.status
            );
            assert_eq!(
                served, row.body,
                "case {case}: expected the bytes {:?}, got {served:?}",
                row.body
            );
            assert_eq!(
                answered.header("content-length"),
                Some(row.body.len().to_string().as_str()),
                "case {case}: expected the document's own length {}, got {:?}",
                row.body.len(),
                answered.header("content-length")
            );
            assert_eq!(
                answered.header(ERROR_TYPE_HEADER),
                Some(row.class),
                "case {case}: expected the class {:?}, got {:?}",
                row.class,
                answered.header(ERROR_TYPE_HEADER)
            );
        }
    }
}
