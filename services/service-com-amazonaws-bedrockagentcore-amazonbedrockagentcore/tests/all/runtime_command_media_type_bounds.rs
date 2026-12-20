// SPDX-License-Identifier: CC0-1.0

//! The LENGTH a media type of a runtime command invocation is admitted at.
//!
//! THE RULE under test: the media types an invocation states — what its body is in
//! (`Content-Type`) and what it will read the answer in (`Accept`) — are the HTTP exchange's
//! own metadata, carried in the header fields HTTP defines for them, and the command is
//! performed whatever length the caller's header value has: the `@length` the model declares
//! on the members bound to those two headers is NOT applied to a request, while every other
//! member of the operation — the session id, the trace context, the account and the body — is
//! held to its own. A served invocation answers HTTP 200 with the
//! `application/vnd.amazon.eventstream` body, the session the command ran in echoed in
//! `X-Amzn-Bedrock-AgentCore-Runtime-Session-Id`, and the events the command really produced:
//! `contentStart`, then one `contentDelta` per stream it wrote to, then `contentStop`.
//!
//! The bound is the model's (source: `smithy_query(query="operation",
//! operation="InvokeAgentRuntimeCommand")`): `contentType` -> `@httpHeader("Content-Type")`
//! and `accept` -> `@httpHeader("Accept")`, both targeting `MimeType` with `@length` 1..256,
//! beside `runtimeSessionId` -> `@httpHeader("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id")`
//! with `@length` 33..256 and `tracestate` with `@length` 0..512.
//!
//! The rows span what the rule generalises over: WHICH of the two headers carries the media
//! type (either, or both at once), its LENGTH (the declared minimum, one below it, the
//! declared maximum, one past it, and far past it) and its FORM (a parameterised vendor media
//! type padded out to the length, not a run of one letter).
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the route, the status, the `vnd.amazon.eventstream` framing and the `restJson1` error
//! bodies are exercised — not just the handler function.

use aws_smithy_eventstream::frame::read_message_from;
use aws_smithy_types::event_stream::HeaderValue;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The media type an event-stream body carries.
const EVENT_STREAM: &str = "application/vnd.amazon.eventstream";

/// The header the session a command runs in travels in, on the request and on the response.
const SESSION_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id";

/// The `AgentManagedRuntimeType` the deployment below names.
const PYTHON_RUNTIME: &str = "PYTHON_3_12";

/// The role the created runtime carries, inside `RoleArn`'s own pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRuntimeRole";

/// The maximum the model declares for `contentType` and `accept`.
const MEDIA_TYPE_MAXIMUM: usize = 256;

/// The maximum the model declares for `runtimeSessionId`, the header-bound member whose own
/// bound this operation DOES apply.
const SESSION_ID_MAXIMUM: usize = 256;

/// One HTTP exchange.
struct Call {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Call {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> String {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }

    fn media_type(&self) -> String {
        self.header("content-type")
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    }

    /// The modelled error code of a refusal: the `x-amzn-errortype` header `restJson1` sets,
    /// else the body's own `__type`.
    fn error_code(&self) -> String {
        let header = self.header("x-amzn-errortype");
        let code = if header.is_empty() {
            self.json()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            header
        };
        code.rsplit(['#', '/']).next().unwrap_or_default().to_string()
    }

    fn message(&self) -> String {
        self.json()
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator: the runtime DATA plane under test plus the CONTROL plane that owns agent
/// runtimes, over one shared engine, exactly as the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Send one request to either plane; the SigV4 credential scope is what routes it, and the
/// HOST is what separates the two planes that share this signing name.
async fn send(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> Call {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        );
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(request.body(payload).expect("build the request"))
        .await;
    let (parts, body) = response.into_parts();
    Call {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// `PUT /runtimes/` on the CONTROL plane — `CreateAgentRuntime` — and the ARN it minted.
async fn create_runtime(router: &MultiServiceRouter, name: &str) -> String {
    let created = send(
        router,
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/runtimes/",
        &[("content-type", "application/json")],
        Some(json!({
            "agentRuntimeName": name,
            "roleArn": ROLE_ARN,
            "agentRuntimeArtifact": {
                "codeConfiguration": {
                    "code": {"s3": {"bucket": "agent-code", "prefix": "probe/"}},
                    "runtime": PYTHON_RUNTIME,
                    "entryPoint": ["main.py"],
                }
            },
            "networkConfiguration": {"networkMode": "PUBLIC"},
        })),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "setup: CreateAgentRuntime({name:?}) must be accepted, got {} with {:?}",
        created.status,
        created.json()
    );
    created.json()["agentRuntimeArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("setup: CreateAgentRuntime answered no ARN: {:?}", created.json())
        })
        .to_string()
}

/// `POST /runtimes/{agentRuntimeArn}/commands` on the DATA plane, with the media-type headers
/// the row states.
async fn invoke_command(
    router: &MultiServiceRouter,
    agent_runtime_arn: &str,
    session: &str,
    content_type: &str,
    accept: &str,
    command: &str,
) -> Call {
    send(
        router,
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &format!("/runtimes/{}/commands", label(agent_runtime_arn)),
        &[
            ("content-type", content_type),
            ("accept", accept),
            (SESSION_HEADER, session),
        ],
        Some(json!({ "command": command })),
    )
    .await
}

/// A media type of exactly `length` characters: a vendor type whose SUBTYPE is padded out to
/// the length, so the value under test is a media type a client really sends rather than a run
/// of one letter. Below the shortest such type it is the leading characters of one, and the
/// empty value for a length of none.
fn media_type_of(length: usize) -> String {
    const PREFIX: &str = "application/vnd.agentcore.";
    const SUFFIX: &str = "+json";
    if length <= PREFIX.len() + SUFFIX.len() {
        return PREFIX.chars().chain(SUFFIX.chars()).take(length).collect();
    }
    let padding = length - PREFIX.len() - SUFFIX.len();
    format!("{PREFIX}{}{SUFFIX}", "p".repeat(padding))
}

/// The event types and the member names the chunks of a served command carry, as the frames
/// decode: `(the event type of every frame, the union of the member names the chunks hold)`.
fn streamed(case: &str, body: &[u8]) -> (Vec<String>, BTreeSet<String>) {
    let mut buffer = bytes::Bytes::copy_from_slice(body);
    let mut types: Vec<String> = Vec::new();
    let mut members: BTreeSet<String> = BTreeSet::new();
    while !buffer.is_empty() {
        let message = read_message_from(&mut buffer).unwrap_or_else(|error| {
            panic!("case {case:?}: the body must decode as event-stream frames: {error}")
        });
        let header = |name: &str| {
            message
                .headers()
                .iter()
                .find(|header| header.name().as_str() == name)
                .map(|header| match header.value() {
                    HeaderValue::String(value) => value.as_str().to_string(),
                    other => format!("{other:?}"),
                })
        };
        assert_eq!(
            header(":message-type").as_deref(),
            Some("event"),
            "case {case:?}: a response frame must be an event, got {:?}",
            header(":message-type")
        );
        let event_type = header(":event-type")
            .unwrap_or_else(|| panic!("case {case:?}: a response frame named no :event-type"));
        let payload: Value = serde_json::from_slice(message.payload()).unwrap_or_else(|error| {
            panic!("case {case:?}: the {event_type} payload must be JSON: {error}")
        });
        if let Some(object) = payload.as_object() {
            members.extend(object.keys().cloned());
        }
        types.push(event_type);
    }
    (types, members)
}

/// One row: the lengths the two media types arrive with.
struct Row {
    case: &'static str,
    content_type_length: usize,
    accept_length: usize,
}

/// A media type at, below, past and far past the bound the model declares for it is ADMITTED:
/// the command is performed and the invocation is answered with its event stream, whichever of
/// the two headers carries it.
#[tokio::test]
async fn a_media_type_outside_the_modelled_bound_is_served() {
    let router = emulator();
    let runtime = create_runtime(&router, "mediaTypeProbe").await;

    let rows = [
        Row {
            case: "both media types at the declared maximum",
            content_type_length: MEDIA_TYPE_MAXIMUM,
            accept_length: MEDIA_TYPE_MAXIMUM,
        },
        Row {
            case: "the content type one character past the maximum",
            content_type_length: MEDIA_TYPE_MAXIMUM + 1,
            accept_length: 16,
        },
        Row {
            case: "the accept one character past the maximum",
            content_type_length: 16,
            accept_length: MEDIA_TYPE_MAXIMUM + 1,
        },
        Row {
            case: "both media types far past the maximum",
            content_type_length: 8 * MEDIA_TYPE_MAXIMUM,
            accept_length: 4 * MEDIA_TYPE_MAXIMUM,
        },
        Row {
            case: "both media types at the declared minimum",
            content_type_length: 1,
            accept_length: 1,
        },
        Row {
            case: "an accept below the declared minimum",
            content_type_length: 32,
            accept_length: 0,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            content_type_length,
            accept_length,
        } = row;
        let content_type = media_type_of(content_type_length);
        let accept = media_type_of(accept_length);
        // One session per row, so what a row is answered is its own command's doing.
        // `SessionType` is 33..256 characters.
        let session = format!("media-type-probe-session-{index:0>12}");

        let call = invoke_command(
            &router,
            &runtime,
            &session,
            &content_type,
            &accept,
            // A command that writes to neither stream, so the events the answer carries are
            // the two that open and close the content and nothing else.
            "true",
        )
        .await;

        assert_eq!(
            call.status,
            200,
            "case {case:?}: expected HTTP 200 for a content type of {content_type_length} and an \
             accept of {accept_length} characters, got {} with {:?}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.media_type(),
            EVENT_STREAM,
            "case {case:?}: expected an event-stream body, got {:?}",
            call.header("content-type")
        );
        assert_eq!(
            call.header(SESSION_HEADER),
            session,
            "case {case:?}: expected the session the command ran in to be echoed, got {:?}",
            call.header(SESSION_HEADER)
        );

        let (types, members) = streamed(case, &call.body);
        assert!(
            types.iter().all(|event| event == "chunk"),
            "case {case:?}: every frame of a served command is a chunk, got {types:?}"
        );
        let expected: BTreeSet<String> = ["contentStart".to_string(), "contentStop".to_string()]
            .into_iter()
            .collect();
        assert_eq!(
            members, expected,
            "case {case:?}: a command that wrote to neither stream carries only the events that \
             open and close the content, got {members:?}"
        );
    }
}

/// What a command DID write still travels as an increment, so the admitted media type changes
/// nothing about the events an invocation carries.
#[tokio::test]
async fn an_oversized_media_type_still_streams_what_the_command_wrote() {
    let router = emulator();
    let runtime = create_runtime(&router, "mediaTypeOutputProbe").await;

    let call = invoke_command(
        &router,
        &runtime,
        "media-type-output-session-012345678",
        &media_type_of(MEDIA_TYPE_MAXIMUM + 1),
        &media_type_of(MEDIA_TYPE_MAXIMUM + 1),
        "echo written-by-the-command",
    )
    .await;
    assert_eq!(
        call.status,
        200,
        "expected HTTP 200, got {} with {:?}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    let (_, members) = streamed("a command that wrote to standard output", &call.body);
    let expected: BTreeSet<String> = [
        "contentStart".to_string(),
        "contentDelta".to_string(),
        "contentStop".to_string(),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        members, expected,
        "case \"a command that wrote to standard output\": expected the increment beside the two \
         events that open and close the content, got {members:?}"
    );
}

/// The media types are the ONLY members whose declared length this operation does not apply: a
/// header-bound member with a bound of its own is still refused past it, with the modelled
/// `ValidationException` naming that member — and a request breaking both is refused on the
/// applied one alone.
#[tokio::test]
async fn another_header_bound_member_is_still_held_to_its_own_length() {
    let router = emulator();
    let runtime = create_runtime(&router, "mediaTypeScopeProbe").await;

    // (case, the session id the request carries, the content type it carries, the member the
    //  refusal must name)
    let rows: [(&str, String, String, &str); 2] = [
        (
            "a session id one character past its maximum",
            "s".repeat(SESSION_ID_MAXIMUM + 1),
            media_type_of(16),
            "runtimeSessionId",
        ),
        (
            "a session id past its maximum beside a media type past its own",
            "s".repeat(SESSION_ID_MAXIMUM + 1),
            media_type_of(MEDIA_TYPE_MAXIMUM + 1),
            "runtimeSessionId",
        ),
    ];

    for (case, session, content_type, member) in rows {
        let call = invoke_command(
            &router,
            &runtime,
            &session,
            &content_type,
            &media_type_of(16),
            "true",
        )
        .await;
        assert_eq!(
            call.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            call.status,
            call.json()
        );
        assert_eq!(
            call.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?} with {:?}",
            call.error_code(),
            call.json()
        );
        let message = call.message();
        assert!(
            message.contains(&format!("'{member}'")),
            "case {case:?}: the refusal must state the member {member:?}, got {message:?}"
        );
        assert!(
            !message.contains("contentType") && !message.contains("accept"),
            "case {case:?}: the refusal must state nothing about the media types, got {message:?}"
        );
    }
}
