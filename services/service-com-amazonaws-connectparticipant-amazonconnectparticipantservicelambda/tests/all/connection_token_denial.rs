// SPDX-License-Identifier: CC0-1.0

//! Which `AccessDeniedException` text an operation that authenticates a CONNECTION token
//! refuses a bearer value with.
//!
//! The rule these cases assert, one level above the recorded case (one chat, one
//! `SendMessage`):
//!
//! > Where an operation's credential is a connection token, a value this service holds as a
//! > PARTICIPANT token — the credential for EXCHANGING a connection, which only
//! > `CreateParticipantConnection` takes — is denied by the identity policy in front of the
//! > participant endpoint and is refused `AccessDeniedException` (HTTP 403) with that
//! > denial's own sentence; a value that authenticates no chat at all (one never issued, one
//! > whose chat has ended) is refused with this service's own `Access denied`. Both
//! > sentences are fixed text.
//!
//! The rows span what the rule generalises over: which operation refused (every one that
//! takes a connection token, POST- and GET-bound), which kind of value was presented, and —
//! for a participant token — where the chat it names stands, since the identity policy denies
//! the value for WHAT IT IS before any chat is resolved: never exchanged, exchanged for a
//! live connection, and a chat already ended all carry the same sentence.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_connectparticipant_amazonconnectparticipantservicelambda as participant;
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host the requests address.
const HOST: &str = "participant.connect.us-east-1.amazonaws.com";

/// A SigV4 credential scope naming this service's signing name.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/\
                             execute-api/aws4_request, SignedHeaders=host, Signature=00";

/// The sentence the identity policy in front of the participant endpoint denies with: fixed
/// text in full, carrying nothing of the request.
const EXPLICIT_DENY: &str = "User is not authorized to access this resource with an explicit \
                             deny in an identity-based policy";

/// The sentence this service itself refuses a value that authenticates nothing with.
const ACCESS_DENIED: &str = "Access denied";

/// A `SessionId` is modelled `len 36..36`, so this one passes the boundary and names no
/// authentication session.
const SESSION_ID: &str = "11111111-2222-4333-8444-555555555555";

/// An attachment id of the form this service mints that names no attachment.
const ATTACHMENT_ID: &str = "00000000-0000-4000-8000-000000000000";

/// A router with just this service mounted on one shared engine, plus that engine.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    /// Register the chat a `StartChatContact` would have started for `participant_token`.
    fn start_chat(&self, participant_token: &str) {
        let store = participant::state::service_state(&*self.engine)
            .expect("the connectparticipant store");
        let mut state = store.lock();
        let mut session = participant::state::ChatSession::started(
            participant::state::new_id(),
            participant::state::new_id(),
            Some("sim-customer".to_string()),
            std::time::SystemTime::now() + participant::state::CONNECTION_TOKEN_TTL,
        );
        session.supported_messaging_content_types = vec!["text/plain".to_string()];
        state.register_session(participant_token.to_string(), session);
    }
}

/// A harness with just this service mounted on one shared engine.
fn harness() -> Harness {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(participant::EmulatedService::new(engine.clone()));
    Harness { router, engine }
}

/// Call `path` with `method`, carrying `bearer`, and answer the status, the error shape the
/// answer named and its decoded body.
async fn call(
    harness: &Harness,
    method: &str,
    path: &str,
    bearer: &str,
    body: &Value,
) -> (u16, String, Value) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST)
        .header("content-type", "application/json")
        .header("authorization", AUTHORIZATION)
        .header("x-amz-bearer", bearer);
    if method == "GET" {
        request = request.header("content-length", "0");
    }
    let request = request
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("build the request");
    let response = harness.router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let document = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, error_type, document)
}

/// One operation that authenticates a connection token: how it is addressed, and a request
/// body that passes the boundary so the refusal is the handler's own.
struct Operation {
    name: &'static str,
    method: &'static str,
    path: &'static str,
    body: fn() -> Value,
}

/// Every operation of this service whose credential is a CONNECTION token — each one the
/// rule covers (`smithy_query(query="digest")` lists the whole surface; only
/// `CreateParticipantConnection`, whose credential is the participant token itself, is not
/// here).
fn connection_token_operations() -> Vec<Operation> {
    vec![
        Operation {
            name: "SendMessage",
            method: "POST",
            path: "/participant/message",
            body: || json!({"ContentType": "text/plain", "Content": "hello"}),
        },
        Operation {
            name: "SendEvent",
            method: "POST",
            path: "/participant/event",
            body: || json!({"ContentType": "application/vnd.amazonaws.connect.event.typing"}),
        },
        Operation {
            name: "GetTranscript",
            method: "POST",
            path: "/participant/transcript",
            body: || json!({}),
        },
        Operation {
            name: "DisconnectParticipant",
            method: "POST",
            path: "/participant/disconnect",
            body: || json!({}),
        },
        Operation {
            name: "StartAttachmentUpload",
            method: "POST",
            path: "/participant/start-attachment-upload",
            body: || {
                json!({
                    "ContentType": "text/plain",
                    "AttachmentSizeInBytes": 11,
                    "AttachmentName": "notes.txt",
                    "ClientToken": "denial-start",
                })
            },
        },
        Operation {
            name: "CompleteAttachmentUpload",
            method: "POST",
            path: "/participant/complete-attachment-upload",
            body: || json!({"AttachmentIds": [ATTACHMENT_ID], "ClientToken": "denial-complete"}),
        },
        Operation {
            name: "GetAttachment",
            method: "POST",
            path: "/participant/attachment",
            body: || json!({"AttachmentId": ATTACHMENT_ID}),
        },
        Operation {
            name: "GetAuthenticationUrl",
            method: "POST",
            path: "/participant/authentication-url",
            body: || json!({"SessionId": SESSION_ID, "RedirectUri": "https://example.com/cb"}),
        },
        Operation {
            name: "CancelParticipantAuthentication",
            method: "POST",
            path: "/participant/cancel-authentication",
            body: || json!({"SessionId": SESSION_ID}),
        },
        Operation {
            name: "DescribeView",
            method: "GET",
            path: "/participant/views/a-view-token",
            body: || json!({}),
        },
    ]
}

#[tokio::test]
async fn a_participant_token_presented_as_a_connection_token_carries_the_explicit_deny() {
    let harness = harness();
    // A chat that was STARTED: its participant token is one this service issued, and it has
    // not been exchanged for a connection.
    let participant_token = "participant-token-not-yet-exchanged";
    harness.start_chat(participant_token);

    // A chat that ENDED: the connection token it issued authenticates nobody from then on,
    // and is no participant token either.
    harness.start_chat("participant-token-ended-chat");
    let (status, _, body) = call(
        &harness,
        "POST",
        "/participant/connection",
        "participant-token-ended-chat",
        &json!({"Type": ["CONNECTION_CREDENTIALS"]}),
    )
    .await;
    assert_eq!(status, 200, "CreateParticipantConnection: got {body:?}");
    let ended_token = body["ConnectionCredentials"]["ConnectionToken"]
        .as_str()
        .unwrap_or_else(|| panic!("no ConnectionToken: {body:?}"))
        .to_string();
    let (status, _, body) = call(
        &harness,
        "POST",
        "/participant/disconnect",
        &ended_token,
        &json!({}),
    )
    .await;
    assert_eq!(status, 200, "DisconnectParticipant: got {body:?}");

    // A chat that is LIVE and whose participant token has already been exchanged: the
    // connection token that exchange minted authenticates this chat's calls, and the
    // participant token still authenticates none of them.
    let exchanged_participant_token = "participant-token-exchanged-live";
    harness.start_chat(exchanged_participant_token);
    let (status, _, body) = call(
        &harness,
        "POST",
        "/participant/connection",
        exchanged_participant_token,
        &json!({"Type": ["CONNECTION_CREDENTIALS"]}),
    )
    .await;
    assert_eq!(status, 200, "CreateParticipantConnection: got {body:?}");
    let live_token = body["ConnectionCredentials"]["ConnectionToken"]
        .as_str()
        .unwrap_or_else(|| panic!("no ConnectionToken: {body:?}"))
        .to_string();

    // The rows span the kinds of value a bearer header can carry, each with the sentence it
    // is refused with: a participant token carries the identity policy's denial whatever
    // became of its chat, and a value that authenticates no chat carries this service's own.
    let values: &[(&str, &str, &str)] = &[
        (
            "a participant token this service issued",
            participant_token,
            EXPLICIT_DENY,
        ),
        (
            "a participant token already exchanged for a live connection",
            exchanged_participant_token,
            EXPLICIT_DENY,
        ),
        (
            "a participant token whose chat has ended",
            "participant-token-ended-chat",
            EXPLICIT_DENY,
        ),
        (
            "a value this service never issued",
            "no-such-token",
            ACCESS_DENIED,
        ),
        (
            "a connection token whose chat has ended",
            &ended_token,
            ACCESS_DENIED,
        ),
    ];
    for operation in connection_token_operations() {
        for (value_case, bearer, expected) in values {
            let case = format!("{} with {value_case}", operation.name);
            let (status, error_type, document) = call(
                &harness,
                operation.method,
                operation.path,
                bearer,
                &(operation.body)(),
            )
            .await;
            assert_eq!(
                status, 403,
                "case {case:?}: expected HTTP 403, got {status} and {document:?}"
            );
            assert_eq!(
                error_type, "AccessDeniedException",
                "case {case:?}: expected AccessDeniedException, got {document:?}"
            );
            assert_eq!(
                document.get("message").and_then(Value::as_str),
                Some(*expected),
                "case {case:?}: expected the message {expected:?}, got {document:?}"
            );
        }
    }

    // And the live chat whose participant token was refused above is itself still served —
    // on the value that token was EXCHANGED for. The denial is about what the presented
    // value is, not about the chat it belongs to.
    let case = "GetTranscript with the connection token of the live chat";
    let (status, _, document) = call(
        &harness,
        "POST",
        "/participant/transcript",
        &live_token,
        &json!({}),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: got {document:?}");
}

#[tokio::test]
async fn the_connection_token_that_participant_token_was_exchanged_for_is_served() {
    let harness = harness();
    let participant_token = "participant-token-exchanged";
    harness.start_chat(participant_token);
    let (status, _, body) = call(
        &harness,
        "POST",
        "/participant/connection",
        participant_token,
        &json!({"Type": ["CONNECTION_CREDENTIALS"]}),
    )
    .await;
    assert_eq!(status, 200, "CreateParticipantConnection: got {body:?}");
    let connection_token = body["ConnectionCredentials"]["ConnectionToken"]
        .as_str()
        .unwrap_or_else(|| panic!("no ConnectionToken: {body:?}"))
        .to_string();

    // The participant token still does not authenticate the operations whose credential is
    // the connection token — only the value it was EXCHANGED for does.
    let case = "SendMessage with the participant token after the exchange";
    let (status, _, document) = call(
        &harness,
        "POST",
        "/participant/message",
        participant_token,
        &json!({"ContentType": "text/plain", "Content": "hello"}),
    )
    .await;
    assert_eq!(
        (status, document.get("message").and_then(Value::as_str)),
        (403, Some(EXPLICIT_DENY)),
        "case {case:?}: got {document:?}"
    );

    let case = "SendMessage with the connection token it was exchanged for";
    let (status, _, document) = call(
        &harness,
        "POST",
        "/participant/message",
        &connection_token,
        &json!({"ContentType": "text/plain", "Content": "hello"}),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: got {document:?}");
}
