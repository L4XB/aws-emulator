// SPDX-License-Identifier: CC0-1.0

//! The viewport a browser session RUNS with, and the screen its actions happen on.
//!
//! THE RULE under test:
//!
//! > `StartBrowserSession$viewPort` is optional and "if not specified, Amazon Bedrock
//! > AgentCore uses a default viewport size"
//! > (`smithy_query(query="operation",operation="StartBrowserSession")`), so a session always
//! > runs with a viewport: the one the start asked for, and otherwise the SERVICE's own default
//! > — one fixed pair, the same for every session started without one, inside `ViewPort`'s
//! > published ranges (`smithy_query(query="shape",shape="ViewPort")`, width 320..3840, height
//! > 240..2160). That effective viewport is what `GetBrowserSession` reports for the session and
//! > the screen every `InvokeBrowser` action is performed against, so the reported viewport and
//! > the rendered surface are one value.
//!
//! The rows span what the rule generalises over: a start that names no viewport at all (twice,
//! since what else the request carries changes nothing), both published bounds of the two
//! dimensions, a pair between them, and the service's default pair asked for explicitly — which
//! a session must run with because it was asked for, not because it is the default.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

/// The browser tool the service itself provides, held by every account without anything
/// creating it (source: `smithy_query(query="shape",shape="BrowserId")` on the control plane's
/// model, whose pattern reserves this id as its first alternative).
const SYSTEM_BROWSER: &str = "aws.browser.v1";

/// The header `InvokeBrowser` carries the session it acts on in (source:
/// `smithy_query(query="operation",operation="InvokeBrowser")`).
const BROWSER_SESSION_HEADER: &str = "x-amzn-browser-session-id";

/// The SERVICE's default viewport: the size a session started with no `viewPort` runs with and
/// reports. AWS documents that a default is used without spelling the pair out in prose, and the
/// pair is a fixed service constant rather than anything one session or one process chooses.
const DEFAULT_VIEWPORT_WIDTH: i64 = 1_456;
const DEFAULT_VIEWPORT_HEIGHT: i64 = 819;

/// `ViewPort`'s published ranges, which every viewport a session runs with lies inside (source:
/// `smithy_query(query="shape",shape="ViewPort")`, width 320..3840, height 240..2160).
const MIN_VIEWPORT_WIDTH: i64 = 320;
const MAX_VIEWPORT_WIDTH: i64 = 3_840;
const MIN_VIEWPORT_HEIGHT: i64 = 240;
const MAX_VIEWPORT_HEIGHT: i64 = 2_160;

/// The PNG signature every encoded screenshot starts with.
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// The emulator, with request authentication off so a test signs nothing. The AgentCore CONTROL
/// plane is mounted beside this service because it owns the browsers a session runs on.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// Send one request and answer its status, parsed body and response headers.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://bedrock-agentcore.us-east-1.amazonaws.com{path}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(payload).expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Start one session on the system browser with `request` and answer its `sessionId`.
async fn started_session(case: &str, router: &MultiServiceRouter, request: Value) -> String {
    let (status, started) = dispatch(
        router,
        "PUT",
        &format!("/browsers/{SYSTEM_BROWSER}/sessions/start"),
        Some(request),
        &[],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from StartBrowserSession, got {status} with {started}"
    );
    started
        .pointer("/sessionId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted sessionId, got {started}"))
        .to_string()
}

/// Read one session back and answer the body `GetBrowserSession` reported.
async fn read_session(case: &str, router: &MultiServiceRouter, session_id: &str) -> Value {
    let (status, read) = dispatch(
        router,
        "GET",
        &format!("/browsers/{SYSTEM_BROWSER}/sessions/get?sessionId={session_id}"),
        None,
        &[],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetBrowserSession, got {status} with {read}"
    );
    read
}

/// The number at `pointer` of `body`, or a panic naming the case.
fn number(case: &str, body: &Value, pointer: &str) -> i64 {
    body.pointer(pointer)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: expected a number at {pointer}, got {body}"))
}

/// Perform one OS-level action on a session and answer the `BrowserActionResult` member the 200
/// carries for it.
async fn invoke(
    case: &str,
    router: &MultiServiceRouter,
    session_id: &str,
    action: &str,
    body: Value,
) -> Value {
    let (status, answered) = dispatch(
        router,
        "POST",
        &format!("/browsers/{SYSTEM_BROWSER}/sessions/invoke"),
        Some(json!({"action": {action: body}})),
        &[(BROWSER_SESSION_HEADER, session_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from InvokeBrowser, got {status} with {answered}"
    );
    answered
        .pointer(&format!("/result/{action}"))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {action} result, got {answered}"))
}

#[tokio::test]
async fn a_session_runs_with_the_viewport_it_asked_for_or_the_services_default() {
    let router = emulator();

    // (case, the start's body, the width the session runs with, the height)
    let cases: Vec<(&str, Value, i64, i64)> = vec![
        (
            "no-viewport-at-all",
            json!({}),
            DEFAULT_VIEWPORT_WIDTH,
            DEFAULT_VIEWPORT_HEIGHT,
        ),
        (
            // What else the start carries settles nothing about the viewport.
            "no-viewport-beside-a-time-to-live",
            json!({"sessionTimeoutSeconds": 600, "name": "viewport_case"}),
            DEFAULT_VIEWPORT_WIDTH,
            DEFAULT_VIEWPORT_HEIGHT,
        ),
        (
            "the-smallest-published-viewport",
            json!({"viewPort": {"width": MIN_VIEWPORT_WIDTH, "height": MIN_VIEWPORT_HEIGHT}}),
            MIN_VIEWPORT_WIDTH,
            MIN_VIEWPORT_HEIGHT,
        ),
        (
            "a-viewport-between-the-published-bounds",
            json!({"viewPort": {"width": 800, "height": 600}}),
            800,
            600,
        ),
        (
            // Asked for, so the session runs with it because the request named it.
            "the-default-pair-asked-for-explicitly",
            json!({"viewPort": {
                "width": DEFAULT_VIEWPORT_WIDTH, "height": DEFAULT_VIEWPORT_HEIGHT
            }}),
            DEFAULT_VIEWPORT_WIDTH,
            DEFAULT_VIEWPORT_HEIGHT,
        ),
        (
            "the-largest-published-viewport",
            json!({"viewPort": {"width": MAX_VIEWPORT_WIDTH, "height": MAX_VIEWPORT_HEIGHT}}),
            MAX_VIEWPORT_WIDTH,
            MAX_VIEWPORT_HEIGHT,
        ),
    ];

    for (case, request, width, height) in cases {
        let session_id = started_session(case, &router, request).await;
        let read = read_session(case, &router, &session_id).await;
        assert_eq!(
            (
                number(case, &read, "/viewPort/width"),
                number(case, &read, "/viewPort/height")
            ),
            (width, height),
            "case {case:?}: expected the session to run with {width}x{height}, got {read}"
        );
    }
}

#[tokio::test]
async fn the_default_viewport_is_the_screen_a_session_started_without_one_acts_on() {
    let router = emulator();
    let case = "no-viewport-at-all";
    let session_id = started_session(case, &router, json!({})).await;

    // A screenshot is an image of the session's OWN screen, so a session running with the
    // service's default viewport is screenshotted at exactly that size.
    let screenshot = invoke(case, &router, &session_id, "screenshot", json!({"format": "PNG"})).await;
    assert_eq!(
        screenshot.pointer("/status").and_then(Value::as_str),
        Some("SUCCESS"),
        "case {case:?}: expected a performed screenshot, got {screenshot}"
    );
    let encoded = screenshot
        .pointer("/data")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected image data, got {screenshot}"));
    let image = aws_smithy_types::base64::decode(encoded)
        .unwrap_or_else(|error| panic!("case {case:?}: the data must be base64, got {error}"));
    assert_eq!(
        image.get(..PNG_MAGIC.len()),
        Some(&PNG_MAGIC[..]),
        "case {case:?}: expected the PNG signature, got {:?}",
        image.get(..PNG_MAGIC.len())
    );
    let reader = png::Decoder::new(std::io::Cursor::new(&image))
        .read_info()
        .unwrap_or_else(|error| panic!("case {case:?}: the image must decode, got {error}"));
    let info = reader.info();
    assert_eq!(
        (i64::from(info.width), i64::from(info.height)),
        (DEFAULT_VIEWPORT_WIDTH, DEFAULT_VIEWPORT_HEIGHT),
        "case {case:?}: expected a {DEFAULT_VIEWPORT_WIDTH}x{DEFAULT_VIEWPORT_HEIGHT} image, \
         got {}x{}",
        info.width,
        info.height
    );

    // And the same pair bounds the screen a pointer action is delivered on: the last point
    // STRICTLY INSIDE it is one the session receives an action at, while the frame's own edge and
    // everything past it is not — which the REQUEST is refused for, naming the coordinates it
    // carried and the range they have to lie strictly within.
    let on_screen = invoke(
        case,
        &router,
        &session_id,
        "mouseClick",
        json!({"x": DEFAULT_VIEWPORT_WIDTH - 2, "y": DEFAULT_VIEWPORT_HEIGHT - 2}),
    )
    .await;
    assert_eq!(
        on_screen.pointer("/status").and_then(Value::as_str),
        Some("SUCCESS"),
        "case {case:?}: expected the last point strictly inside the default viewport to be on \
         the screen, got {on_screen}"
    );

    for (point_case, x, y) in [
        ("the-default-viewports-own-edge", DEFAULT_VIEWPORT_WIDTH - 1, 1),
        ("one-past-the-default-width", DEFAULT_VIEWPORT_WIDTH, 1),
        ("one-past-the-default-height", 1, DEFAULT_VIEWPORT_HEIGHT),
        ("the-frames-origin", 0, 0),
    ] {
        let (status, answered) = dispatch(
            &router,
            "POST",
            &format!("/browsers/{SYSTEM_BROWSER}/sessions/invoke"),
            Some(json!({"action": {"mouseClick": {"x": x, "y": y}}})),
            &[(BROWSER_SESSION_HEADER, session_id.as_str())],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {point_case:?}: expected ({x}, {y}) to be refused, got {status} with {answered}"
        );
        let expected = format!(
            "Coordinates (x={x}, y={y}) must be strictly within viewport bounds (1 to {}, 1 to \
             {})",
            DEFAULT_VIEWPORT_WIDTH - 2,
            DEFAULT_VIEWPORT_HEIGHT - 2
        );
        assert_eq!(
            answered.pointer("/message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {point_case:?}: expected {expected:?}, got {answered}"
        );
    }
}
