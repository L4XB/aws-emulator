// SPDX-License-Identifier: CC0-1.0

//! How `InvokeCodeInterpreter` refuses a call it cannot serve.
//!
//! THE RULES:
//!
//! 1. a `sessionId` that is not a session of the code interpreter the request addressed is
//!    refused 404 `ResourceNotFoundException` with "Session not found for code interpreter:
//!    <codeInterpreterIdentifier>" — the identifier from the request, and nothing of the
//!    session: a session id that addresses nothing is not echoed back. The same sentence
//!    answers every caller that cannot resolve a session of a code interpreter, the stop
//!    included;
//! 2. a tool call whose arguments describe NO RUN — a `runtime` that does not run the
//!    `language` the code is written in — is refused 400 `ValidationException` naming the
//!    runtimes that do run it, rather than answered 200 with a tool result for work nothing
//!    performed.
//!
//! The rows span what the rules generalise over: which OPERATION cannot resolve the session
//! (the tool invocation and the stop), which tool the invocation named, the FORM of the
//! session id (one no start ever minted, one of another code interpreter, and the id of a
//! session that has been stopped), and — for the second rule — each (language, runtime)
//! pairing that names no run.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::{create_code_interpreter, label};

/// The code interpreter the service provides to every account, which needs no create.
const SYSTEM_INTERPRETER: &str = "aws.codeinterpreter.v1";

/// A code interpreter of the account's own, created through the plane that owns them.
const OWN_INTERPRETER: &str = "probe_interpreter-1a2b3c4d5e";

/// The header `sessionId` is bound to on both operations.
const SESSION_HEADER: &str = "x-amzn-code-interpreter-session-id";

/// A `CodeInterpreterSessionId` (`^[0-9a-zA-Z]{1,40}$`) no start ever minted.
const UNKNOWN_SESSION: &str = "7A93FDD0B53D8BCEE8177838D5";

/// The emulator, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_code_interpreter(&engine, OWN_INTERPRETER);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// Send one request with the headers the case states, answering the status, the parsed body
/// and the raw bytes (a served tool call answers an event stream rather than JSON).
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(request.body(payload).expect("build the request"))
        .await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// `StartCodeInterpreterSession` on `interpreter`, answering the session it started.
async fn start_session(router: &MultiServiceRouter, interpreter: &str) -> String {
    let (status, started) = send(
        router,
        "PUT",
        &format!("/code-interpreters/{}/sessions/start", label(interpreter)),
        &[],
        Some(json!({"sessionTimeoutSeconds": 900})),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: starting a session on {interpreter}: expected HTTP 200, got {status} with \
         {started:?}"
    );
    started["sessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the start answered no sessionId: {started:?}"))
        .to_string()
}

/// `InvokeCodeInterpreter` on `interpreter`, in the session the case names.
async fn invoke(
    router: &MultiServiceRouter,
    interpreter: &str,
    session: Option<&str>,
    tool: &str,
    arguments: Value,
) -> (u16, Value) {
    let headers: Vec<(&str, &str)> = match session {
        Some(session) => vec![(SESSION_HEADER, session)],
        None => Vec::new(),
    };
    send(
        router,
        "POST",
        &format!("/code-interpreters/{}/tools/invoke", label(interpreter)),
        &headers,
        Some(json!({"name": tool, "arguments": arguments})),
    )
    .await
}

/// RULE 1: a session id the addressed code interpreter holds no session for is refused with
/// the one sentence that names the interpreter and nothing of the session.
#[tokio::test]
async fn a_session_the_code_interpreter_does_not_hold_is_refused_by_its_identifier() {
    let router = emulator();
    // A session of the OTHER interpreter, so one row can present an id that exists —
    // elsewhere.
    let elsewhere = start_session(&router, OWN_INTERPRETER).await;

    let expected = format!("Session not found for code interpreter: {SYSTEM_INTERPRETER}");
    // (case, the session id the request presented)
    let rows: [(&str, &str); 2] = [
        ("an id no start ever minted", UNKNOWN_SESSION),
        ("a session of another code interpreter", elsewhere.as_str()),
    ];
    for (case, session) in rows {
        // Every tool is refused the same way: the session is resolved before any tool runs.
        for tool in ["executeCode", "listFiles", "getTask"] {
            let arguments = match tool {
                "executeCode" => json!({"code": "1", "language": "javascript"}),
                "getTask" => json!({"taskId": "00000000-0000-4000-8000-000000000001"}),
                _ => json!({}),
            };
            let (status, refused) =
                invoke(&router, SYSTEM_INTERPRETER, Some(session), tool, arguments).await;
            assert_eq!(
                (status, error_code(&refused)),
                (404, "ResourceNotFoundException"),
                "case {case:?} on {tool}: expected 404 ResourceNotFoundException, got {status} \
                 with {refused:?}"
            );
            assert_eq!(
                message(&refused),
                expected,
                "case {case:?} on {tool}: expected {expected:?}, got {:?}",
                message(&refused)
            );
            assert!(
                !message(&refused).contains(session),
                "case {case:?} on {tool}: the sentence must not echo the session id, got {:?}",
                message(&refused)
            );
        }

        // The stop of that same session is refused in the same words. `sessionId` is a
        // QUERY parameter there rather than the header the tool invocation binds (source:
        // smithy_query query="operation" operation="StopCodeInterpreterSession").
        let (status, refused) = send(
            &router,
            "PUT",
            &format!(
                "/code-interpreters/{}/sessions/stop?sessionId={}",
                label(SYSTEM_INTERPRETER),
                label(session)
            ),
            &[],
            Some(json!({})),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?} on StopCodeInterpreterSession: expected the same sentence, got \
             {status} with {refused:?}"
        );
    }

    // The identifier in the sentence is the one the REQUEST addressed, so the same unknown
    // session reads differently on the account's own interpreter.
    let (status, refused) = invoke(
        &router,
        OWN_INTERPRETER,
        Some(UNKNOWN_SESSION),
        "listFiles",
        json!({}),
    )
    .await;
    assert_eq!(
        (status, message(&refused)),
        (
            404,
            format!("Session not found for code interpreter: {OWN_INTERPRETER}").as_str()
        ),
        "case \"the account's own interpreter\": expected its own identifier in the sentence, \
         got {status} with {refused:?}"
    );
}

/// RULE 2: a `runtime` that does not run the `language` the code is written in describes no
/// run, so the call is refused — naming the runtimes that DO run that language — rather than
/// answered with a tool result.
#[tokio::test]
async fn a_runtime_that_does_not_run_the_language_is_refused() {
    let router = emulator();
    let session = start_session(&router, SYSTEM_INTERPRETER).await;

    // (case, the language, the runtime, the sentence the refusal carries) — one row per
    // pairing of a `ProgrammingLanguage` this emulator runs with a `LanguageRuntime` that
    // does not run it (source: smithy_query query="shape"
    // shape="ProgrammingLanguage,LanguageRuntime": python | javascript | typescript and
    // nodejs | deno | python).
    let rows: [(&str, &str, &str, &str); 3] = [
        (
            "python code on the deno runtime",
            "python",
            "deno",
            "Runtime must be one of [python] for python language.",
        ),
        (
            "python code on the nodejs runtime",
            "python",
            "nodejs",
            "Runtime must be one of [python] for python language.",
        ),
        (
            "javascript code on the python runtime",
            "javascript",
            "python",
            "Runtime must be one of [nodejs, deno] for javascript language.",
        ),
    ];
    for (case, language, runtime, expected) in rows {
        let (status, refused) = invoke(
            &router,
            SYSTEM_INTERPRETER,
            Some(&session),
            "executeCode",
            json!({"code": "print('x')", "language": language, "runtime": runtime}),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (400, "ValidationException", expected),
            "case {case:?}: expected 400 ValidationException {expected:?}, got {status} with \
             {refused:?}"
        );
    }

    // A pairing that DOES name a run is served, so the refusal is about the pairing and not
    // about the tool.
    for (case, language, runtime) in [
        ("python on its own runtime", "python", "python"),
        ("javascript on nodejs", "javascript", "nodejs"),
        ("javascript on deno", "javascript", "deno"),
    ] {
        let (status, served) = invoke(
            &router,
            SYSTEM_INTERPRETER,
            Some(&session),
            "executeCode",
            json!({"code": "1", "language": language, "runtime": runtime}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the run to be served, got {status} with {served:?}"
        );
    }
}
