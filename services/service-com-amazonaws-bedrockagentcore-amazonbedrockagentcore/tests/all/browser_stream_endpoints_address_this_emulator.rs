// SPDX-License-Identifier: CC0-1.0

//! WHERE a browser session's stream endpoints are addressed, driven end to end over the wire.
//!
//! THE RULE under test:
//!
//! > `AutomationStream$streamEndpoint` is the endpoint a client "establish[es] a WebSocket
//! > connection to … for sending commands and receiving responses" and
//! > `LiveViewStream$streamEndpoint` the one it connects to "to receive visual updates"
//! > (`smithy_query(query="shape",shape="AutomationStream,LiveViewStream")`), so both are
//! > DIALLED: each carries the address this emulator announces a STORED address of its OWN at
//! > for the request being served — the emulator's own endpoint that request reached, port
//! > included, where this process answers on that host, since a client configured with one local
//! > endpoint resolves nothing else; else the address this process is SERVED at (the authority of
//! > the base `OperationContext::endpoint` reports); else the base an emulator served on no port
//! > at all reports, a host nothing resolves. Beneath that authority the layout is the session's
//! > own path, with the `wss` automation scheme and the `https` live-view scheme. A name AWS
//! > serves is never announced: it resolves at genuine AWS infrastructure rather than here. Nor
//! > is an address this process does not answer on: the endpoint is persisted on the session and
//! > dialled by readers that did not start it.
//!
//! The rows span what the rule generalises over: the base this emulator is served at (the
//! loopback socket the core binds, another loopback address and port, the bracketed IPv6
//! loopback socket, the name RFC 6761 reserves for that interface, a base carrying no port, and
//! no base at all), crossed with the endpoint the calling client states it reached — one of AWS's
//! own hosts, another service's endpoint host, this emulator's own socket, an address this process
//! does not answer on, no host at all, and a stated value that is no host — because only an
//! endpoint this process answers on is an address the client that stated it, or a later reader of
//! the session, can dial a stream at.
//!
//! Each row starts a session, reads it back through `GetBrowserSession` from three different
//! endpoints and patches its stream through `UpdateBrowserStream`, since all three operations
//! report a `BrowserSessionStream` and none of them may announce a different authority than the
//! start materialised.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

/// The browser tool the service itself provides, held by every account without anything
/// creating it (source: `smithy_query(query="shape",shape="BrowserId")` on the control plane's
/// model, whose pattern reserves this id as its first alternative).
const SYSTEM_BROWSER: &str = "aws.browser.v1";

/// This service's `endpointPrefix`, which the credential scope of every call below is signed
/// for (source: `smithy_query(query="service_info")` on this service's model).
const ENDPOINT_PREFIX: &str = "bedrock-agentcore";

/// `BrowserStreamEndpoint`'s published bounds, which both stream endpoints target (source:
/// `smithy_query(query="shape",shape="BrowserStreamEndpoint")`, length 10..512).
const ENDPOINT_MIN_LEN: usize = 10;
const ENDPOINT_MAX_LEN: usize = 512;

/// The Region every call below is signed for.
const SIGNED_REGION: &str = "us-west-2";

/// The host of the base an emulator served on NO port at all reports for itself
/// (`smithy_server_runtime::UNSERVED_URL_BASE`, a name RFC 6761 reserves so that nothing
/// resolves it), which is the authority such a deployment announces.
const UNSERVED_HOST: &str = "emulator.invalid";

/// One row: the base this emulator is served at, the endpoint the calling client states it
/// reached, and the authority both stream endpoints are then addressed on — spelled out per row
/// rather than recomputed from the implementation's own reading.
struct AddressedAt {
    case: &'static str,
    /// The base the emulator reports as its own endpoint, or `None` for a process served on no
    /// port at all, which reports the unserved base.
    base: Option<&'static str>,
    /// The authority the calling client states, or `None` for a client that states none.
    stated: Option<&'static str>,
    /// The authority both stream endpoints carry.
    published: &'static str,
}

fn addressed_cases() -> Vec<AddressedAt> {
    vec![
        AddressedAt {
            case: "served on the loopback socket the core binds, stating one of AWS's own hosts",
            base: Some("https://127.0.0.1:9297"),
            stated: Some("bedrock-agentcore.us-west-2.amazonaws.com"),
            published: "127.0.0.1:9297",
        },
        AddressedAt {
            // The client dialled this process itself: the very address it is already talking to
            // is the one it can dial a stream at, port included, whatever port this process
            // reports as its own base.
            case: "served on the loopback socket, stating this emulator's own socket",
            base: Some("https://127.0.0.1:9297"),
            stated: Some("127.0.0.1:44003"),
            published: "127.0.0.1:44003",
        },
        AddressedAt {
            case: "served on the loopback socket, stating another service's endpoint host",
            base: Some("https://127.0.0.1:9297"),
            stated: Some("s3.us-west-2.amazonaws.com"),
            published: "127.0.0.1:9297",
        },
        AddressedAt {
            case: "served on the loopback socket, stating no host at all",
            base: Some("https://127.0.0.1:9297"),
            stated: None,
            published: "127.0.0.1:9297",
        },
        AddressedAt {
            // A value that is no host settles nothing about where this process is reached, so
            // the address it is served at stands.
            case: "served on the loopback socket, stating a value that is no host",
            base: Some("https://127.0.0.1:9297"),
            stated: Some("not a host"),
            published: "127.0.0.1:9297",
        },
        AddressedAt {
            // The address a caller would otherwise have the next reader of this session dial: an
            // address shaped like a host, naming no service, and no interface this process
            // answers on — so it is not what the session's streams are stored on.
            case: "served on the loopback socket, stating the address this process is not on",
            base: Some("https://127.0.0.1:9297"),
            stated: Some("203.0.113.5"),
            published: "127.0.0.1:9297",
        },
        AddressedAt {
            case: "served on the loopback socket, stating a routable address and port",
            base: Some("https://127.0.0.1:9297"),
            stated: Some("10.0.0.7:38201"),
            published: "127.0.0.1:9297",
        },
        AddressedAt {
            // Another address of the same interface on a port a client cannot predict: the port
            // is kept, because that is the half of the address a client cannot assume.
            case: "served on another loopback address and port, stating no host",
            base: Some("https://127.3.2.1:34427"),
            stated: None,
            published: "127.3.2.1:34427",
        },
        AddressedAt {
            case: "served on the bracketed IPv6 loopback socket, stating that same socket",
            base: Some("https://[::1]:38001"),
            stated: Some("[::1]:38001"),
            published: "[::1]:38001",
        },
        AddressedAt {
            case: "served under the name RFC 6761 reserves for that interface",
            base: Some("https://localhost:41125"),
            stated: Some("bedrock-agentcore.us-west-2.amazonaws.com"),
            published: "localhost:41125",
        },
        AddressedAt {
            // `https` fixes the port at 443, so the authority carries none either rather than
            // one invented for it.
            case: "served on the loopback interface with no port stated",
            base: Some("https://127.0.0.1"),
            stated: None,
            published: "127.0.0.1",
        },
        AddressedAt {
            case: "served at no address, stating this emulator's own socket",
            base: None,
            stated: Some("127.0.0.1:44003"),
            published: "127.0.0.1:44003",
        },
        AddressedAt {
            case: "served at no address, stating one of AWS's own hosts",
            base: None,
            stated: Some("bedrock-agentcore.us-west-2.amazonaws.com"),
            published: UNSERVED_HOST,
        },
        AddressedAt {
            case: "served at no address, stating no host at all",
            base: None,
            stated: None,
            published: UNSERVED_HOST,
        },
    ]
}

/// The endpoints a READER states it reached, none of which may move the endpoints the start
/// materialised: one of AWS's own hosts, this emulator's own socket, and no host at all.
const READER_HOSTS: [Option<&str>; 3] = [
    Some("bedrock-agentcore.us-west-2.amazonaws.com"),
    Some("127.0.0.1:34571"),
    None,
];

/// One emulator served at `base`, with the AgentCore CONTROL plane mounted beside this service
/// because it owns the browsers a session runs on.
fn emulator_served_at(base: Option<&str>) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope still
    // routes each request to this service.
    router.set_request_authentication(false);
    if let Some(base) = base {
        router.set_url_base(
            smithy_server_runtime::EndpointUrl::parse(base).expect("the base URL must parse"),
        );
    }
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// Send one request, stating `host` as the endpoint the client reached, and answer the status
/// and parsed body.
async fn send_addressed(
    router: &MultiServiceRouter,
    host: Option<&str>,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let mut builder = http::Request::builder()
        .method(method)
        .uri(path)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{SIGNED_REGION}/{ENDPOINT_PREFIX}/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json");
    if let Some(host) = host {
        builder = builder.header("host", host);
    }
    let request = builder.body(payload).expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The string at `pointer` of `body`, or a panic naming the case.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Assert the two stream endpoints of `body` are the session's own paths on `authority`, with
/// the scheme each stream is connected over, and inside the modelled endpoint length.
fn assert_streams_on(case: &str, body: &Value, authority: &str, session_id: &str) {
    let session_path = format!("browser-streams/{SYSTEM_BROWSER}/sessions/{session_id}");
    for (stream, pointer, expected) in [
        (
            "automationStream",
            "/streams/automationStream/streamEndpoint",
            format!("wss://{authority}/{session_path}/automation"),
        ),
        (
            "liveViewStream",
            "/streams/liveViewStream/streamEndpoint",
            format!("https://{authority}/{session_path}/live-view"),
        ),
    ] {
        let reported = text(case, body, pointer);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the {stream} endpoint {expected:?}, got {reported:?}"
        );
        let length = reported.chars().count();
        assert!(
            (ENDPOINT_MIN_LEN..=ENDPOINT_MAX_LEN).contains(&length),
            "case {case:?}: expected the {stream} endpoint within \
             {ENDPOINT_MIN_LEN}..{ENDPOINT_MAX_LEN} characters, got {length} in {reported:?}"
        );
    }
}

#[tokio::test]
async fn every_stream_endpoint_is_addressed_on_an_endpoint_of_this_emulators_own() {
    for row in addressed_cases() {
        let case = format!("{}, stating {:?}", row.case, row.stated);
        let router = emulator_served_at(row.base);
        let (status, started) = send_addressed(
            &router,
            row.stated,
            "PUT",
            &format!("/browsers/{SYSTEM_BROWSER}/sessions/start"),
            Some(json!({"sessionTimeoutSeconds": 600})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from StartBrowserSession, got {status} {started}"
        );
        let session_id = text(&case, &started, "/sessionId");
        assert_streams_on(
            &format!("{case}: StartBrowserSession"),
            &started,
            row.published,
            &session_id,
        );

        // The reader reports the endpoints the start materialised, whatever endpoint the
        // read itself is addressed at: the record is what it answers.
        for reader in READER_HOSTS {
            let (status, read) = send_addressed(
                &router,
                reader,
                "GET",
                &format!("/browsers/{SYSTEM_BROWSER}/sessions/get?sessionId={session_id}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetBrowserSession, got {status} {read}"
            );
            assert_streams_on(
                &format!("{case}: GetBrowserSession read at {reader:?}"),
                &read,
                row.published,
                &session_id,
            );
        }

        // The third operation that carries a `BrowserSessionStream` announces the same
        // authority: moving the automation stream's status moves no address.
        let (status, updated) = send_addressed(
            &router,
            row.stated,
            "PUT",
            &format!("/browsers/{SYSTEM_BROWSER}/sessions/streams/update?sessionId={session_id}"),
            Some(json!({"streamUpdate": {"automationStreamUpdate": {"streamStatus": "DISABLED"}}})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateBrowserStream, got {status} {updated}"
        );
        assert_streams_on(
            &format!("{case}: UpdateBrowserStream"),
            &updated,
            row.published,
            &session_id,
        );
    }
}

#[tokio::test]
async fn no_stream_endpoint_is_addressed_on_a_host_aws_serves() {
    // The one authority that is never announced, stated however a caller states it: a host under
    // a zone AWS publishes its own endpoints in resolves at genuine AWS infrastructure rather
    // than at this process, so a client that dialled such an address would leave the emulated
    // environment carrying the credential it holds.
    for stated in [
        Some("bedrock-agentcore.us-west-2.amazonaws.com"),
        Some("bedrock-agentcore.eu-central-1.amazonaws.com"),
        Some("bedrock-agentcore.us-west-2.api.aws"),
        Some("bedrock-agentcore.us-west-2.on.aws"),
        Some("bedrock-agentcore.cn-north-1.amazonaws.com.cn"),
        None,
    ] {
        let case = format!("stating {stated:?}");
        let router = emulator_served_at(Some("https://127.0.0.1:9297"));
        let (status, started) = send_addressed(
            &router,
            stated,
            "PUT",
            &format!("/browsers/{SYSTEM_BROWSER}/sessions/start"),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from StartBrowserSession, got {status} {started}"
        );
        let session_id = text(&case, &started, "/sessionId");
        assert_streams_on(&case, &started, "127.0.0.1:9297", &session_id);
    }
}
