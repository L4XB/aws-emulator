// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a CROSS-ORIGIN client of the address a function URL is published on:
//! one that states an `Origin` and SIGNS it, which is what a non-browser client of such an
//! endpoint does — every SigV4 signer signs every header outside a small deny list, and
//! `Origin` is not in one.
//!
//! The rule under test, one level above the case that filed the issue:
//!
//! > The address a resource is published on hands the request it accepted OVER to the plane that
//! > serves it with EVERY header the client sent, because the emulator verifies the caller's
//! > SigV4 signature on that leg and a signature covers exactly the headers the client named in
//! > it — so a leg that dropped one of them can admit no correctly signed caller. And the
//! > endpoint gates nothing on `Origin`: `FunctionUrlConfig$Cors` selects the
//! > `Access-Control-*` headers an answer carries, which are what a BROWSER enforces with, so a
//! > read no browser classified is served whatever origin it states — carrying the permission
//! > the configuration grants for what was asked, beside the `Vary: Origin` it was computed
//! > from, and carrying none at all where the configuration grants none, which is a 200 either
//! > way.
//!
//! Every row drives a real HTTP/1.1 exchange on the published port of a router that VERIFIES
//! signatures, as the emulator does when it is started with request authentication on, against
//! a function whose deployment package RUNS. The rows differ along what the rule generalises
//! over: whether the request is a preflight, the origin it states (admitted, the second
//! admitted one, not admitted, absent), the method it carries, the method and the headers it
//! asks about, and whether a browser classified it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::function_url_data_plane::{signature_scoped_for, Answer};
use crate::synchronous_invoke_run::package;

/// The control-plane endpoint of this service, which every call below addresses.
const SERVICE_HOST: &str = "lambda.us-east-1.amazonaws.com";

/// The signing name the emulator verifies a request to this service under.
const SIGNING_NAME: &str = "lambda";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime every function below is created with, and the handler its package exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`), which is the
/// principal a signed caller of these endpoints speaks for.
const ACCOUNT: &str = "000000000000";

/// A generous ceiling on one exchange on the published port, so a loaded host still finishes:
/// no row measures how long anything took, only what was answered.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(60);

/// A generous deadline for the function to reach `Active`, which the CLOCK owes: the loop below
/// looks again until it holds rather than waiting a fixed time.
const READY_DEADLINE: Duration = Duration::from_secs(60);

/// How often that loop looks again.
const READY_POLL: Duration = Duration::from_millis(50);

/// The origin both configured URLs below admit by name.
const ADMITTED_ORIGIN: &str = "https://admitted.example";

/// The second origin the configuration names, so the rule is asserted on an entry beside the
/// first one.
const SECOND_ORIGIN: &str = "https://second.example";

/// An origin no configuration below admits.
const OTHER_ORIGIN: &str = "https://other.example";

/// The header the handler sets on every answer it describes, so a row answered by the FUNCTION
/// is told apart from one the endpoint answered itself.
const BACKEND_HEADER: &str = "x-echo-backend";
/// See [`BACKEND_HEADER`].
const BACKEND_MARKER: &str = "fn-url";

/// The status the handler answers an `OPTIONS` request with, so a preflight that REACHED the
/// function is visible as such.
const HANDLER_OPTIONS_STATUS: u16 = 418;

/// `Cors$AllowOrigins`, as the answer states it.
const ALLOW_ORIGIN: &str = "access-control-allow-origin";
/// `Cors$AllowMethods`, as a preflight's answer states it.
const ALLOW_METHODS: &str = "access-control-allow-methods";
/// `Cors$MaxAge`, as a preflight's answer states it.
const MAX_AGE: &str = "access-control-max-age";
/// `Cors$ExposeHeaders`, as an actual request's answer states it.
const EXPOSE_HEADERS: &str = "access-control-expose-headers";

/// The header an answer names the request fields its own content was computed from in, which a
/// preflight's answer — computed from the origin the request came from — states.
const VARY: &str = "vary";

/// The handler every function below runs: it echoes what the endpoint turned the request into,
/// so a row's answer is the RUN's and says which origin the function was told about.
fn echo_handler() -> String {
    r#"
import json


def lambda_handler(event, context):
    if event["requestContext"]["http"]["method"] == "OPTIONS":
        return {"statusCode": 418, "body": "the function answered this OPTIONS request"}
    return {
        "statusCode": 200,
        "headers": {"content-type": "application/json", "x-echo-backend": "fn-url"},
        "body": json.dumps(
            {
                "path": event["rawPath"],
                "origin": event["headers"].get("origin"),
                "method": event["requestContext"]["http"]["method"],
            }
        ),
    }
"#
    .to_string()
}

/// One service mounted on its own engine, on a router that VERIFIES every request signature —
/// which is what a signature over a client's own `Origin` is observable through at all.
fn authenticating_router(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// One CONTROL-plane call, signed as a client of an authenticating emulator signs one.
async fn control(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let credentialled = signature_scoped_for(
        SIGNING_NAME,
        SERVICE_HOST,
        method,
        uri,
        &payload,
        &[("content-type", "application/json")],
    )
    .await;
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{SERVICE_HOST}{uri}"))
        .header("host", SERVICE_HOST);
    for (name, value) in &credentialled {
        builder = builder.header(name, value);
    }
    let request = builder
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// Create a function whose package RUNS the handler above, and look again until the clock has
/// made it `Active` — the state a function URL serves from.
async fn given_function(router: &MultiServiceRouter, name: &str) {
    let created = control(
        router,
        "POST",
        "/2015-03-31/functions",
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 20,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(&echo_handler())),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "CreateFunction {name:?} must succeed, got {}",
        created.summary()
    );
    let until = Instant::now() + READY_DEADLINE;
    loop {
        let read = control(
            router,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            &Value::Null,
        )
        .await;
        let state = read
            .json()
            .get("State")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if state == "Active" {
            return;
        }
        assert!(
            Instant::now() < until,
            "the function {name:?} must reach Active, last read {}",
            read.summary()
        );
        tokio::time::sleep(READY_POLL).await;
    }
}

/// `CreateFunctionUrlConfig` on `function` with the `Cors` settings `cors` names and the grants
/// that admit a caller of `auth_type` to the endpoint and to the invocation behind it,
/// answering the `FunctionUrl` it published.
async fn given_url(
    router: &MultiServiceRouter,
    function: &str,
    auth_type: &str,
    cors: &Value,
) -> String {
    let created = control(
        router,
        "POST",
        &format!("/2021-10-31/functions/{function}/url"),
        &json!({ "AuthType": auth_type, "Cors": cors }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "CreateFunctionUrlConfig on {function:?} must succeed, got {}",
        created.summary()
    );
    let url = created
        .json()
        .get("FunctionUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "the create must answer a FunctionUrl, got {}",
                created.summary()
            )
        });
    // A request an `AWS_IAM` URL serves speaks for the account that signed it; one a `NONE` URL
    // serves speaks for nobody, so only the wildcard principal can name it.
    let principal = if auth_type == "AWS_IAM" { ACCOUNT } else { "*" };
    for (sid, action) in [
        ("invoke-function-url", "lambda:InvokeFunctionUrl"),
        ("invoke-via-function-url", "lambda:InvokeFunction"),
    ] {
        let granted = control(
            router,
            "POST",
            &format!("/2015-03-31/functions/{function}/policy"),
            &json!({
                "StatementId": sid,
                "Action": action,
                "Principal": principal,
                "FunctionUrlAuthType": auth_type,
            }),
        )
        .await;
        assert_eq!(
            granted.status, 201,
            "AddPermission on {function:?} must succeed, got {}",
            granted.summary()
        );
    }
    url
}

/// The authority a published `FunctionUrl` is reached at, and the path that URL is the base of —
/// a client appends its own path to the value it was handed, so the base of a URL announced at
/// the endpoint's own root is EMPTY.
fn published(url: &str) -> (String, String) {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("the published URL must carry a scheme, got {url:?}"));
    let (authority, base) = rest.split_once('/').unwrap_or((rest, ""));
    let base = base.trim_end_matches('/');
    let base = if base.is_empty() {
        String::new()
    } else {
        format!("/{base}")
    };
    (authority.to_string(), base)
}

/// What one exchange on the published address observed.
struct Served {
    status: u16,
    /// The whole answer as it came off the connection, status line and headers included.
    raw: String,
    /// The body alone.
    body: String,
}

impl Served {
    /// The body as JSON, or `Value::Null` for a body that is none.
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    /// The value the answer carries under `name`, however the header was cased on the wire.
    fn header(&self, name: &str) -> Option<String> {
        self.raw
            .split("\r\n")
            .take_while(|line| !line.is_empty())
            .find_map(|line| {
                let (carried, written) = line.split_once(':')?;
                carried
                    .eq_ignore_ascii_case(name)
                    .then(|| written.trim().to_string())
            })
    }
}

/// Dial the published address and exchange one request on it, as a client handed that endpoint
/// does: a connection in the clear, HTTP/1.1, with the authority it dialled as `Host`.
///
/// Only the PORT is taken from the published authority: the core binds its listeners on loopback
/// (`EMULATOR_BIND_ADDRESS`, `127.0.0.1` by default), so the dial is to this machine.
async fn exchange(
    case: &str,
    authority: &str,
    method: &str,
    target: &str,
    body: &[u8],
    headers: &[(String, String)],
) -> Served {
    let port = authority
        .rsplit(':')
        .next()
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the published address {authority:?} carries no port to dial")
        });
    let mut stream = tokio::time::timeout(
        EXCHANGE_TIMEOUT,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await
    .unwrap_or_else(|_| panic!("case {case:?}: {authority} did not accept a connection"))
    .unwrap_or_else(|error| panic!("case {case:?}: {authority} refused a connection: {error}"));
    let mut request = format!("{method} {target} HTTP/1.1\r\nHost: {authority}\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-length"))
    {
        request.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    request.push_str("connection: close\r\n\r\n");
    let mut wire = request.into_bytes();
    wire.extend_from_slice(body);
    stream
        .write_all(&wire)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the request was not sent: {error}"));
    let mut answered = Vec::new();
    tokio::time::timeout(EXCHANGE_TIMEOUT, stream.read_to_end(&mut answered))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: the published address did not answer in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the answer was not read: {error}"));
    let raw = String::from_utf8_lossy(&answered).to_string();
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: no status line in {raw:?}"));
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_headers, body)| body.to_string())
        .unwrap_or_default();
    Served { status, raw, body }
}

/// The CORS settings both URLs below are configured with: every collection the model declares,
/// so each one's reading is observable on the answers.
fn configured_cors() -> Value {
    json!({
        "AllowOrigins": [ADMITTED_ORIGIN, SECOND_ORIGIN],
        "AllowMethods": ["GET", "POST"],
        "AllowHeaders": ["x-asked"],
        "ExposeHeaders": ["x-echo-backend"],
        "AllowCredentials": true,
        "MaxAge": 600,
    })
}

/// One row: a request a client SIGNS and sends to the published address, and the whole answer
/// the endpoint owes it.
struct Row<'r> {
    case: &'r str,
    method: &'r str,
    /// The path appended to the endpoint the client was handed.
    path: &'r str,
    /// The body it sends, signed with it.
    body: &'r str,
    /// The headers it states and SIGNS beside the signature — the `Origin` among them.
    stated: &'r [(&'r str, &'r str)],
    /// The status the endpoint answers.
    status: u16,
    /// The `Access-Control-Allow-Origin` the answer states, or `None` for an answer that states
    /// none.
    allow_origin: Option<&'r str>,
    /// Whether the answer states that the permission it carries was computed from the request's
    /// `Origin`.
    varies: bool,
    /// Whether the FUNCTION produced the answer.
    ran: bool,
}

/// RULE: a request whose SigV4 signature covers the `Origin` it states is served by the address
/// the function URL was published on — the leg handed to the plane carries every header the
/// client signed — and what the endpoint's own `Cors` settings add to that answer is the
/// permission the configuration grants, never a refusal.
#[tokio::test]
async fn a_signed_cross_origin_client_of_a_function_url_is_served() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = authenticating_router(&engine);
    given_function(&router, "url-signed-origin").await;
    let url = given_url(&router, "url-signed-origin", "AWS_IAM", &configured_cors()).await;
    let (authority, base) = published(&url);

    let admitted = ("origin", ADMITTED_ORIGIN);
    let second = ("origin", SECOND_ORIGIN);
    let other = ("origin", OTHER_ORIGIN);
    let asks_get = ("access-control-request-method", "GET");
    let asks_delete = ("access-control-request-method", "DELETE");
    let asks_listed_header = ("access-control-request-headers", "x-asked");
    let asks_unlisted_header = ("access-control-request-headers", "x-absent");

    let rows: &[Row<'_>] = &[
        Row {
            case: "a preflight from an admitted origin, asking about an admitted method",
            method: "OPTIONS",
            path: "/items",
            body: "",
            stated: &[admitted, asks_get],
            status: 200,
            allow_origin: Some(ADMITTED_ORIGIN),
            varies: true,
            ran: false,
        },
        Row {
            case: "a preflight from the second admitted origin",
            method: "OPTIONS",
            path: "/",
            body: "",
            stated: &[second, asks_get],
            status: 200,
            allow_origin: Some(SECOND_ORIGIN),
            varies: true,
            ran: false,
        },
        Row {
            case: "a preflight from an origin the configuration does not admit",
            method: "OPTIONS",
            path: "/items",
            body: "",
            stated: &[other, asks_get],
            status: 200,
            // No permission at all — and so nothing an origin varies: a browser handed none is
            // what refuses the request that asked.
            allow_origin: None,
            varies: false,
            ran: false,
        },
        Row {
            case: "a preflight asking about a method the configuration does not admit",
            method: "OPTIONS",
            path: "/items",
            body: "",
            stated: &[admitted, asks_delete],
            status: 200,
            // The configuration grants that method nothing, so the answer states no
            // permission at all: the browser that asked is what refuses the request.
            allow_origin: None,
            varies: false,
            ran: false,
        },
        Row {
            case: "a preflight asking to send a header the configuration lists",
            method: "OPTIONS",
            path: "/items",
            body: "",
            stated: &[admitted, asks_get, asks_listed_header],
            status: 200,
            allow_origin: Some(ADMITTED_ORIGIN),
            varies: true,
            ran: false,
        },
        Row {
            case: "a preflight asking to send a header the configuration does not list",
            method: "OPTIONS",
            path: "/items",
            body: "",
            stated: &[admitted, asks_get, asks_unlisted_header],
            status: 200,
            allow_origin: None,
            varies: false,
            ran: false,
        },
        Row {
            case: "an actual read from an admitted origin",
            method: "GET",
            path: "/items?page=2",
            body: "",
            stated: &[admitted],
            status: 200,
            allow_origin: Some(ADMITTED_ORIGIN),
            varies: false,
            ran: true,
        },
        Row {
            case: "an actual read from an origin the configuration does not admit",
            method: "GET",
            path: "/items",
            body: "",
            stated: &[other],
            status: 200,
            allow_origin: None,
            varies: false,
            ran: true,
        },
        Row {
            case: "an actual read stating no origin at all",
            method: "GET",
            path: "/items",
            body: "",
            stated: &[],
            status: 200,
            allow_origin: None,
            varies: false,
            ran: true,
        },
        Row {
            case: "an OPTIONS request of the client's own, which is no preflight",
            method: "OPTIONS",
            path: "/items",
            body: "",
            stated: &[admitted],
            status: HANDLER_OPTIONS_STATUS,
            allow_origin: Some(ADMITTED_ORIGIN),
            varies: false,
            ran: true,
        },
        Row {
            case: "a write from an admitted origin, carrying a body",
            method: "POST",
            path: "/orders",
            body: r#"{"item":"one"}"#,
            stated: &[admitted, ("content-type", "application/json")],
            status: 200,
            allow_origin: Some(ADMITTED_ORIGIN),
            varies: false,
            ran: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let target = format!("{base}{path}", path = row.path);
        let credentialled = signature_scoped_for(
            SIGNING_NAME,
            &authority,
            row.method,
            &target,
            row.body.as_bytes(),
            row.stated,
        )
        .await;
        assert!(
            row.stated.is_empty()
                || credentialled.iter().any(|(name, value)| {
                    name.eq_ignore_ascii_case("authorization") && value.contains(";origin;")
                }),
            "case {case:?}: the row must SIGN the origin it states, got {credentialled:?}"
        );
        let served = exchange(
            case,
            &authority,
            row.method,
            &target,
            row.body.as_bytes(),
            &credentialled,
        )
        .await;
        assert_eq!(
            served.status, row.status,
            "case {case:?}: expected HTTP {}, got {}",
            row.status, served.raw
        );
        let stated = served.header(ALLOW_ORIGIN);
        assert_eq!(
            stated.as_deref(),
            row.allow_origin,
            "case {case:?}: expected {ALLOW_ORIGIN} {:?}, got {stated:?}",
            row.allow_origin
        );
        let varies = served.header(VARY);
        let expected_vary = row.varies.then_some("Origin");
        assert_eq!(
            varies.as_deref(),
            expected_vary,
            "case {case:?}: expected {VARY} {expected_vary:?}, got {varies:?}"
        );
        let answered_by_the_function = served.header(BACKEND_HEADER).as_deref()
            == Some(BACKEND_MARKER)
            || served.status == HANDLER_OPTIONS_STATUS;
        assert_eq!(
            answered_by_the_function, row.ran,
            "case {case:?}: expected the function to have answered == {}, got {}",
            row.ran, served.raw
        );
        if row.ran && row.status != HANDLER_OPTIONS_STATUS {
            let echoed = served.json();
            let told = echoed.get("origin").and_then(Value::as_str);
            let sent = row
                .stated
                .iter()
                .find(|(name, _)| *name == "origin")
                .map(|(_, value)| *value);
            assert_eq!(
                told, sent,
                "case {case:?}: expected the handler to be told the origin {sent:?}, got {}",
                served.body
            );
            assert_eq!(
                echoed.get("method").and_then(Value::as_str),
                Some(row.method),
                "case {case:?}: expected the handler to be told the method {:?}, got {}",
                row.method,
                served.body
            );
        }
    }

    // The permission an admitted preflight states is the configuration's own, read off one of
    // those answers: the collections it holds, beside the origin asserted per row above.
    let preflight = signature_scoped_for(
        SIGNING_NAME,
        &authority,
        "OPTIONS",
        &format!("{base}/items"),
        &[],
        &[admitted, asks_get],
    )
    .await;
    let answered = exchange(
        "the permission an admitted preflight states",
        &authority,
        "OPTIONS",
        &format!("{base}/items"),
        &[],
        &preflight,
    )
    .await;
    for (name, expected) in [
        (ALLOW_METHODS, "GET,POST"),
        (MAX_AGE, "600"),
        (VARY, "Origin"),
    ] {
        let stated = answered.header(name);
        assert_eq!(
            stated.as_deref(),
            Some(expected),
            "case \"the permission an admitted preflight states\": expected {name} {expected:?}, \
             got {stated:?}"
        );
    }
    let exposed = answered.header(EXPOSE_HEADERS);
    assert_eq!(
        exposed, None,
        "case \"the permission an admitted preflight states\": a preflight answers the question \
         it was asked, so it states no exposed headers, got {exposed:?}"
    );
}

/// RULE, the half this emulator decides rather than Lambda, pinned here so the suite cannot be
/// read as having moved it: a request a BROWSER classified is decided by the URL's own
/// `Cors$AllowOrigins` at the address it arrived on — a page the configuration names is served,
/// and one it does not is refused before the function runs.
///
/// The rows are sent unsigned, because a browser signs nothing, against a `NONE` URL — "bypass
/// IAM authentication to create a public endpoint" — so what is observed is the browser check
/// and nothing of authentication.
#[tokio::test]
async fn a_browser_is_decided_by_the_urls_own_cors_settings_at_the_address() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = authenticating_router(&engine);
    given_function(&router, "url-browser-origin").await;
    let url = given_url(&router, "url-browser-origin", "NONE", &configured_cors()).await;
    let (authority, base) = published(&url);

    // (case, the origin the page was loaded from, the status the address answers, whether the
    // function answered)
    let rows: [(&str, &str, u16, bool); 3] = [
        ("a page the configuration names", ADMITTED_ORIGIN, 200, true),
        ("the second page it names", SECOND_ORIGIN, 200, true),
        (
            "a page it does not name",
            OTHER_ORIGIN,
            403,
            false,
        ),
    ];
    for (case, origin, status, ran) in rows {
        let browser_set = vec![
            ("origin".to_string(), origin.to_string()),
            ("sec-fetch-site".to_string(), "cross-site".to_string()),
        ];
        let served = exchange(
            case,
            &authority,
            "GET",
            &format!("{base}/items"),
            &[],
            &browser_set,
        )
        .await;
        assert_eq!(
            served.status, status,
            "case {case:?}: expected HTTP {status}, got {}",
            served.raw
        );
        let answered_by_the_function =
            served.header(BACKEND_HEADER).as_deref() == Some(BACKEND_MARKER);
        assert_eq!(
            answered_by_the_function, ran,
            "case {case:?}: expected the function to have answered == {ran}, got {}",
            served.raw
        );
        if ran {
            let stated = served.header(ALLOW_ORIGIN);
            assert_eq!(
                stated.as_deref(),
                Some(origin),
                "case {case:?}: expected {ALLOW_ORIGIN} {origin:?}, got {stated:?}"
            );
        }
    }
}
