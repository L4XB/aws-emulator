// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `InvokeAgentRuntimeCommand`: `POST
//! /runtimes/{agentRuntimeArn}/commands`, the call that performs a command line ON an
//! agent runtime and streams what it produced back.
//!
//! THE RULE under test: a command invocation is answered from what PERFORMING the command
//! line produced in the runtime session it was sent to — the lines it wrote to each of
//! its two streams, the status it exited with, and `COMPLETED` or `TIMED_OUT` depending on
//! whether the runtime had to end it for passing the time the invocation allowed — and the
//! runtime it is sent to is resolved against the plane that OWNS agent runtimes first, so an
//! ARN naming no runtime of this account, a qualifier naming no endpoint on one, and a
//! deployment nothing here can run are each refused in their own modelled class instead of
//! being answered with output nothing produced.
//!
//! The line itself is an ARGUMENT VECTOR and not shell text: its words name the program the
//! runtime runs and that program's arguments, with no implicit shell, so a parameter or an
//! operator inside a word is the characters it is written with and a caller that wants a
//! shell's evaluation names one (`/bin/sh -c '<program>'`).
//!
//! The rows span what the rule generalises over: the FORM of the command (a write to
//! standard output, a word spelling a parameter, a word carrying an operator, a command that
//! fails, one naming no executable at all, an explicit `/bin/sh -c` script and a pipeline
//! inside one, one the runtime ends for time), WHICH stream it
//! wrote to, whether the invocation named a session of its own, and which pre-condition a
//! refused call broke — a command naming a program the runtime has none of and an allowance
//! outside the published range among them.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so the route, the status, the `vnd.amazon.eventstream` framing and the `restJson1`
//! error bodies are exercised — not just the handler function.

use aws_smithy_eventstream::frame::read_message_from;
use aws_smithy_types::event_stream::HeaderValue;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The media type an event-stream body carries.
const EVENT_STREAM: &str = "application/vnd.amazon.eventstream";

/// The `InvokeAgentRuntimeCommandStreamOutput` member every event of a served command
/// arrives on (source: smithy_query query="shape"
/// shape="InvokeAgentRuntimeCommandStreamOutput").
const CHUNK: &str = "chunk";

/// The header the session a command runs in travels in, on the request and on the response
/// (source: smithy_query query="operation" operation="InvokeAgentRuntimeCommand").
const SESSION_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id";

/// One environment variable the runtime under test is configured with, which a command of it
/// reads because that is the environment the runtime gives anything running in it.
const STAGE_VARIABLE: &str = "AGENT_STAGE";
/// See [`STAGE_VARIABLE`].
const STAGE_VALUE: &str = "probe";

/// The `AgentManagedRuntimeType` the code deployments below name (source: smithy_query
/// query="shape" shape="AgentManagedRuntimeType").
const PYTHON_RUNTIME: &str = "PYTHON_3_12";

/// The role every created runtime carries, inside `RoleArn`'s own pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRuntimeRole";

/// The most bytes of one stream ONE `contentDelta` of an answer carries.
///
/// The runtime hands a command's output on as it is produced, in pieces of this bound, so a
/// command writing more than one piece's worth is answered with several increments in order
/// rather than with a single event holding all of it.
const MAX_DELTA_BYTES: usize = 32_768;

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

    /// The modelled error code of a refusal: the `x-amzn-errortype` header restJson1 sets.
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
        )
        .header("content-type", "application/json");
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
async fn create_runtime(router: &MultiServiceRouter, name: &str, artifact: Value) -> String {
    let created = send(
        router,
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/runtimes/",
        &[],
        Some(json!({
            "agentRuntimeName": name,
            "roleArn": ROLE_ARN,
            "agentRuntimeArtifact": artifact,
            "networkConfiguration": {"networkMode": "PUBLIC"},
            "environmentVariables": {STAGE_VARIABLE: STAGE_VALUE},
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
        .unwrap_or_else(|| panic!("setup: CreateAgentRuntime answered no ARN: {:?}", created.json()))
        .to_string()
}

/// A code deployment, which is a runtime this emulator runs commands in.
fn code_artifact() -> Value {
    json!({
        "codeConfiguration": {
            "code": {"s3": {"bucket": "agent-code", "prefix": "probe/"}},
            "runtime": PYTHON_RUNTIME,
            "entryPoint": ["main.py"],
        }
    })
}

/// `POST /runtimes/{agentRuntimeArn}/commands` on the DATA plane.
async fn invoke_command(
    router: &MultiServiceRouter,
    agent_runtime_arn: &str,
    qualifier: Option<&str>,
    session: Option<&str>,
    body: Value,
) -> Call {
    let path = match qualifier {
        Some(qualifier) => format!(
            "/runtimes/{}/commands?qualifier={}",
            label(agent_runtime_arn),
            label(qualifier)
        ),
        None => format!("/runtimes/{}/commands", label(agent_runtime_arn)),
    };
    let headers: Vec<(&str, &str)> = match session {
        Some(session) => vec![(SESSION_HEADER, session)],
        None => Vec::new(),
    };
    send(
        router,
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &path,
        &headers,
        Some(body),
    )
    .await
}

/// Decode an event-stream body into `(event type, payload)`, asserting the frame headers an
/// SDK decoder requires.
fn decode_frames(case: &str, body: &[u8]) -> Vec<(String, Value)> {
    let mut buffer = bytes::Bytes::copy_from_slice(body);
    let mut frames = Vec::new();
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
        frames.push((event_type, payload));
    }
    frames
}

/// What one served command answered, read off its frames after the whole wire shape around
/// them is asserted: every frame is a `chunk`, the first opens the content, the last closes
/// it, and the ones in between are the increments of the two streams.
struct Served {
    stdout: String,
    stderr: String,
    exit_code: i64,
    status: String,
    session: String,
}

fn served(case: &str, call: &Call) -> Served {
    assert_eq!(
        call.status,
        200,
        "case {case:?}: expected HTTP 200 from InvokeAgentRuntimeCommand, got {} with {:?}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    assert_eq!(
        call.media_type(),
        EVENT_STREAM,
        "case {case:?}: expected an event-stream body, got {:?}",
        call.header("content-type")
    );
    let frames = decode_frames(case, &call.body);
    assert!(
        frames.len() >= 2,
        "case {case:?}: expected at least the opening and closing events, got {frames:?}"
    );
    for (event_type, _) in &frames {
        assert_eq!(
            event_type, CHUNK,
            "case {case:?}: every event is the union's `chunk` member, got {event_type:?}"
        );
    }
    let first = &frames[0].1;
    assert!(
        first.get("contentStart").is_some(),
        "case {case:?}: the first chunk opens the content, got {first:?}"
    );
    let last = &frames[frames.len() - 1].1;
    let stop = last
        .get("contentStop")
        .unwrap_or_else(|| panic!("case {case:?}: the last chunk closes the content: {last:?}"));

    let mut stdout = String::new();
    let mut stderr = String::new();
    for (_, payload) in &frames[1..frames.len() - 1] {
        let delta = payload.get("contentDelta").unwrap_or_else(|| {
            panic!("case {case:?}: every chunk between the two carries an increment: {payload:?}")
        });
        if let Some(text) = delta.get("stdout").and_then(Value::as_str) {
            stdout.push_str(text);
        }
        if let Some(text) = delta.get("stderr").and_then(Value::as_str) {
            stderr.push_str(text);
        }
    }
    Served {
        stdout,
        stderr,
        // `ContentStopEvent$exitCode` is `@required`, so it is read rather than defaulted: a
        // default would read a MISSING member as the platform's own `-1`.
        exit_code: stop
            .get("exitCode")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: contentStop carries an exitCode: {stop:?}")),
        status: stop
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        session: call.header(SESSION_HEADER),
    }
}

/// One row of the table below.
struct Row {
    case: &'static str,
    /// The command line the invocation sends.
    command: &'static str,
    /// How long it allows it, where the row is about the allowance.
    timeout: Option<i32>,
    /// What the command wrote to standard output.
    stdout: &'static str,
    /// Whether it wrote anything at all to standard error.
    wrote_errors: bool,
    /// The status it exited with.
    exit_code: i64,
    /// The `CommandExecutionStatus` the answer closes with.
    status: &'static str,
}

/// A command invocation is answered from what performing the command line produced: the lines
/// it wrote, the status it exited with and whether the runtime had to end it for time.
#[tokio::test]
async fn a_command_is_answered_from_what_performing_it_produced() {
    let router = emulator();
    let runtime = create_runtime(&router, "commandProbe", code_artifact()).await;

    let rows = [
        Row {
            case: "a command writing to standard output",
            command: "echo hello",
            timeout: None,
            stdout: "hello\n",
            wrote_errors: false,
            exit_code: 0,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            case: "a command reading the environment the deployment configures",
            command: "/bin/sh -c 'echo \"$AGENT_STAGE\"'",
            timeout: None,
            stdout: "probe\n",
            wrote_errors: false,
            exit_code: 0,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            // The SAME line with no shell in it: the words are an argument vector, so the
            // parameter is the characters it is written with and nothing expands it.
            case: "a command whose argument spells a parameter",
            command: "echo \"$AGENT_STAGE\"",
            timeout: None,
            stdout: "$AGENT_STAGE\n",
            wrote_errors: false,
            exit_code: 0,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            case: "a pipeline of two commands",
            command: "/bin/sh -c 'printf \"b\\na\\n\" | sort'",
            timeout: Some(60),
            stdout: "a\nb\n",
            wrote_errors: false,
            exit_code: 0,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            // The operators of the same line with no shell in it: they are words of the
            // vector, so `sort` is an ARGUMENT of the program and no second command runs.
            case: "a command whose words carry a pipe operator",
            command: "echo a '|' sort",
            timeout: Some(60),
            stdout: "a | sort\n",
            wrote_errors: false,
            exit_code: 0,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            // One character, and it names one of the shell's own special built-ins: nothing in
            // the runtime is executable under that name, so the line did not run — a
            // diagnostic on standard error, nothing on standard output, and the stream closes
            // COMPLETED on a non-zero status.
            case: "a one-character command naming a shell built-in",
            command: ":",
            timeout: Some(60),
            stdout: "",
            wrote_errors: true,
            exit_code: 1,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            case: "a command that runs and answers failure",
            command: "false",
            timeout: None,
            stdout: "",
            wrote_errors: false,
            exit_code: 1,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            case: "a command invoking the shell explicitly, which performs its script",
            command: "/bin/sh -c 'printf out-probe; printf err-probe >&2; exit 7'",
            timeout: Some(60),
            stdout: "out-probe",
            wrote_errors: true,
            exit_code: 7,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            case: "a shell script sequencing two commands",
            command: "/bin/sh -c 'echo first; echo second'",
            timeout: Some(60),
            stdout: "first\nsecond\n",
            wrote_errors: false,
            exit_code: 0,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            // A program the runtime DOES have, asking about a path it does not: the shell ran,
            // so the invocation is served and its answer is that program's own status.
            case: "a shell script asking about a path the deployment does not contain",
            command: "/bin/sh -c 'test -x /opt/absent-probe/run'",
            timeout: Some(60),
            stdout: "",
            wrote_errors: false,
            exit_code: 1,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            // A command the session provides no program for, named INSIDE a script: the shell
            // itself ran and reported its own command search, so the invocation is served with
            // the status a shell answers for that.
            case: "a shell script naming a program the runtime provides none of",
            command: "/bin/sh -c 'definitely-not-a-utility'",
            timeout: Some(60),
            stdout: "",
            wrote_errors: true,
            exit_code: 127,
            status: agentcore::state::COMMAND_COMPLETED,
        },
        Row {
            case: "a command whose own waits pass the time the invocation allows it",
            command: "/bin/sh -c 'echo before; sleep 600; echo after'",
            timeout: Some(1),
            stdout: "before\n",
            wrote_errors: false,
            // A command the RUNTIME ended chose no status of its own, which the documented
            // platform-error code is what says (`ContentStopEvent$exitCode`).
            exit_code: i64::from(agentcore::state::PLATFORM_ENDED_EXIT_CODE),
            status: agentcore::state::COMMAND_TIMED_OUT,
        },
        Row {
            // The same wait INSIDE what the invocation allows: the command reaches its own
            // end, so it completed — the answer states no duration at all (the model declares
            // no member for one), and how long this call spent answering is the caller's
            // concern rather than the command's result.
            case: "a command whose own waits stay inside the time it is allowed",
            command: "/bin/sh -c 'echo before; sleep 600; echo after'",
            timeout: Some(3_600),
            stdout: "before\nafter\n",
            wrote_errors: false,
            exit_code: 0,
            status: agentcore::state::COMMAND_COMPLETED,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            command,
            timeout,
            stdout,
            wrote_errors,
            exit_code,
            status,
        } = row;
        // One session per row, so what a row is answered is its own command's doing and not
        // an earlier row's. `SessionType` is 33..256 characters.
        let session = format!("command-probe-session-{index:0>12}");
        let mut body = json!({"command": command});
        if let Some(timeout) = timeout {
            body["timeout"] = json!(timeout);
        }
        let call = invoke_command(&router, &runtime, None, Some(&session), body).await;
        let answered = served(case, &call);
        assert_eq!(
            answered.stdout, stdout,
            "case {case:?}: expected standard output {stdout:?}, got {:?}",
            answered.stdout
        );
        assert_eq!(
            !answered.stderr.is_empty(),
            wrote_errors,
            "case {case:?}: expected wrote_errors={wrote_errors}, got {:?}",
            answered.stderr
        );
        assert_eq!(
            answered.exit_code, exit_code,
            "case {case:?}: expected exit code {exit_code}, got {}",
            answered.exit_code
        );
        assert_eq!(
            answered.status, status,
            "case {case:?}: expected status {status:?}, got {:?}",
            answered.status
        );
        assert_eq!(
            answered.session, session,
            "case {case:?}: expected the answer to name the session the command ran in, got {:?}",
            answered.session
        );
    }
}

/// One row of the timeout table below.
struct Ended {
    case: &'static str,
    /// The command line the invocation sends.
    command: &'static str,
    /// How long it allows it, and `None` for an invocation that names no allowance at all,
    /// which is allowed the published default.
    timeout: Option<i32>,
    /// The `CommandExecutionStatus` the answer closes with.
    status: &'static str,
    /// The exit code it closes with.
    exit_code: i32,
    /// Text the command would have written only AFTER the point it was cut short at, which an
    /// answer of a command the runtime ended therefore never carries.
    never_written: Option<&'static str>,
}

/// RULE: a command the RUNTIME ended for passing the time the invocation allowed it reports no
/// status of the program's own — the stream closes with the platform's own exit code together
/// with `TIMED_OUT` — while a command that reached its own end closes with the status that
/// program chose.
///
/// `ContentStopEvent$exitCode` is documented as "an exit code of 0 indicates successful
/// execution, -1 indicates a platform error, and values greater than 0 indicate
/// command-specific errors" (source: smithy_query query="shape" shape="ContentStopEvent"), so
/// the value a command the platform cut short closes with is the model's own.
///
/// The rows span what the rule generalises over: how long the invocation allowed the command
/// (the published minimum, a few seconds, and the published DEFAULT for an invocation that
/// named none), the FORM of the wait that passed it (one wait, two that sum past it, a wait
/// after a write to each stream), the status the program WOULD have chosen had it reached its
/// own end, and — the rows that keep the rule from being "always -1" — commands that did reach
/// their own end, with and without a wait inside the allowance.
#[tokio::test]
async fn a_command_the_runtime_ended_for_time_closes_on_the_platforms_own_exit_code() {
    let router = emulator();
    let runtime = create_runtime(&router, "timeoutProbe", code_artifact()).await;
    let platform = agentcore::state::PLATFORM_ENDED_EXIT_CODE;

    let rows = [
        Ended {
            case: "one wait past the published minimum allowance",
            command: "/bin/sh -c 'sleep 8; echo late'",
            timeout: Some(1),
            status: agentcore::state::COMMAND_TIMED_OUT,
            exit_code: platform,
            never_written: Some("late"),
        },
        Ended {
            case: "two waits summing past the allowance",
            command: "/bin/sh -c 'echo first; sleep 1; echo second; sleep 9; echo late'",
            timeout: Some(2),
            status: agentcore::state::COMMAND_TIMED_OUT,
            exit_code: platform,
            never_written: Some("late"),
        },
        Ended {
            case: "a wait after a write to each stream",
            command: "/bin/sh -c 'echo out; echo err >&2; sleep 9; echo late'",
            timeout: Some(1),
            status: agentcore::state::COMMAND_TIMED_OUT,
            exit_code: platform,
            never_written: Some("late"),
        },
        Ended {
            case: "a command whose own last word is a non-zero status",
            command: "/bin/sh -c 'sleep 9; exit 7'",
            timeout: Some(1),
            status: agentcore::state::COMMAND_TIMED_OUT,
            exit_code: platform,
            never_written: None,
        },
        Ended {
            case: "an invocation naming no allowance, whose command waits past the default",
            command: "/bin/sh -c 'sleep 3000; echo late'",
            timeout: None,
            status: agentcore::state::COMMAND_TIMED_OUT,
            exit_code: platform,
            never_written: Some("late"),
        },
        Ended {
            case: "a command that reached its own end after a wait inside the allowance",
            command: "/bin/sh -c 'sleep 1; echo done; exit 7'",
            timeout: Some(60),
            status: agentcore::state::COMMAND_COMPLETED,
            exit_code: 7,
            never_written: None,
        },
        Ended {
            case: "a command that reached its own end with no wait at all",
            command: "/bin/sh -c 'echo done'",
            timeout: Some(60),
            status: agentcore::state::COMMAND_COMPLETED,
            exit_code: 0,
            never_written: None,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Ended {
            case,
            command,
            timeout,
            status,
            exit_code,
            never_written,
        } = row;
        // One session per row, so what a row is answered is its own command's doing.
        // `SessionType` is 33..256 characters.
        let session = format!("command-timeout-session-{index:0>12}");
        let mut body = json!({"command": command});
        if let Some(timeout) = timeout {
            body["timeout"] = json!(timeout);
        }
        let call = invoke_command(&router, &runtime, None, Some(&session), body).await;
        let answered = served(case, &call);
        assert_eq!(
            (answered.exit_code, answered.status.as_str()),
            (i64::from(exit_code), status),
            "case {case:?}: expected the stream to close on exit {exit_code} and {status:?}, got \
             exit {} and {:?} with {:?} / {:?}",
            answered.exit_code,
            answered.status,
            answered.stdout,
            answered.stderr
        );
        if let Some(never_written) = never_written {
            assert!(
                !answered.stdout.contains(never_written),
                "case {case:?}: what the command would have written after it was cut short must \
                 not arrive, got {:?}",
                answered.stdout
            );
        }
    }
}

/// The working tree belongs to the SESSION: a file one command wrote is a file the next
/// command of that session reads, and no command of another session can see it. An invocation
/// that names no session of its own runs in one this service mints for it.
#[tokio::test]
async fn the_working_tree_belongs_to_the_session_the_command_ran_in() {
    let router = emulator();
    let runtime = create_runtime(&router, "treeProbe", code_artifact()).await;
    let session = "command-tree-session-0123456789abc";
    let other = "command-tree-session-9876543210zyx";

    let wrote = invoke_command(
        &router,
        &runtime,
        None,
        Some(session),
        json!({"command": "/bin/sh -c 'echo written-by-the-first-command > notes.txt'"}),
    )
    .await;
    let answered = served("the first command of the session", &wrote);
    assert_eq!(
        (answered.exit_code, answered.stdout.as_str()),
        (0, ""),
        "case \"the first command of the session\": expected a silent success, got {:?}",
        answered.stdout
    );

    let read = invoke_command(
        &router,
        &runtime,
        None,
        Some(session),
        json!({"command": "cat notes.txt"}),
    )
    .await;
    let answered = served("the next command of the same session", &read);
    assert_eq!(
        answered.stdout, "written-by-the-first-command\n",
        "case \"the next command of the same session\": expected the file the first command \
         wrote, got {:?}",
        answered.stdout
    );

    let elsewhere = invoke_command(
        &router,
        &runtime,
        None,
        Some(other),
        json!({"command": "cat notes.txt"}),
    )
    .await;
    let answered = served("a command of another session", &elsewhere);
    assert_eq!(
        answered.stdout, "",
        "case \"a command of another session\": expected it to read nothing, got {:?}",
        answered.stdout
    );
    assert_ne!(
        answered.exit_code, 0,
        "case \"a command of another session\": expected a failure, got {:?}",
        answered.exit_code
    );

    // An invocation naming no session runs in one this service minted, which the answer
    // reports so a later call can address it.
    let minted = invoke_command(&router, &runtime, None, None, json!({"command": "echo hi"})).await;
    let answered = served("an invocation naming no session", &minted);
    assert!(
        (1..=100).contains(&answered.session.len())
            && answered
                .session
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_')),
        "case \"an invocation naming no session\": expected a minted session id inside \
         `SessionId`, got {:?}",
        answered.session
    );
}

/// A session a `StopRuntimeSession` ENDED runs nothing more: a command naming it establishes
/// a fresh session under that id, so nothing the stopped session's tree held is readable
/// through it afterwards.
#[tokio::test]
async fn a_stopped_session_is_not_revived_by_a_later_command() {
    let router = emulator();
    let runtime = create_runtime(&router, "stoppedProbe", code_artifact()).await;
    let session = "command-stopped-session-0123456789";

    let wrote = invoke_command(
        &router,
        &runtime,
        None,
        Some(session),
        json!({"command": "/bin/sh -c 'echo held-by-the-stopped-session > notes.txt'"}),
    )
    .await;
    let answered = served("the command of the session that is stopped next", &wrote);
    assert_eq!(
        answered.exit_code, 0,
        "case \"the command of the session that is stopped next\": expected a success, got {:?}",
        answered.exit_code
    );

    // `StopRuntimeSession`: `POST /runtimes/{agentRuntimeArn}/stopruntimesession` (source:
    // smithy_query query="operation" operation="StopRuntimeSession": `http`).
    let stopped = send(
        &router,
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &format!("/runtimes/{}/stopruntimesession", label(&runtime)),
        &[(SESSION_HEADER, session)],
        Some(json!({})),
    )
    .await;
    assert_eq!(
        stopped.status,
        200,
        "setup: the stop must be served, got {} with {:?}",
        stopped.status,
        stopped.json()
    );

    let after = invoke_command(
        &router,
        &runtime,
        None,
        Some(session),
        json!({"command": "cat notes.txt"}),
    )
    .await;
    let answered = served("a command naming the stopped session", &after);
    assert_eq!(
        answered.stdout, "",
        "case \"a command naming the stopped session\": expected the stopped session's tree to \
         be gone, got {:?}",
        answered.stdout
    );
    assert_ne!(
        answered.exit_code, 0,
        "case \"a command naming the stopped session\": expected a failure, got {:?}",
        answered.exit_code
    );
}

/// A command sent to a runtime this account does not hold, or to an alias no endpoint of one
/// answers, is refused with the modelled 404 that names the alias it asked for and the agent
/// it asked for it on — in this service's own `restJson1` error envelope.
#[tokio::test]
async fn a_command_naming_no_runtime_or_no_endpoint_is_refused_with_404() {
    let router = emulator();
    let held = create_runtime(&router, "refusalProbe", code_artifact()).await;
    let ghost = "arn:aws:bedrock-agentcore:us-east-1:000000000000:runtime/ghostRuntime-9z8y7x6w5v";

    // (case, the ARN the request addressed, the qualifier it named, the alias the refusal
    //  names)
    let rows: [(&str, &str, Option<&str>, &str); 3] = [
        (
            "an ARN naming a runtime nothing created",
            ghost,
            None,
            "DEFAULT",
        ),
        (
            "an ARN naming a runtime nothing created, under an alias of its own",
            ghost,
            Some("prod"),
            "prod",
        ),
        (
            "a runtime the account holds, under an alias no endpoint of it answers",
            &held,
            Some("staging"),
            "staging",
        ),
    ];
    for (case, arn, qualifier, alias) in rows {
        let call = invoke_command(
            &router,
            arn,
            qualifier,
            Some("command-refusal-session-0123456789"),
            json!({"command": "echo hello"}),
        )
        .await;
        assert_eq!(
            call.status,
            404,
            "case {case:?}: expected HTTP 404, got {} with {:?}",
            call.status,
            call.json()
        );
        assert_eq!(
            call.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled 404 shape, got {:?}",
            call.error_code()
        );
        assert_eq!(
            call.media_type(),
            "application/json",
            "case {case:?}: expected this service's restJson1 error envelope, got {:?}",
            call.header("content-type")
        );
        let expected =
            format!("No endpoint or agent found with qualifier '{alias}' for agent '{arn}'");
        assert_eq!(
            call.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            call.message()
        );
    }

    // A value that is no ARN is the runtime's `agentRuntimeId` instead, which names no
    // account of its own: without the `accountId` the request may state beside it, it
    // addresses nothing, so it is a REFUSED VALUE rather than an agent that could not be
    // found.
    let malformed = invoke_command(
        &router,
        "not-an-arn",
        None,
        Some("command-refusal-session-0123456789"),
        json!({"command": "echo hello"}),
    )
    .await;
    assert_eq!(
        (malformed.status, malformed.error_code()),
        (400, "ValidationException".to_string()),
        "case \"a value that is no ARN at all\": expected the modelled 400, got {} with {:?}",
        malformed.status,
        malformed.json()
    );
    assert_eq!(
        malformed.message(),
        "accountID is required when agentRuntimeArn is provided as agentId instead of \
         agentRuntimeArn",
        "case \"a value that is no ARN at all\": expected the account requirement, got {:?}",
        malformed.message()
    );
}

/// A runtime deployed from a container image runs no command here — this emulator starts no
/// container — so the invocation is refused in the modelled class for a runtime client that
/// could not reach what it was configured against, rather than answered with output nothing
/// produced.
#[tokio::test]
async fn a_runtime_deployed_from_a_container_image_runs_no_command() {
    let router = emulator();
    let runtime = create_runtime(
        &router,
        "containerProbe",
        json!({
            "containerConfiguration": {
                "containerUri": "000000000000.dkr.ecr.us-east-1.amazonaws.com/agent:1"
            }
        }),
    )
    .await;

    let call = invoke_command(
        &router,
        &runtime,
        None,
        Some("command-container-session-0123456"),
        json!({"command": "echo hello"}),
    )
    .await;
    assert_eq!(
        call.status,
        424,
        "expected the modelled 424 for a deployment nothing here runs, got {} with {:?}",
        call.status,
        call.json()
    );
    assert_eq!(
        call.error_code(),
        "RuntimeClientError",
        "expected RuntimeClientError, got {:?}",
        call.error_code()
    );
    assert!(
        call.message().contains("container"),
        "expected the refusal to say what could not be run, got {:?}",
        call.message()
    );
}

/// A request the model refuses before any handler runs is still refused as this service's
/// modelled `ValidationException`: the command is `@required` on the body the invocation
/// carries.
#[tokio::test]
async fn an_invocation_carrying_no_command_is_refused_with_400() {
    let router = emulator();
    let runtime = create_runtime(&router, "validationProbe", code_artifact()).await;

    let call = invoke_command(
        &router,
        &runtime,
        None,
        Some("command-validation-session-01234"),
        json!({}),
    )
    .await;
    assert_eq!(
        call.status,
        400,
        "expected HTTP 400 for a body naming no command, got {} with {:?}",
        call.status,
        call.json()
    );
    assert_eq!(
        call.error_code(),
        "ValidationException",
        "expected ValidationException, got {:?}",
        call.error_code()
    );
    assert_eq!(
        call.message(),
        "1 validation error detected: Value at 'body.command' failed to satisfy constraint: \
         Member must not be null",
        "expected the member path of the absent member, got {:?}",
        call.message()
    );
}

/// What a 424 says for a command the RUNTIME could not run: fixed text for this error class,
/// with nothing of the request in it.
const RUNTIME_FAULT: &str =
    "Received error (500) from runtime. Please check your CloudWatch logs for more information.";

/// RULE: a command whose own program the runtime provides nothing for does not run at all, so
/// the invocation is refused in the modelled class for a runtime that answered the service with
/// a fault — not served as a stream closing on some exit code. The session it was addressed to
/// is untouched by it, so a later command of that session still runs.
///
/// The rows span the forms such a command is written in: an absolute path the deployment does
/// not contain, one carrying operands, and a bare name nothing resolves.
#[tokio::test]
async fn a_command_naming_a_program_the_runtime_has_none_of_is_refused_with_424() {
    let router = emulator();
    let runtime = create_runtime(&router, "missingProgramProbe", code_artifact()).await;
    let session = "command-missing-program-session-01";

    // The session holds a file of its own first, so what the refusals below leave it is
    // observable.
    let held = invoke_command(
        &router,
        &runtime,
        None,
        Some(session),
        json!({"command": "/bin/sh -c 'echo held-by-the-session > notes.txt'"}),
    )
    .await;
    assert_eq!(
        served("the command establishing the session", &held).exit_code,
        0,
        "setup: the command establishing the session must be served"
    );

    // (case, the command line the invocation sends)
    let rows: [(&str, &str); 3] = [
        (
            "an absolute path the deployment does not contain",
            "/opt/absent-probe/run",
        ),
        (
            "the same path with operands after it",
            "/opt/absent-probe/run --mode probe",
        ),
        ("a bare name nothing resolves", "definitely-not-a-utility"),
    ];
    for (case, command) in rows {
        let call = invoke_command(
            &router,
            &runtime,
            None,
            Some(session),
            json!({"command": command, "timeout": 30}),
        )
        .await;
        assert_eq!(
            call.status,
            424,
            "case {case:?}: expected the modelled 424, got {} with {:?}",
            call.status,
            call.json()
        );
        assert_eq!(
            call.error_code(),
            "RuntimeClientError",
            "case {case:?}: expected RuntimeClientError, got {:?}",
            call.error_code()
        );
        assert_eq!(
            call.message(),
            RUNTIME_FAULT,
            "case {case:?}: expected the runtime's own fault wording, got {:?}",
            call.message()
        );
        assert_eq!(
            call.media_type(),
            "application/json",
            "case {case:?}: a refusal is the service's own error body, got {:?}",
            call.media_type()
        );
    }

    // The session stayed usable, holding exactly what the command before the refusals left.
    let after = invoke_command(
        &router,
        &runtime,
        None,
        Some(session),
        json!({"command": "cat notes.txt", "timeout": 30}),
    )
    .await;
    let answered = served("a command after the refusals", &after);
    assert_eq!(
        (answered.exit_code, answered.stdout.as_str()),
        (0, "held-by-the-session\n"),
        "case \"a command after the refusals\": expected the session's own file, got exit {} \
         with {:?}",
        answered.exit_code,
        answered.stdout
    );
}

/// RULE: the time an invocation allows its command is held to the range that member publishes —
/// 1 to 3600 seconds — and a value outside it refuses the call BEFORE anything runs, so the
/// command it carried leaves nothing of itself in the session; the published bounds themselves
/// are allowed.
///
/// The rows span the range: each published bound, one value past each of them, and one far
/// outside.
#[tokio::test]
async fn a_command_timeout_outside_the_published_range_is_refused_before_anything_runs() {
    let router = emulator();
    let runtime = create_runtime(&router, "timeoutProbe", code_artifact()).await;
    let session = "command-timeout-session-0123456789";

    // (case, the timeout the body states, whether the invocation is allowed)
    let rows: [(&str, i64, bool); 6] = [
        ("one below the published minimum", 0, false),
        ("a negative allowance", -1, false),
        ("one past the published maximum", 3_601, false),
        ("far past the published maximum", 86_400, false),
        ("the published minimum", 1, true),
        ("the published maximum", 3_600, true),
    ];
    for (case, timeout, allowed) in rows {
        // A side effect the command would leave if it ran, named for its own row.
        let flag = format!("/tmp/flag-{}", timeout.rem_euclid(100_000));
        let call = invoke_command(
            &router,
            &runtime,
            None,
            Some(session),
            json!({"command": format!("touch {flag}"), "timeout": timeout}),
        )
        .await;
        if allowed {
            let answered = served(case, &call);
            assert_eq!(
                answered.exit_code, 0,
                "case {case:?}: expected the command to be performed, got {:?}",
                answered.exit_code
            );
        } else {
            assert_eq!(
                (call.status, call.error_code()),
                (400, "ValidationException".to_string()),
                "case {case:?}: expected the modelled 400, got {} with {:?}",
                call.status,
                call.json()
            );
            assert_eq!(
                call.message(),
                format!("Command timeout must be between 1 and 3600 seconds. Provided: {timeout}"),
                "case {case:?}: expected the range wording, got {:?}",
                call.message()
            );
        }

        // What the refused command would have done never happened; what an allowed one did is
        // there.
        let probe = invoke_command(
            &router,
            &runtime,
            None,
            Some(session),
            json!({"command": format!("test -e {flag}"), "timeout": 30}),
        )
        .await;
        let answered = served(case, &probe);
        assert_eq!(
            answered.exit_code,
            i64::from(!allowed),
            "case {case:?}: expected the file to be {} the session, got exit {}",
            if allowed { "in" } else { "absent from" },
            answered.exit_code
        );
    }
}

/// The `AgentManagedRuntimeType` the enum names that this emulator holds no engine for, so a
/// container of it ships no interpreter here (source: smithy_query query="shape"
/// shape="AgentManagedRuntimeType").
const NODE_RUNTIME: &str = "NODE_22";

/// A code deployment on `runtime`, which is what the container serving it is an installation
/// of.
fn code_artifact_on(runtime: &str) -> Value {
    json!({
        "codeConfiguration": {
            "code": {"s3": {"bucket": "agent-code", "prefix": "probe/"}},
            "runtime": runtime,
            "entryPoint": ["main.py"],
        }
    })
}

/// The chunk events one served command answered with, in order: the member each frame's payload
/// carries.
fn chunk_events(case: &str, call: &Call) -> Vec<String> {
    decode_frames(case, &call.body)
        .into_iter()
        .map(|(_, payload)| {
            payload
                .as_object()
                .and_then(|members| members.keys().next().cloned())
                .unwrap_or_default()
        })
        .collect()
}

/// One row of the interpreter table below.
struct Interpreted {
    case: &'static str,
    /// The command line the invocation sends.
    command: &'static str,
    /// What the program wrote to standard output.
    stdout: &'static str,
    /// The status the command ended on.
    exit_code: i64,
    /// The chunk events the answer carries, in order.
    events: &'static [&'static str],
    /// A file the command left in the session's filesystem, read back by a later command of the
    /// same session.
    left: Option<(&'static str, &'static str)>,
}

/// RULE: a command runs in the CONTAINER the version it was sent to was deployed out of, so the
/// programs that container provides — the interpreter of the managed runtime it is an
/// installation of above all — are programs the command line resolves and RUNS: what the
/// program wrote travels as the increments of the stream, the status it ended on closes it, and
/// a file it wrote is in the session's own filesystem for the next command. A command that wrote
/// to neither stream carries NO increment at all, and a managed runtime this emulator holds no
/// engine for provides no such program, so a line naming one did not run.
///
/// The rows span what the rule generalises over: the FORM the line hands a program to the
/// interpreter in (inline, on standard input, as a file of the session's filesystem), whether
/// the program reads the session (its environment, the stage before it in a pipeline) or writes
/// it, how it ended, and which managed runtime the deployment names.
#[tokio::test]
async fn a_command_runs_the_interpreter_its_runtimes_container_provides() {
    let router = emulator();
    let runtime = create_runtime(&router, "interpreterProbe", code_artifact()).await;
    let session = "command-interpreter-session-01234";

    let rows = [
        Interpreted {
            case: "an inline program",
            command: "python3 -c 'print(6 * 7)'",
            stdout: "42\n",
            exit_code: 0,
            events: &["contentStart", "contentDelta", "contentStop"],
            left: None,
        },
        Interpreted {
            case: "a program read on standard input",
            command: "/bin/sh -c 'python3 - <<PROGRAM\nprint(\"read-on-stdin\")\nPROGRAM\n'",
            stdout: "read-on-stdin\n",
            exit_code: 0,
            events: &["contentStart", "contentDelta", "contentStop"],
            left: None,
        },
        Interpreted {
            case: "a program held as a file of the session's filesystem",
            command: "/bin/sh -c \"printf '%s\\n' \\\"print('from-a-file')\\\" > \
                      /tmp/program.py && python3 /tmp/program.py\"",
            stdout: "from-a-file\n",
            exit_code: 0,
            events: &["contentStart", "contentDelta", "contentStop"],
            left: Some(("/tmp/program.py", "print('from-a-file')\n")),
        },
        Interpreted {
            case: "a program reading the environment the runtime gives it",
            command: "python3 -c 'import os; print(os.environ.get(\"AGENT_STAGE\", \"\"))'",
            stdout: "probe\n",
            exit_code: 0,
            events: &["contentStart", "contentDelta", "contentStop"],
            left: None,
        },
        Interpreted {
            case: "a program reading the stage before it in a pipeline",
            command: "/bin/sh -c \"echo piped | python3 -c 'import sys; \
                      print(sys.stdin.read().strip())'\"",
            stdout: "piped\n",
            exit_code: 0,
            events: &["contentStart", "contentDelta", "contentStop"],
            left: None,
        },
        Interpreted {
            case: "a program that wrote nothing and left a file behind",
            command: "python3 -c 'open(\"/tmp/mark\", \"w\").write(\"kept\\n\")'",
            stdout: "",
            exit_code: 0,
            events: &["contentStart", "contentStop"],
            left: Some(("/tmp/mark", "kept\n")),
        },
        Interpreted {
            case: "a program that raised",
            command: "python3 -c 'raise RuntimeError(\"no\")'",
            stdout: "",
            exit_code: 1,
            events: &["contentStart", "contentDelta", "contentStop"],
            left: None,
        },
    ];

    for row in rows {
        let Interpreted {
            case,
            command,
            stdout,
            exit_code,
            events,
            left,
        } = row;
        let call = invoke_command(
            &router,
            &runtime,
            None,
            Some(session),
            json!({"command": command, "timeout": 60}),
        )
        .await;
        let answered = served(case, &call);
        assert_eq!(
            (answered.stdout.as_str(), answered.exit_code),
            (stdout, exit_code),
            "case {case:?}: expected {stdout:?} and exit {exit_code}, got {:?} / {} with {:?}",
            answered.stdout,
            answered.exit_code,
            answered.stderr
        );
        let carried = chunk_events(case, &call);
        assert_eq!(
            carried, events,
            "case {case:?}: expected the chunk events {events:?}, got {carried:?}"
        );
        if let Some((path, contents)) = left {
            let read_back = invoke_command(
                &router,
                &runtime,
                None,
                Some(session),
                json!({"command": format!("cat {path}"), "timeout": 30}),
            )
            .await;
            let held = served(case, &read_back);
            assert_eq!(
                (held.exit_code, held.stdout.as_str()),
                (0, contents),
                "case {case:?}: expected {contents:?} at {path:?} in the session, got exit {} \
                 with {:?}",
                held.exit_code,
                held.stdout
            );
        }
    }

    // A deployment on a managed runtime this emulator holds no engine for: its container ships
    // no interpreter here, so the same line names a program the runtime provides none of and
    // did not run at all — the modelled 424 rather than a stream closing on some status.
    let elsewhere = create_runtime(
        &router,
        "interpreterlessProbe",
        code_artifact_on(NODE_RUNTIME),
    )
    .await;
    let refused = invoke_command(
        &router,
        &elsewhere,
        None,
        Some(session),
        json!({"command": "python3 -c 'print(1)'", "timeout": 30}),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (424, "RuntimeClientError".to_string()),
        "case \"a runtime whose container ships no interpreter\": expected the modelled 424, got \
         {} with {:?}",
        refused.status,
        refused.json()
    );
}

/// RULE: every byte a command wrote travels on the stream — the `stdout` of the increments
/// together is the whole of what the command produced, whatever it comes to and whatever lines
/// it arrives in — and the stream still opens with `contentStart` and closes with the
/// `contentStop` carrying the status the command exited with.
///
/// The rows span the sizes the rule generalises over: a block of a few bytes, one past the
/// longest line a log of this emulator carries, and one past the block a read of a character
/// device would otherwise have stopped at. A command that wrote NOTHING carries no increment at
/// all, which is the row that keeps the rule from being "always send one". Output past what one
/// increment carries arrives as several of them, so each row's events are the opening, one
/// increment per bounded piece of its output, and the close.
#[tokio::test]
async fn a_commands_whole_output_travels_on_the_stream() {
    let router = emulator();
    let runtime = create_runtime(&router, "outputSizeProbe", code_artifact()).await;

    // (case, how many bytes the command writes)
    let rows: [(&str, usize); 4] = [
        ("nothing at all", 0),
        ("a few bytes", 64),
        ("a block past the longest line a log carries", 512 * 1024),
        ("a block past one device read", 1_000_000),
    ];
    for (index, (case, bytes)) in rows.into_iter().enumerate() {
        // The opening, one increment per bounded piece of the output, and the close.
        let events: Vec<&str> = ::std::iter::once("contentStart")
            .chain((0..bytes.div_ceil(MAX_DELTA_BYTES)).map(|_| "contentDelta"))
            .chain(::std::iter::once("contentStop"))
            .collect();
        // One session per row, so what a row is answered is its own command's doing.
        let session = format!("command-output-size-session-{index:0>10}");
        let call = invoke_command(
            &router,
            &runtime,
            None,
            Some(&session),
            json!({
                "command": format!("/bin/sh -c 'head -c {bytes} /dev/zero | tr \"\\0\" a'"),
                "timeout": 600,
            }),
        )
        .await;
        let answered = served(case, &call);
        assert_eq!(
            (answered.stdout.len(), answered.exit_code, answered.status.as_str()),
            (bytes, 0, agentcore::state::COMMAND_COMPLETED),
            "case {case:?}: expected {bytes} bytes and a completed success, got {} bytes / exit \
             {} / {:?} with {:?}",
            answered.stdout.len(),
            answered.exit_code,
            answered.status,
            answered.stderr
        );
        assert!(
            answered.stdout.bytes().all(|byte| byte == b'a'),
            "case {case:?}: expected the stream to carry the bytes the command wrote"
        );
        let carried = chunk_events(case, &call);
        assert_eq!(
            carried, events,
            "case {case:?}: expected the chunk events {events:?}, got {carried:?}"
        );
    }
}

/// The increments of one served answer, per stream: the text each `contentDelta` carried for
/// standard output and for standard error, in the order the frames arrived.
fn increments_of(case: &str, call: &Call) -> (Vec<String>, Vec<String>) {
    let mut stdout: Vec<String> = Vec::new();
    let mut stderr: Vec<String> = Vec::new();
    for (_, payload) in decode_frames(case, &call.body) {
        let Some(delta) = payload.get("contentDelta") else {
            continue;
        };
        if let Some(text) = delta.get("stdout").and_then(Value::as_str) {
            stdout.push(text.to_string());
        }
        if let Some(text) = delta.get("stderr").and_then(Value::as_str) {
            stderr.push(text.to_string());
        }
    }
    (stdout, stderr)
}

/// RULE: a command's output arrives in BOUNDED increments. The runtime hands on what the
/// program writes as it is produced, so each `contentDelta` carries at most one piece of one
/// stream — output past one piece's worth arrives as several increments, in order, and the
/// pieces of a stream concatenated are exactly what the command wrote to it.
///
/// The rows span what the rule generalises over: the size of the output against the bound one
/// increment carries (inside it, exactly it, one byte past it, several pieces' worth), and which
/// streams the command wrote to, since each stream is pieced up on its own.
#[tokio::test]
async fn a_commands_output_arrives_in_bounded_increments() {
    let router = emulator();
    let runtime = create_runtime(&router, "outputDeltaProbe", code_artifact()).await;

    // (case, bytes written to standard output, bytes written to standard error)
    let rows: [(&str, usize, usize); 5] = [
        ("one byte inside what an increment carries", MAX_DELTA_BYTES - 1, 0),
        ("exactly what an increment carries", MAX_DELTA_BYTES, 0),
        ("one byte past what an increment carries", MAX_DELTA_BYTES + 1, 0),
        ("four increments' worth", 4 * MAX_DELTA_BYTES, 0),
        ("both streams, each past one increment", 3 * MAX_DELTA_BYTES, 2 * MAX_DELTA_BYTES),
    ];

    for (index, (case, out_bytes, err_bytes)) in rows.into_iter().enumerate() {
        // One session per row, so what a row is answered is its own command's doing.
        let session = format!("command-delta-bound-session-{index:0>10}");
        let line = format!(
            "/bin/sh -c 'head -c {out_bytes} /dev/zero | tr \"\\0\" a; head -c {err_bytes} \
             /dev/zero | tr \"\\0\" b >&2'"
        );
        let call = invoke_command(
            &router,
            &runtime,
            None,
            Some(&session),
            json!({"command": line, "timeout": 600}),
        )
        .await;
        let answered = served(case, &call);
        assert_eq!(
            (answered.stdout.len(), answered.stderr.len()),
            (out_bytes, err_bytes),
            "case {case:?}: expected {out_bytes} bytes of output and {err_bytes} of errors, got \
             {} and {}",
            answered.stdout.len(),
            answered.stderr.len()
        );

        let (out_pieces, err_pieces) = increments_of(case, &call);
        for (stream, pieces, total) in [
            ("stdout", &out_pieces, out_bytes),
            ("stderr", &err_pieces, err_bytes),
        ] {
            assert_eq!(
                pieces.len(),
                total.div_ceil(MAX_DELTA_BYTES),
                "case {case:?}: expected {total} bytes of {stream} to arrive in {} increments, \
                 got {} with sizes {:?}",
                total.div_ceil(MAX_DELTA_BYTES),
                pieces.len(),
                pieces.iter().map(String::len).collect::<Vec<_>>()
            );
            for (at, piece) in pieces.iter().enumerate() {
                assert!(
                    !piece.is_empty() && piece.len() <= MAX_DELTA_BYTES,
                    "case {case:?}: increment {at} of {stream} carries {} bytes, outside \
                     1..={MAX_DELTA_BYTES}",
                    piece.len()
                );
            }
        }
        assert_eq!(
            (out_pieces.concat(), err_pieces.concat()),
            ("a".repeat(out_bytes), "b".repeat(err_bytes)),
            "case {case:?}: expected the increments of each stream to concatenate to what the \
             command wrote to it"
        );
    }
}

/// RULE: every byte a command wrote travels on the stream, WHATEVER the line produced it with.
/// What one command may produce is the run's own byte allowance — a run past what the answer may
/// carry is refused on its total ([`agentcore::state::response_past_the_cap_message`]) rather
/// than answered with a clipped stream — so no step between the program and the stream holds a
/// narrower ceiling of its own that would silently drop the rest of the output.
///
/// The rows span the ways a line produces output, which is what the rule generalises over: a
/// counted read of a character device, the interpreter the container provides writing one block,
/// that interpreter writing a short line at a time, a value the line EXPANDS, and a substitution
/// written straight out. Every row produces the same total, so what a row says is about the way
/// the bytes were produced and not about how many there were.
#[tokio::test]
async fn a_commands_whole_output_travels_however_the_line_produced_it() {
    let router = emulator();
    let runtime = create_runtime(&router, "outputFormProbe", code_artifact()).await;
    // Several increments' worth, so each row also says the output arrives in bounded pieces.
    let total = 8 * MAX_DELTA_BYTES;

    let forms: [(&str, String); 5] = [
        (
            "a counted read of a character device",
            format!("/bin/sh -c 'head -c {total} /dev/zero | tr \"\\0\" a'"),
        ),
        (
            "the container's interpreter writing one block",
            format!("python3 -c 'import sys; sys.stdout.write(\"a\" * {total})'"),
        ),
        (
            "the container's interpreter writing a short line at a time",
            format!(
                "python3 -c 'import sys
for _ in range({}):
    sys.stdout.write(\"a\" * 31 + chr(10))'",
                total / 32
            ),
        ),
        (
            "a value the line expands",
            format!(
                "/bin/sh -c 'v=$(head -c {total} /dev/zero | tr \"\\0\" a); printf \"%s\" \"$v\"'"
            ),
        ),
        (
            "a substitution written straight out",
            format!("/bin/sh -c 'printf \"%s\" \"$(head -c {total} /dev/zero | tr \"\\0\" a)\"'"),
        ),
    ];

    for (index, (case, command)) in forms.into_iter().enumerate() {
        // One session per row, so what a row is answered is its own command's doing.
        let session = format!("output-form-session-{index:0>13}");
        let call = invoke_command(
            &router,
            &runtime,
            None,
            Some(&session),
            json!({"command": command, "timeout": 600}),
        )
        .await;
        let answered = served(case, &call);
        assert_eq!(
            (answered.stdout.len(), answered.exit_code),
            (total, 0),
            "case {case:?}: expected the {total} bytes the command wrote and a success, got {} \
             bytes / exit {} with {:?}",
            answered.stdout.len(),
            answered.exit_code,
            answered.stderr
        );
        assert!(
            answered.stdout.bytes().all(|byte| byte == b'a' || byte == b'\n'),
            "case {case:?}: expected the stream to carry the bytes the command wrote"
        );
        let (pieces, _) = increments_of(case, &call);
        assert_eq!(
            pieces.len(),
            total.div_ceil(MAX_DELTA_BYTES),
            "case {case:?}: expected {total} bytes to arrive in {} increments, got {} with sizes \
             {:?}",
            total.div_ceil(MAX_DELTA_BYTES),
            pieces.len(),
            pieces.iter().map(String::len).collect::<Vec<_>>()
        );
    }
}

/// One frame of a served stream: its `:message-type`, the member it carries and its payload —
/// read the way an SDK's decoder reads them, which is what tells an in-band EXCEPTION from an
/// event of the command.
type Frame = (String, String, Value);

/// The frames of `body`, including the exception ones [`decode_frames`] refuses.
fn frames_of(case: &str, body: &[u8]) -> Vec<Frame> {
    let mut buffer = bytes::Bytes::copy_from_slice(body);
    let mut decoded = Vec::new();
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
        decoded.push((
            header(":message-type").unwrap_or_default(),
            header(":event-type")
                .or_else(|| header(":exception-type"))
                .unwrap_or_default(),
            serde_json::from_slice(message.payload()).unwrap_or(Value::Null),
        ));
    }
    decoded
}

/// RULE: a command whose output comes to more than one answer may carry is not delivered: the
/// invocation itself is served, so the runtime reports what it could not deliver IN BAND — the
/// stream opens, carries the modelled `runtimeClientError` member framed as an exception, and
/// closes with no `contentStop`, because the output is what could not be delivered. The
/// sentence states the total the run came to beside the published maximum.
///
/// One byte decides it, which is the point: the row below the cap is served as a stream of its
/// own output (the table above covers the sizes), and the row one byte past it is refused.
#[tokio::test]
async fn a_command_past_the_response_cap_is_refused_on_the_stream_it_opened() {
    let router = emulator();
    let runtime = create_runtime(&router, "responseCapProbe", code_artifact()).await;
    let case = "a run one byte past the published maximum";
    // The published maximum this plane delivers, and one byte more than it.
    let cap = agentcore::state::MAX_RESPONSE_BYTES;
    let bytes = cap + 1;

    let call = invoke_command(
        &router,
        &runtime,
        None,
        Some("command-response-cap-session-0123"),
        json!({
            "command": format!("/bin/sh -c 'head -c {bytes} /dev/zero | tr \"\\0\" a'"),
            "timeout": 600,
        }),
    )
    .await;
    assert_eq!(
        call.status,
        200,
        "case {case:?}: the invocation itself is served, got {} with {:?}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    assert_eq!(
        call.media_type(),
        EVENT_STREAM,
        "case {case:?}: expected an event-stream body, got {:?}",
        call.header("content-type")
    );
    let frames = frames_of(case, &call.body);
    let carried: Vec<(&str, &str)> = frames
        .iter()
        .map(|(message_type, member, _)| (message_type.as_str(), member.as_str()))
        .collect();
    assert_eq!(
        carried,
        vec![("event", CHUNK), ("exception", "runtimeClientError")],
        "case {case:?}: expected the stream to open and then carry the refusal, got {frames:?}"
    );
    assert!(
        frames[0].2.get("contentStart").is_some(),
        "case {case:?}: the stream opens the way every served one does, got {:?}",
        frames[0].2
    );
    assert_eq!(
        frames[1].2.get("message").and_then(Value::as_str),
        Some(
            format!(
                "Total response size of {bytes} bytes exceeds the maximum allowed size of {cap} \
                 bytes"
            )
            .as_str()
        ),
        "case {case:?}: expected the refusal to state the run's own total, got {:?}",
        frames[1].2
    );
    assert!(
        frames
            .iter()
            .all(|(_, _, payload)| payload.get("contentStop").is_none()),
        "case {case:?}: the output is what could not be delivered, so nothing closes it, got \
         {frames:?}"
    );

    // The session the refused command ran in is still usable: the command RAN, and the next
    // command of that session is served.
    let after = invoke_command(
        &router,
        &runtime,
        None,
        Some("command-response-cap-session-0123"),
        json!({"command": "echo after", "timeout": 30}),
    )
    .await;
    let answered = served("a command after the refusal", &after);
    assert_eq!(
        (answered.stdout.as_str(), answered.exit_code),
        ("after\n", 0),
        "case \"a command after the refusal\": expected the session to stay usable, got {:?}",
        answered.stdout
    );
}
