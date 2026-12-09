// SPDX-License-Identifier: CC0-1.0

//! What the code interpreter's TASK tools answer when they cannot do what was asked, and
//! what `stopTask` answers when they can.
//!
//! THE RULES under test:
//!
//! * a tool-level failure rides on a 200 — `isError` true and a text block reading
//!   `Error executing tool <tool>: <reason>` — and the `<tool>` slot is the name the plane
//!   that serves the tool registers it under: for the asynchronous TASK tools that is their
//!   snake_case name (`stopTask` is `stop_task`, `getTask` is `get_task`), not the wire
//!   enum's camelCase spelling the workspace tools' refusals carry (the file tools' lead-in
//!   is asserted in `code_interpreter_tools.rs` / `code_interpreter_runtime.rs`);
//! * `stopTask` on a task that has reached a status nothing moves it out of reports the fixed
//!   reason `Task cannot be canceled (current status: TaskStatus.<STATUS>)`, with the status
//!   slot filled from the TASK's own state and spelled as the `TaskStatus` member — and no
//!   `taskId`, because the reason is about the task's status rather than about its identity;
//! * a task report carries the task's own state — its status, the two streams and the exit
//!   status once its command exited; the `taskId` is reported by the call that MINTED the
//!   task, so a call the caller addressed by that id does not echo it back;
//! * a task tool whose `taskId` was never issued reports the fixed reason
//!   `Task not found: <taskId>`, whose only variable part is the id the REQUEST carried;
//! * a `stopTask` that DID cancel a task answers `isError` false with the fixed text
//!   `Successfully canceled a command execution task`, and the task then reports `taskStatus`
//!   `canceled` with both streams empty and NO `exitCode` — its command was never performed,
//!   so nothing wrote to a stream and nothing exited.
//!
//! `TaskStatus`'s values are `submitted | working | completed | canceled | failed` (source:
//! `smithy_query(query="shape", shape="TaskStatus")`), and the rows below span every status
//! nothing moves a task out of, plus an id no call ever issued.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so what is asserted is the wire behaviour a client sees.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::time::{Duration, Instant};

use super::code_interpreter_tools::{
    emulator, invoke, is_error, result_event, start_session, structured, text_of,
    SYSTEM_INTERPRETER,
};
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// Move a submitted task's due instant, so a case reaches the side of
/// `COMMAND_TASK_SPAN` it is about without waiting on the clock: `due` is when the task's
/// command falls due. This is the test reaching into the store the handlers share, not an
/// emulator behaviour.
fn set_task_due(
    engine: &engine::InMemoryEngine,
    session_id: &str,
    task_id: &str,
    due: ::std::time::SystemTime,
) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let task = store
        .code_interpreters
        .get_mut(SYSTEM_INTERPRETER)
        .and_then(|held| held.sessions.get_mut(session_id))
        .and_then(|session| session.tasks.get_mut(task_id))
        .expect("the task that was just submitted");
    task.due_at = due;
}

/// Hold a task's command well away from falling due, so a stop of it has something to
/// cancel whatever this host's speed.
fn hold_task(engine: &engine::InMemoryEngine, session_id: &str, task_id: &str) {
    let far = ::std::time::SystemTime::now() + Duration::from_secs(3_600);
    set_task_due(engine, session_id, task_id, far);
}

/// Make a task's command fall due, so the next call on the session performs it.
fn make_task_due(engine: &engine::InMemoryEngine, session_id: &str, task_id: &str) {
    let past = ::std::time::SystemTime::now() - Duration::from_secs(1);
    set_task_due(engine, session_id, task_id, past);
}

/// How long a case waits for a clock-owed transition before giving up. Generous: what is
/// asserted is that the transition HAPPENS, never how fast this host is.
const CONVERGENCE_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The `result` of one tool invocation on `session`.
async fn tool(
    router: &MultiServiceRouter,
    case: &str,
    session: &str,
    name: &str,
    arguments: Value,
) -> Value {
    let call = invoke(router, Some(session), name, arguments).await;
    result_event(case, &call)
}

/// The text of `member` in a result's `structuredContent`.
fn structured_text(result: &Value, member: &str) -> String {
    structured(result, member)
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Submit `command` as a task and answer the `taskId` the submission minted.
async fn submit(router: &MultiServiceRouter, case: &str, session: &str, command: &str) -> String {
    let submitted = tool(
        router,
        case,
        session,
        "startCommandExecution",
        json!({"command": command}),
    )
    .await;
    let task_id = structured_text(&submitted, "taskId");
    assert!(
        !task_id.is_empty(),
        "case {case:?}: a submission reports the task it minted, got {submitted}"
    );
    task_id
}

/// Poll `getTask` until the task reaches `wanted`, or the deadline passes.
async fn poll_until(
    router: &MultiServiceRouter,
    case: &str,
    session: &str,
    task_id: &str,
    wanted: &str,
) {
    let started = Instant::now();
    loop {
        let read = tool(router, case, session, "getTask", json!({"taskId": task_id})).await;
        let status = structured_text(&read, "taskStatus");
        if status == wanted {
            return;
        }
        assert!(
            started.elapsed() < CONVERGENCE_DEADLINE,
            "case {case:?}: the task stayed {status:?} rather than reaching {wanted:?}, got {read}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a `stopTask` that cancels a task answers the tool plane's fixed success sentence,
/// and the cancelled task then reports `canceled` with no exit status, because its command
/// was never performed.
#[tokio::test]
async fn a_stop_that_cancels_answers_the_fixed_success_sentence() {
    let (router, engine) = emulator();
    let session = start_session(&router, json!({})).await;
    let task_id = submit(
        &router,
        "submit-a-task-to-cancel",
        &session,
        "sh -c 'echo cancelled > marker.txt'",
    )
    .await;
    hold_task(&engine, &session, &task_id);

    let stopped = tool(
        &router,
        "stop-the-task",
        &session,
        "stopTask",
        json!({"taskId": task_id}),
    )
    .await;
    assert!(
        !is_error(&stopped),
        "a stop that cancelled a task is not an error result, got {stopped}"
    );
    assert_eq!(
        text_of(&stopped),
        "Successfully canceled a command execution task",
        "expected the fixed success sentence, got {:?}",
        text_of(&stopped)
    );
    assert_eq!(
        structured_text(&stopped, "taskStatus"),
        "canceled",
        "expected the status the task now stands in, got {stopped}"
    );
    assert_eq!(
        structured(&stopped, "exitCode"),
        &Value::Null,
        "a cancelled task's command never ran, so there is no exit status, got {stopped}"
    );
    assert_eq!(
        structured(&stopped, "executionTime"),
        &Value::Null,
        "a cancelled task's command never ran, so no time was spent on it, got {stopped}"
    );
    assert_eq!(
        (
            structured_text(&stopped, "stdout"),
            structured_text(&stopped, "stderr")
        ),
        (String::new(), String::new()),
        "a cancelled task's command wrote to neither stream, got {stopped}"
    );
    assert_eq!(
        structured(&stopped, "taskId"),
        &Value::Null,
        "the id is reported by the call that minted the task, not echoed back to the call that \
         named it, got {stopped}"
    );

    // A later read of the same task agrees with the stop: the status, the two empty streams
    // and the absent exit status are the task's own, not the stop call's wording.
    let read_back = tool(
        &router,
        "read-the-cancelled-task",
        &session,
        "getTask",
        json!({"taskId": task_id.clone()}),
    )
    .await;
    assert!(
        !is_error(&read_back),
        "a read of a cancelled task is not an error result, got {read_back}"
    );
    assert_eq!(
        (
            structured_text(&read_back, "taskStatus"),
            structured_text(&read_back, "stdout"),
            structured_text(&read_back, "stderr"),
            structured(&read_back, "exitCode").clone(),
            structured(&read_back, "taskId").clone(),
        ),
        (
            "canceled".to_string(),
            String::new(),
            String::new(),
            Value::Null,
            Value::Null
        ),
        "expected the cancelled task's own report, got {read_back}"
    );
}

/// RULE: `stopTask` on a task in a status nothing moves it out of reports the fixed
/// cannot-be-canceled reason with that status in it, under the `stop_task` lead-in.
///
/// The table's rows are the two statuses a command's own run settles in — one that ran to
/// success and one that ended non-zero — and the third status a stop can arrive at, a task
/// an earlier stop already cancelled, follows the table, because reaching it takes a stop of
/// its own.
#[tokio::test]
async fn a_stop_of_a_settled_task_names_the_status_it_is_in() {
    let (router, engine) = emulator();
    let session = start_session(&router, json!({})).await;

    // (case, the command the task carries, the status it settles in)
    let rows: [(&str, &str, &str); 2] = [
        ("a command that succeeded", "echo done", "completed"),
        ("a command that failed", "sh -c 'exit 3'", "failed"),
    ];
    for (case, command, settled) in rows {
        let task_id = submit(&router, case, &session, command).await;
        make_task_due(&engine, &session, &task_id);
        poll_until(&router, case, &session, &task_id, settled).await;
        let refused = tool(
            &router,
            case,
            &session,
            "stopTask",
            json!({"taskId": task_id.clone()}),
        )
        .await;
        assert!(
            is_error(&refused),
            "case {case:?}: a settled task cannot be stopped, got {refused}"
        );
        assert_eq!(
            text_of(&refused),
            format!(
                "Error executing tool stop_task: Task cannot be canceled (current status: \
                 TaskStatus.{})",
                settled.to_uppercase()
            ),
            "case {case:?}: expected the fixed reason with the task's own status, got {:?}",
            text_of(&refused)
        );
        assert!(
            !text_of(&refused).contains(&task_id),
            "case {case:?}: the cannot-be-canceled reason carries no task id, got {:?}",
            text_of(&refused)
        );
    }

    // A task an earlier stop cancelled is in the same position: the second stop has nothing
    // left to cancel.
    let case = "a task already cancelled";
    let task_id = submit(&router, case, &session, "echo twice").await;
    hold_task(&engine, &session, &task_id);
    let first = tool(
        &router,
        case,
        &session,
        "stopTask",
        json!({"taskId": task_id.clone()}),
    )
    .await;
    assert!(
        !is_error(&first),
        "case {case:?}: the first stop cancels the task, got {first}"
    );
    let second = tool(
        &router,
        case,
        &session,
        "stopTask",
        json!({"taskId": task_id}),
    )
    .await;
    assert_eq!(
        text_of(&second),
        "Error executing tool stop_task: Task cannot be canceled (current status: \
         TaskStatus.CANCELED)",
        "case {case:?}: expected the fixed reason naming the cancelled status, got {:?}",
        text_of(&second)
    );
    assert!(
        is_error(&second),
        "case {case:?}: a second stop is an error result, got {second}"
    );
}

/// RULE: a task tool whose `taskId` names no task of this session reports the fixed
/// not-found reason, with the id the request carried as its only variable part — under each
/// task tool's own lead-in.
///
/// Rows differ along which task tool was invoked and along the id's form, which the model
/// leaves free (`ToolArguments$taskId` targets a plain `String`, source:
/// `smithy_query(query="shape", shape="ToolArguments")`).
#[tokio::test]
async fn an_id_no_call_issued_is_reported_as_not_found() {
    let (router, _engine) = emulator();
    let session = start_session(&router, json!({})).await;
    // One real task, so the session holds tasks and the miss is about the ID alone.
    let held = submit(&router, "a-held-task", &session, "echo held").await;

    // (case, the tool invoked, the tool plane's name for it)
    let tools: [(&str, &str, &str); 2] = [
        ("stop", "stopTask", "stop_task"),
        ("get", "getTask", "get_task"),
    ];
    // The ids no call ever issued: a well-formed UUID, a short label and one with the shape
    // of a task id of another session.
    let ids = [
        "00000000-0000-4000-8000-000000000099",
        "no-such-task",
        "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
    ];
    for (case, wire_name, plane_name) in tools {
        for id in ids {
            let case = format!("{case}-{id}");
            assert_ne!(id, held, "case {case:?}: the fixture id must be unheld");
            let refused = tool(
                &router,
                &case,
                &session,
                wire_name,
                json!({"taskId": id}),
            )
            .await;
            assert!(
                is_error(&refused),
                "case {case:?}: an id no call issued is an error result, got {refused}"
            );
            assert_eq!(
                text_of(&refused),
                format!("Error executing tool {plane_name}: Task not found: {id}"),
                "case {case:?}: expected the fixed not-found reason, got {:?}",
                text_of(&refused)
            );
        }
    }
}
