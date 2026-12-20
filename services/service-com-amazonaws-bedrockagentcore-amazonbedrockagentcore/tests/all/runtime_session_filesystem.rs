// SPDX-License-Identifier: CC0-1.0

//! The FILESYSTEM of one agent-runtime session, shared by every call of that session.
//!
//! THE RULE under test: a runtime session has ONE filesystem, and every call of that session
//! works over it — the shell commands sent to the session (`InvokeAgentRuntimeCommand`) and
//! the invocations delivered to the agent running in it (`InvokeAgentRuntime`) alike, because
//! on AWS they all run in the one container the session is served by. So a file a command
//! wrote is a file the agent reads when it is next invoked in that session, and a file the
//! agent wrote is one a later command of the session finds; a call of another session sees
//! neither.
//!
//! The rows span what the rule generalises over: the DIRECTION the file crosses (a command's
//! file read by the agent, the agent's file read by a command) and WHOSE session it is (the
//! session that wrote it, and another session of the same runtime).
//!
//! The agent is a real deployment: its module is stored in object storage, read back out of it
//! by the control plane that owns the artifact, and RUN in the contained interpreter — what it
//! answers is what that code produced, so the file contents asserted here crossed the
//! filesystem rather than being composed anywhere.

use aws_smithy_eventstream::frame::read_message_from;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The region every call signs for.
const REGION: &str = "us-east-1";

/// The bucket the agent's code is stored in, and the prefix under it.
const BUCKET: &str = "agent-code";
/// See [`BUCKET`].
const PREFIX: &str = "session-probe/";

/// The `AgentManagedRuntimeType` the deployment names.
const PYTHON_RUNTIME: &str = "PYTHON_3_12";

/// The role the created runtime carries, inside `RoleArn`'s own pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRuntimeRole";

/// The header the session every call of this suite runs in travels in.
const SESSION_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id";

/// Where the command writes the file the agent reads, and where the agent writes the one a
/// later command reads. Both are under the one writable directory the runtime gives the
/// deployed code.
const WRITTEN_BY_THE_COMMAND: &str = "/tmp/session/from-the-command";
/// See [`WRITTEN_BY_THE_COMMAND`].
const WRITTEN_BY_THE_AGENT: &str = "/tmp/session/from-the-agent";

/// What the command writes into the session's filesystem.
const COMMAND_WROTE: &str = "written-by-the-command";

/// What the agent writes into it while serving an invocation.
const AGENT_WROTE: &str = "written-by-the-agent";

/// The deployed agent: it answers with the contents of the file the invocation names, and
/// writes one of its own into the session's filesystem while serving.
const AGENT_SOURCE: &str = r#"
"""A probe agent that reads and writes the filesystem of the session it runs in."""

import os


def answer(payload, context):
    asked = ""
    raises = False
    if isinstance(payload, dict):
        asked = str(payload.get("read") or "")
        raises = bool(payload.get("raise"))
    if raises:
        raise RuntimeError("the probe agent was asked to fail")
    held = ""
    if asked:
        try:
            with open(asked) as handle:
                held = handle.read()
        except OSError:
            held = ""
    try:
        os.makedirs("/tmp/session", exist_ok=True)
        with open("/tmp/session/from-the-agent", "w") as handle:
            handle.write("written-by-the-agent\n")
    except OSError:
        pass
    return {"held": held}
"#;

/// The emulator: both AgentCore planes and the object storage the artifact lives in, over one
/// shared engine, exactly as the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One request, signed for `signing_name`.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> (u16, bytes::Bytes) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        );
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::copy_from_slice(body))
                .expect("build the request"),
        )
        .await;
    (response.status().as_u16(), response.body().clone())
}

/// Store the agent's module in object storage, the way a deployment's artifact is stored.
async fn given_artifact(router: &MultiServiceRouter) {
    let host = format!("s3.{REGION}.amazonaws.com");
    // `us-east-1` is the location a bucket has when the request states none: a
    // `CreateBucketConfiguration` naming it is the one constraint object storage refuses.
    let (created, _) = send(router, "s3", &host, "PUT", &format!("/{BUCKET}"), &[], &[]).await;
    assert!(
        created == 200 || created == 409,
        "setup: expected 200 or 409 from CreateBucket, got {created}"
    );
    let (stored, body) = send(
        router,
        "s3",
        &host,
        "PUT",
        &format!("/{BUCKET}/{PREFIX}main.py"),
        &[("content-type", "text/x-python")],
        AGENT_SOURCE.as_bytes(),
    )
    .await;
    assert_eq!(
        stored,
        200,
        "setup: expected 200 from PutObject, got {stored} with {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// `PUT /runtimes/` on the CONTROL plane, and the ARN it minted.
async fn create_runtime(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = send(
        router,
        "bedrock-agentcore",
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/runtimes/",
        &[("content-type", "application/json")],
        json!({
            "agentRuntimeName": name,
            "roleArn": ROLE_ARN,
            "agentRuntimeArtifact": {
                "codeConfiguration": {
                    "code": {"s3": {"bucket": BUCKET, "prefix": PREFIX}},
                    "runtime": PYTHON_RUNTIME,
                    "entryPoint": ["main.py", "answer"],
                }
            },
            "networkConfiguration": {"networkMode": "PUBLIC"},
        })
        .to_string()
        .as_bytes(),
    )
    .await;
    let created: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    assert_eq!(
        status, 202,
        "setup: CreateAgentRuntime({name:?}) must be accepted, got {status} with {created:?}"
    );
    created["agentRuntimeArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateAgentRuntime answered no ARN: {created:?}"))
        .to_string()
}

/// `POST /runtimes/{agentRuntimeArn}/commands`, and the standard output the command wrote.
async fn command(
    case: &str,
    router: &MultiServiceRouter,
    runtime: &str,
    session: &str,
    line: &str,
) -> String {
    let (status, body) = send(
        router,
        "bedrock-agentcore",
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &format!("/runtimes/{}/commands", label(runtime)),
        &[
            ("content-type", "application/json"),
            (SESSION_HEADER, session),
        ],
        json!({ "command": line }).to_string().as_bytes(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: expected HTTP 200 from the command, got {status} with {:?}",
        String::from_utf8_lossy(&body)
    );
    let mut buffer = bytes::Bytes::copy_from_slice(&body);
    let mut stdout = String::new();
    while !buffer.is_empty() {
        let message = read_message_from(&mut buffer).unwrap_or_else(|error| {
            panic!("case {case:?}: the body must decode as event-stream frames: {error}")
        });
        let payload: Value = serde_json::from_slice(message.payload()).unwrap_or(Value::Null);
        if let Some(text) = payload
            .get("contentDelta")
            .and_then(|delta| delta.get("stdout"))
            .and_then(Value::as_str)
        {
            stdout.push_str(text);
        }
    }
    stdout
}

/// `POST /runtimes/{agentRuntimeArn}/invocations`, and the status it answered with beside the
/// document it carried.
async fn invocation(
    router: &MultiServiceRouter,
    runtime: &str,
    session: &str,
    payload: Value,
) -> (u16, Value) {
    let (status, body) = send(
        router,
        "bedrock-agentcore",
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &format!("/runtimes/{}/invocations", label(runtime)),
        &[
            ("content-type", "application/json"),
            (SESSION_HEADER, session),
        ],
        payload.to_string().as_bytes(),
    )
    .await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// `POST /runtimes/{agentRuntimeArn}/invocations`, and the document the agent answered with.
async fn invoke(
    case: &str,
    router: &MultiServiceRouter,
    runtime: &str,
    session: &str,
    payload: Value,
) -> Value {
    let (status, answered) = invocation(router, runtime, session, payload).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the invocation, got {status} with {answered:?}"
    );
    answered
}

/// A file one call of a session wrote is a file the next call of that session reads, whichever
/// of the two kinds of call wrote it — and no call of another session sees it.
#[tokio::test]
async fn the_sessions_filesystem_is_shared_by_its_commands_and_its_invocations() {
    let router = emulator();
    given_artifact(&router).await;
    let runtime = create_runtime(&router, "sessionFilesystemProbe").await;
    let session = "session-filesystem-probe-012345678";
    let other = "session-filesystem-other-987654321";

    // A command of the session writes a file, quietly.
    let wrote = command(
        "a command writing the file",
        &router,
        &runtime,
        session,
        &format!("mkdir -p /tmp/session && printf '%s\\n' {COMMAND_WROTE} > {WRITTEN_BY_THE_COMMAND}"),
    )
    .await;
    assert_eq!(
        wrote, "",
        "case \"a command writing the file\": expected a silent success, got {wrote:?}"
    );

    // The agent, invoked in that same session, READS it: the answer is the deployed code's own.
    let answered = invoke(
        "the agent reading the command's file",
        &router,
        &runtime,
        session,
        json!({ "read": WRITTEN_BY_THE_COMMAND }),
    )
    .await;
    assert_eq!(
        answered.get("held").and_then(Value::as_str),
        Some(format!("{COMMAND_WROTE}\n").as_str()),
        "case \"the agent reading the command's file\": expected the file the command wrote, got \
         {answered:?}"
    );

    // And what the agent wrote while serving that invocation is there for the next command.
    let read_back = command(
        "a command reading the agent's file",
        &router,
        &runtime,
        session,
        &format!("cat {WRITTEN_BY_THE_AGENT}"),
    )
    .await;
    assert_eq!(
        read_back,
        format!("{AGENT_WROTE}\n"),
        "case \"a command reading the agent's file\": expected the file the agent wrote, got \
         {read_back:?}"
    );

    // Another session of the same runtime holds neither file: the filesystem belongs to the
    // session, not to the runtime.
    let elsewhere = invoke(
        "an invocation of another session",
        &router,
        &runtime,
        other,
        json!({ "read": WRITTEN_BY_THE_COMMAND }),
    )
    .await;
    assert_eq!(
        elsewhere.get("held").and_then(Value::as_str),
        Some(""),
        "case \"an invocation of another session\": expected nothing to be readable, got \
         {elsewhere:?}"
    );
    let nothing = command(
        "a command of another session",
        &router,
        &runtime,
        other,
        &format!("cat {WRITTEN_BY_THE_COMMAND}"),
    )
    .await;
    assert_eq!(
        nothing, "",
        "case \"a command of another session\": expected nothing to be readable, got {nothing:?}"
    );
}

/// An invocation that answered NOTHING leaves the session's filesystem as it was: a container
/// does not delete the files of the session it serves because one invocation raised, and the
/// next command of that session still reads them.
#[tokio::test]
async fn an_invocation_that_answered_nothing_leaves_the_sessions_filesystem_alone() {
    let router = emulator();
    given_artifact(&router).await;
    let runtime = create_runtime(&router, "sessionFailureProbe").await;
    let session = "session-failure-probe-0123456789ab";

    let wrote = command(
        "a command writing the file",
        &router,
        &runtime,
        session,
        &format!(
            "mkdir -p /tmp/session && printf '%s\\n' {COMMAND_WROTE} > {WRITTEN_BY_THE_COMMAND}"
        ),
    )
    .await;
    assert_eq!(
        wrote, "",
        "case \"a command writing the file\": expected a silent success, got {wrote:?}"
    );

    // The agent RAISES, so the invocation carries no answer at all — the modelled
    // `RuntimeClientError` (424) for work the runtime could not serve.
    let (status, refused) = invocation(
        &router,
        &runtime,
        session,
        json!({ "read": WRITTEN_BY_THE_COMMAND, "raise": true }),
    )
    .await;
    assert_eq!(
        status, 424,
        "case \"an invocation the agent raised in\": expected the modelled 424, got {status} \
         with {refused:?}"
    );

    // The file the command left is still there, read back through the session's own command
    // plane.
    let read_back = command(
        "a command after the failed invocation",
        &router,
        &runtime,
        session,
        &format!("cat {WRITTEN_BY_THE_COMMAND}"),
    )
    .await;
    assert_eq!(
        read_back,
        format!("{COMMAND_WROTE}\n"),
        "case \"a command after the failed invocation\": expected the file the earlier command \
         wrote to have survived, got {read_back:?}"
    );
}
