// SPDX-License-Identifier: CC0-1.0

//! The rules a SESSION of either tool plane stands on, end to end over HTTP: how many
//! certificates one may be started with and which ones it ends up holding, that an action names
//! exactly one `BrowserAction` member, and that a file a program wrote is in the workspace the
//! file tools read.
//!
//! The rules under test:
//!
//! 1. a start may name at most the service's quota of certificates
//!    (`agentcore::state::MAX_SESSION_CERTIFICATES`), whatever the modelled list admits: a start
//!    above it is refused with `ValidationException` whose message carries the submitted count
//!    and the quota, and creates NO session, while a start at or below it is served and the
//!    session reports every certificate as the modelled structure, in request order;
//! 2. a session holds the certificates of the TOOL it runs on ahead of the ones its own start
//!    asked for, because the tool's are installed in every session of that tool;
//! 3. an `InvokeBrowser` request names exactly one member of the `BrowserAction` union; one that
//!    names none, more than one, or a member in a spelling the union does not declare is refused
//!    with the service's own sentence for that class;
//! 4. the data a program wrote to a workspace file is in the workspace when the program ends,
//!    whether or not the program closed the file, so `readFiles` answers with it;
//! 5. a file the service's own input bound admits is a file the workspace holds, so a write of
//!    one round-trips through `readFiles`.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! over ONE engine carrying the AgentCore data plane and the control plane that owns the
//! browsers a session runs on — so a case that needs a browser carrying certificates creates a
//! real one through `CreateBrowser`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

use super::code_interpreter_tools::{invoke, is_error, result_event, start_session};

/// The browser tool the service itself provides, held by every account without anything
/// creating it (source: smithy_query query="shape" shape="BrowserId" on the control plane's
/// model).
const SYSTEM_BROWSER: &str = "aws.browser.v1";

/// The whole sentence an action that does not name exactly one `BrowserAction` member is
/// refused with — fixed text, spelled out here rather than read from the crate, so a changed
/// message fails this test.
const NO_VALID_ACTION: &str = "No valid action member set in BrowserAction union. Ensure exactly \
                               one action (e.g. mouseClick, keyShortcut) is specified with \
                               correct casing.";

/// The emulator: the AgentCore data plane and the control plane that owns browsers, over ONE
/// engine. Request authentication is off, so a case signs nothing.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One request to the AgentCore signing name, answered as `(status, parsed body)`.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One request carrying the browser session on the header `InvokeBrowser` binds it to (source:
/// smithy_query query="operation" operation="InvokeBrowser").
async fn invoke_browser(
    router: &MultiServiceRouter,
    browser: &str,
    session_id: &str,
    action: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com/browsers/{browser}/sessions/invoke"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .header("x-amzn-browser-session-id", session_id)
        .body(bytes::Bytes::from(json!({"action": action}).to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// `StartBrowserSession` on the browser named.
async fn start_browser_session(
    router: &MultiServiceRouter,
    browser: &str,
    body: Value,
) -> (u16, Value) {
    send(
        router,
        "PUT",
        &format!("/browsers/{browser}/sessions/start"),
        Some(body),
    )
    .await
}

/// `GetBrowserSession`, which is what reports the certificates a session holds.
async fn get_browser_session(
    router: &MultiServiceRouter,
    browser: &str,
    session_id: &str,
) -> (u16, Value) {
    send(
        router,
        "GET",
        &format!("/browsers/{browser}/sessions/get?sessionId={session_id}"),
        None,
    )
    .await
}

/// `StartCodeInterpreterSession` on the interpreter the service itself provides.
async fn start_code_interpreter_session(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    send(
        router,
        "PUT",
        &format!(
            "/code-interpreters/{}/sessions/start",
            super::code_interpreter_tools::SYSTEM_INTERPRETER
        ),
        Some(body),
    )
    .await
}

/// `CreateBrowser` through the control plane, answering the `browserId` it minted.
async fn create_browser(
    router: &MultiServiceRouter,
    name: &str,
    certificates: &[Value],
) -> String {
    let mut body = json!({"name": name, "networkConfiguration": {"networkMode": "PUBLIC"}});
    if !certificates.is_empty() {
        body["certificates"] = json!(certificates);
    }
    let (status, created) = send(router, "PUT", "/browsers", Some(body)).await;
    assert_eq!(
        status, 202,
        "the fixture browser must be created, got {status} with {created}"
    );
    created["browserId"]
        .as_str()
        .unwrap_or_else(|| panic!("a created browser carries a browserId: {created}"))
        .to_string()
}

/// One certificate, as `Certificate$location` models it (source: smithy_query query="shape"
/// shape="CertificateLocation").
fn certificate(secret_arn: &str) -> Value {
    json!({"location": {"secretsManager": {"secretArn": secret_arn}}})
}

/// `count` certificates, each naming a secret of its own, so order is observable.
fn certificates(prefix: &str, count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            certificate(&format!(
                "arn:aws:secretsmanager:us-east-1:000000000000:secret:{prefix}-{index}"
            ))
        })
        .collect()
}

/// The secret ARN each entry of a reported certificate list names, read the way a client reads
/// the modelled structure — which is what says the entries are structures and not strings.
fn named_secrets(case: &str, reported: &Value) -> Vec<String> {
    reported
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a certificate list, got {reported}"))
        .iter()
        .map(|entry| {
            entry["location"]["secretsManager"]["secretArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: every certificate reports \
                         location.secretsManager.secretArn, got {entry}"
                    )
                })
                .to_string()
        })
        .collect()
}

/// How many browser sessions this emulator holds for one browser: a refused start must create
/// none.
fn browser_sessions(engine: &engine::InMemoryEngine, browser: &str) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store
        .browsers
        .get(browser)
        .map_or(0, |held| held.sessions.len())
}

/// Likewise for one code interpreter.
fn code_interpreter_sessions(engine: &engine::InMemoryEngine, interpreter: &str) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store
        .code_interpreters
        .get(interpreter)
        .map_or(0, |held| held.sessions.len())
}

/// RULE 1: a start may name at most the service's quota of certificates; one above it is refused
/// with the count it submitted and that quota, and creates no session.
///
/// The rows span what the rule generalises over: which start operation is called (both planes
/// take `certificates`), and how many the start names — none at all, one, the quota exactly, one
/// past it, and far past it.
#[tokio::test]
async fn a_start_may_name_at_most_the_services_quota_of_certificates() {
    let quota = agentcore::state::MAX_SESSION_CERTIFICATES;
    let (router, engine) = emulator();

    // (case, how many the start names, whether it is for the browser plane)
    let rows: Vec<(&str, usize, bool)> = vec![
        ("a browser session naming none", 0, true),
        ("a browser session naming one", 1, true),
        ("a browser session naming the quota", quota, true),
        ("a browser session naming one past the quota", quota + 1, true),
        ("a browser session naming far past the quota", quota * 4, true),
        ("a code interpreter session naming one", 1, false),
        ("a code interpreter session naming the quota", quota, false),
        (
            "a code interpreter session naming one past the quota",
            quota + 1,
            false,
        ),
        (
            "a code interpreter session naming far past the quota",
            quota * 4,
            false,
        ),
    ];

    for (case, count, browser_plane) in rows {
        let held_before = if browser_plane {
            browser_sessions(&engine, SYSTEM_BROWSER)
        } else {
            code_interpreter_sessions(&engine, super::code_interpreter_tools::SYSTEM_INTERPRETER)
        };
        let asked = certificates("quota", count);
        let mut body = json!({});
        if count > 0 {
            body["certificates"] = json!(asked);
        }
        let (status, answer) = if browser_plane {
            start_browser_session(&router, SYSTEM_BROWSER, body).await
        } else {
            start_code_interpreter_session(&router, body).await
        };
        let held_after = if browser_plane {
            browser_sessions(&engine, SYSTEM_BROWSER)
        } else {
            code_interpreter_sessions(&engine, super::code_interpreter_tools::SYSTEM_INTERPRETER)
        };

        if count > quota {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {answer}"
            );
            assert_eq!(
                answer["__type"].as_str(),
                Some("ValidationException"),
                "case {case:?}: expected ValidationException, got {answer}"
            );
            let expected = format!(
                "Number of certificates ({count}) exceeds the maximum allowed ({quota}). You can \
                 add a maximum of {quota} certificates."
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {answer}"
            );
            assert_eq!(
                held_after, held_before,
                "case {case:?}: a refused start creates no session, got {held_after}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the start to be served, got {status} with {answer}"
        );
        assert_eq!(
            held_after,
            held_before + 1,
            "case {case:?}: a served start creates exactly one session, got {held_after}"
        );
        // The session reports back exactly the certificates it was started with, as the modelled
        // structures and in the order the request named them.
        if browser_plane {
            let session_id = answer["sessionId"].as_str().unwrap_or_default();
            let (read_status, read) =
                get_browser_session(&router, SYSTEM_BROWSER, session_id).await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: expected 200 from GetBrowserSession, got {read_status} with {read}"
            );
            if count == 0 {
                assert!(
                    read.get("certificates").is_none(),
                    "case {case:?}: a session installing none reports no list, got {read}"
                );
            } else {
                let expected: Vec<String> = named_secrets(case, &json!(asked));
                let reported = named_secrets(case, &read["certificates"]);
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected the certificates in request order, got {reported:?}"
                );
            }
        }
    }
}

/// RULE 2: a session holds the certificates of the browser it runs on ahead of the ones its own
/// start asked for.
///
/// The rows span what the rule generalises over: which side carries certificates, and how many
/// each side carries.
#[tokio::test]
async fn a_session_holds_the_browser_tools_certificates_before_its_own() {
    let (router, _engine) = emulator();

    // (case, the browser's own certificates, the ones the start asks for)
    let rows: Vec<(&str, usize, usize)> = vec![
        ("a browser carrying none, a start asking for one", 0, 1),
        ("a browser carrying one, a start asking for none", 1, 0),
        ("a browser carrying one, a start asking for one", 1, 1),
        ("a browser carrying two, a start asking for two", 2, 2),
    ];

    for (index, (case, tool_count, asked_count)) in rows.into_iter().enumerate() {
        let tool = certificates(&format!("tool{index}"), tool_count);
        let asked = certificates(&format!("session{index}"), asked_count);
        let browser = create_browser(&router, &format!("quota_browser_{index}"), &tool).await;

        let mut body = json!({});
        if asked_count > 0 {
            body["certificates"] = json!(asked);
        }
        let (status, started) = start_browser_session(&router, &browser, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the start to be served, got {status} with {started}"
        );
        let session_id = started["sessionId"].as_str().unwrap_or_default();
        let (read_status, read) = get_browser_session(&router, &browser, session_id).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected 200 from GetBrowserSession, got {read_status} with {read}"
        );

        let mut expected = named_secrets(case, &json!(tool));
        expected.extend(named_secrets(case, &json!(asked)));
        if expected.is_empty() {
            assert!(
                read.get("certificates").is_none(),
                "case {case:?}: a session installing none reports no list, got {read}"
            );
            continue;
        }
        let reported = named_secrets(case, &read["certificates"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the tool's certificates first, got {reported:?}"
        );
    }
}

/// RULE 3: an action names exactly one member of the `BrowserAction` union; one that names none,
/// more than one, or a member in a spelling the union does not declare is refused with the
/// service's own sentence for that class, and performs nothing.
///
/// The rows span what the rule generalises over: no member, two members, three members, a member
/// whose spelling differs only in case, a name the union does not declare at all — and, as the
/// control, exactly one member, which is served.
#[tokio::test]
async fn an_action_names_exactly_one_browser_action_member() {
    let (router, engine) = emulator();
    let (status, started) = start_browser_session(
        &router,
        SYSTEM_BROWSER,
        json!({"viewPort": {"width": 800, "height": 600}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture session must start, got {status} with {started}"
    );
    let session_id = started["sessionId"]
        .as_str()
        .expect("a started session carries a sessionId")
        .to_string();

    /// How many actions the stored session has performed: a refused action performs none.
    fn performed(engine: &engine::InMemoryEngine, session_id: &str) -> u64 {
        let state = agentcore::state::service_state(engine).expect("the service state");
        let store = state.lock();
        store
            .browsers
            .get(SYSTEM_BROWSER)
            .and_then(|held| held.sessions.get(session_id))
            .map_or(0, |session| session.input.actions_performed)
    }

    // (case, the action the request carries, whether it is served)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("no member at all", json!({}), false),
        (
            "two members",
            json!({"mouseMove": {"x": 1, "y": 1}, "mouseClick": {"x": 2, "y": 2}}),
            false,
        ),
        (
            "three members",
            json!({
                "mouseMove": {"x": 1, "y": 1},
                "keyType": {"text": "a"},
                "screenshot": {},
            }),
            false,
        ),
        (
            "a member whose spelling differs only in case",
            json!({"MouseMove": {"x": 1, "y": 1}}),
            false,
        ),
        (
            "a name the union does not declare",
            json!({"mouseHover": {"x": 1, "y": 1}}),
            false,
        ),
        (
            "exactly one member",
            json!({"mouseMove": {"x": 1, "y": 1}}),
            true,
        ),
    ];

    for (case, action, served) in rows {
        let before = performed(&engine, &session_id);
        let (status, answer) = invoke_browser(&router, SYSTEM_BROWSER, &session_id, action).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the action to be performed, got {status} with {answer}"
            );
            assert_eq!(
                performed(&engine, &session_id),
                before + 1,
                "case {case:?}: expected the action to be recorded"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answer}"
        );
        assert_eq!(
            answer["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {answer}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(NO_VALID_ACTION),
            "case {case:?}: expected {NO_VALID_ACTION:?}, got {answer}"
        );
        assert_eq!(
            performed(&engine, &session_id),
            before,
            "case {case:?}: a refused action performs nothing"
        );
    }
}

/// RULE 4: the data a program wrote to a workspace file is in the workspace when the program
/// ends, whether or not the program closed the file — so the file tools read what it wrote.
///
/// The rows span what the rule generalises over: whether the program closed the file (a `with`
/// block, an explicit `close`, a handle it never closed, and one it only flushed), and the mode
/// it wrote in (text, binary, append).
#[tokio::test]
async fn a_program_writes_a_file_whether_or_not_it_closes_it() {
    let (router, _engine) = super::code_interpreter_tools::emulator();
    let session = start_session(&router, json!({})).await;

    // (case, the path, the program, the text the file must hold afterwards)
    let rows: Vec<(&str, &str, String, &str)> = vec![
        (
            "a file written inside a with block",
            "closed.txt",
            "with open('closed.txt', 'w') as handle:\n    handle.write('closed-token')\n"
                .to_string(),
            "closed-token",
        ),
        (
            "a file the program closed itself",
            "explicit.txt",
            "handle = open('explicit.txt', 'w')\nhandle.write('explicit-token')\nhandle.close()\n"
                .to_string(),
            "explicit-token",
        ),
        (
            "a file the program never closed",
            "dangling.txt",
            "open('dangling.txt', 'w').write('dangling-token')\n".to_string(),
            "dangling-token",
        ),
        (
            "a file the program kept a handle to and never closed",
            "kept.txt",
            "kept = open('kept.txt', 'w')\nkept.write('kept-token')\n".to_string(),
            "kept-token",
        ),
        (
            "a file written in binary mode and never closed",
            "bytes.bin",
            "open('bytes.bin', 'wb').write(b'binary-token')\n".to_string(),
            "binary-token",
        ),
        (
            "a file appended to and never closed",
            "appended.txt",
            "open('appended.txt', 'w').write('first-')\nopen('appended.txt', 'a').write('second')\n"
                .to_string(),
            "first-second",
        ),
    ];

    for (case, path, code, expected) in rows {
        let ran = invoke(
            &router,
            Some(&session),
            "executeCode",
            json!({"code": code, "language": "python", "clearContext": true}),
        )
        .await;
        let ran = result_event(case, &ran);
        assert!(
            !is_error(&ran),
            "case {case:?}: the program must run, got {ran}"
        );

        let read = invoke(
            &router,
            Some(&session),
            "readFiles",
            json!({"paths": [path]}),
        )
        .await;
        let read = result_event(case, &read);
        assert!(
            !is_error(&read),
            "case {case:?}: the file the program wrote must be in the workspace, got {read}"
        );
        let text = read["content"][0]["resource"]["text"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            text, expected,
            "case {case:?}: expected the file to hold {expected:?}, got {text:?}"
        );
    }
}

/// RULE 5: a file the service's own input bound admits is a file the workspace holds, so a write
/// of one round-trips through `readFiles`.
///
/// The rows span the SIZE the rule generalises over: an empty file, a small one, and one of ten
/// mebibytes — the size that must not be refused by any ceiling of this emulator's own, since
/// `InputContentBlock`'s `text` admits 100,000,000 bytes (source: smithy_query query="shape"
/// shape="InputContentBlock").
#[tokio::test]
async fn the_workspace_takes_a_file_the_services_own_input_bound_admits() {
    let (router, _engine) = super::code_interpreter_tools::emulator();
    let session = start_session(&router, json!({})).await;

    // (case, the path, how many bytes it holds)
    let rows: Vec<(&str, &str, usize)> = vec![
        ("an empty file", "empty.txt", 0),
        ("a small file", "small.txt", 1_024),
        ("a ten-mebibyte file", "large.txt", 10 * 1024 * 1024),
    ];

    for (case, path, bytes) in rows {
        let body = "a".repeat(bytes);
        let written = invoke(
            &router,
            Some(&session),
            "writeFiles",
            json!({"content": [{"path": path, "text": body}]}),
        )
        .await;
        let written = result_event(case, &written);
        assert!(
            !is_error(&written),
            "case {case:?}: a write of {bytes} bytes must be accepted, got {written}"
        );

        let read = invoke(
            &router,
            Some(&session),
            "readFiles",
            json!({"paths": [path]}),
        )
        .await;
        let read = result_event(case, &read);
        assert!(
            !is_error(&read),
            "case {case:?}: the file must read back, got {read}"
        );
        let text = read["content"][0]["resource"]["text"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            text.len(),
            bytes,
            "case {case:?}: expected {bytes} bytes back, got {}",
            text.len()
        );
    }
}
