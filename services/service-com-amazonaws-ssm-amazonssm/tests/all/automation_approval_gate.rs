// SPDX-License-Identifier: CC0-1.0

//! The approval GATE of an Automation runbook, and the contract of an `Interactive`
//! execution — both end to end through the front door a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol").
//!
//! The rules under test:
//!
//! 1. An `aws:approve` step's `Approvers` is a GATE: only a principal that list names may
//!    answer it, in any of the spellings the action documents (an IAM user name, a user ARN,
//!    a role ARN, an assumed-role user ARN), and a signal from any other principal is refused
//!    with the execution left waiting.
//! 2. The decision an approver sends is RECORDED on the gate step — its `ApprovalStatus` and
//!    one `ApproverDecisions` entry per decision — so a runbook branching on the outcome and
//!    an audit of who decided read it off the step.
//! 3. `MinRequiredApprovals` is how many of those principals have to approve: a gate that
//!    requires more than it has is not released, and one principal cannot answer for two.
//! 4. An `Interactive` execution runs ONLY the step a `StartStep` signal names, reports no
//!    step execution for a step no caller has started, and is its caller's to END: the walk
//!    running out of steps leaves it waiting.
//! 5. A signal the execution's state does not admit names the execution it was refused for.
//!
//! An automation is `Pending` until the service picks it up, so every case moves the clock to
//! that instant through the service's own state ([`pick_up`]) rather than sleeping for it:
//! what the cases assert is the gate and the interactive contract, not how long a span is.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request signs for.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "AmazonSSM";

/// The modelled error class a signal the execution does not admit is refused with
/// (`smithy_query(query="operation",operation="SendAutomationSignal")`).
const INVALID_SIGNAL: &str = "InvalidAutomationSignalException";

/// A router with just this service mounted, and the engine it was mounted on.
fn service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what these tests are about; the router still reads the SigV4
    // credential scope below, which is where the Region comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Call `operation` signed for [`REGION`], returning `(status, body)`.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The wire error code of a failure body (`__type`, without its namespace).
fn error_code(body: &Value) -> String {
    let rendered = body["__type"].as_str().unwrap_or("<no __type>");
    rendered
        .split('#')
        .next_back()
        .unwrap_or(rendered)
        .to_string()
}

/// The message of a failure body.
fn error_message(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or("<no message>")
        .to_string()
}

/// A string member of a response body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// An instant well in the past, which is what the clock is moved to below.
fn long_ago() -> SystemTime {
    SystemTime::now() - Duration::from_secs(3_600)
}

/// Let the clock reach the pickup every execution of [`REGION`] is waiting for.
fn pick_up(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held == REGION && execution.runnable_at.is_some() {
            execution.runnable_at = Some(long_ago());
        }
    }
}

/// Create an Automation runbook of `name` with `content`, asserting it succeeded.
async fn runbook(router: &MultiServiceRouter, name: &str, content: &Value) {
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook {name} must be created first, got {status} with {created:?}"
    );
}

/// Start an automation, asserting it succeeded, and answering the id it minted.
async fn started(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call(router, "StartAutomationExecution", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {response:?}"
    );
    text(&response, "AutomationExecutionId")
}

/// Read one execution back, asserting the read succeeded.
async fn read(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let (status, response) = call(
        router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAutomationExecution, got {status} with \
         {response:?}"
    );
    response["AutomationExecution"].clone()
}

/// One step execution of `execution` by name, or `Value::Null` when the execution reports
/// none.
fn step(execution: &Value, name: &str) -> Value {
    execution["StepExecutions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|step| step["StepName"].as_str() == Some(name))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `(name, status)` of every step execution `execution` reports, in the order it reports
/// them.
fn steps(execution: &Value) -> Vec<(String, String)> {
    execution["StepExecutions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|step| (text(step, "StepName"), text(step, "StepStatus")))
        .collect()
}

/// Send one signal, answering `(status, body)`.
async fn signal(
    router: &MultiServiceRouter,
    execution_id: &str,
    signal_type: &str,
    payload: Option<Value>,
) -> (u16, Value) {
    let mut body = json!({
        "AutomationExecutionId": execution_id,
        "SignalType": signal_type,
    });
    if let Some(payload) = payload {
        body["Payload"] = payload;
    }
    call(router, "SendAutomationSignal", &body).await
}

/// A runbook that parks at an approval gate and then runs one more step, so what the gate
/// releases is visible as the step after it running.
///
/// `gate_inputs` is the `aws:approve` step's own `inputs`, which is what each case varies.
fn approving_runbook(gate_inputs: Value) -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "Waits for an approval.",
        "mainSteps": [
            {"name": GATE_STEP, "action": "aws:approve", "inputs": gate_inputs},
            {"name": AFTER_STEP, "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    })
}

/// The approval step every runbook of this suite parks at, and the step after it.
const GATE_STEP: &str = "gate";
const AFTER_STEP: &str = "after";

/// Start a runbook parked at an approval gate declared by `gate_inputs`, and answer the id of
/// the execution waiting at it.
async fn waiting_at_the_gate(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    gate_inputs: Value,
) -> String {
    // A document `Name` admits `[a-zA-Z0-9_\-.]` only
    // (`smithy_query(query="operation",operation="CreateDocument")`), so the case names the
    // runbook through that set.
    let name = format!(
        "Approve-{}",
        case.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
    );
    runbook(router, &name, &approving_runbook(gate_inputs)).await;
    let id = started(router, case, &json!({"DocumentName": name})).await;
    pick_up(engine);
    let execution = read(router, case, &id).await;
    assert_eq!(
        text(&execution, "AutomationExecutionStatus"),
        "Waiting",
        "case {case:?}: expected the execution to be waiting at its gate, got {execution}"
    );
    id
}

/// The decisions the gate step of `execution` reports, as `(Approver, Decision, Comment)`.
///
/// `ApproverDecisions` carries one JSON object per decision, which is what each entry is read
/// back as here.
fn decisions(execution: &Value) -> Vec<(String, String, Option<String>)> {
    step(execution, GATE_STEP)["Outputs"]["ApproverDecisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.as_str())
        .map(|entry| {
            let parsed: Value = serde_json::from_str(entry)
                .unwrap_or_else(|_| panic!("a decision entry is a JSON object, got {entry:?}"));
            (
                text(&parsed, "Approver"),
                text(&parsed, "Decision"),
                parsed["Comment"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// The `ApprovalStatus` the gate step of `execution` reports, or `None` where it reports
/// none.
fn approval_status(execution: &Value) -> Option<Vec<String>> {
    step(execution, GATE_STEP)["Outputs"]["ApprovalStatus"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or("<unset>").to_string())
                .collect()
        })
}

/// RULE 1: an `aws:approve` step's `Approvers` is a gate — a principal that list NAMES may
/// answer it, in any of the spellings the action documents, and a principal it does not name
/// may not: that signal is refused and the execution is left waiting at the gate with nothing
/// decided.
///
/// The rows differ along the SPELLING the approver is named by (a user ARN, a bare user name,
/// a role ARN, an assumed-role user ARN), along how many principals the gate names, and along
/// whether the caller is among them. The caller is the identity every request of this suite
/// signs as, the one `sts:GetCallerIdentity` reports
/// (`service_common::caller_principal::ambient_user_arn`).
#[tokio::test]
async fn only_a_principal_the_gate_names_may_answer_it() {
    let caller = service_common::caller_principal::ambient_user_arn();
    let caller_name = caller
        .rsplit('/')
        .next()
        .expect("the caller ARN names a user")
        .to_string();

    // (case, the Approvers the gate declares, whether the caller is admitted)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("the caller by its user ARN", json!([caller.clone()]), true),
        ("the caller by its user name", json!([caller_name]), true),
        (
            "the caller beside a principal that is not it",
            json!(["arn:aws:iam::000000000000:user/someone-else", caller.clone()]),
            true,
        ),
        (
            "another user's ARN",
            json!(["arn:aws:iam::000000000000:user/someone-else"]),
            false,
        ),
        ("another user's name", json!(["someone-else"]), false),
        (
            "a role's ARN",
            json!(["arn:aws:iam::000000000000:role/release-approver"]),
            false,
        ),
        (
            "an assumed-role user ARN",
            json!(["arn:aws:sts::000000000000:assumed-role/release-approver/session"]),
            false,
        ),
        // A gate that names nobody is no gate: there is no principal it withholds the
        // approval from.
        ("a gate that names no approver", json!({}), true),
    ];

    for (case, approvers, admitted) in rows {
        let (router, engine) = service();
        let gate_inputs = match &approvers {
            Value::Array(_) => json!({"Approvers": approvers, "MinRequiredApprovals": 1}),
            _ => json!({}),
        };
        let id = waiting_at_the_gate(&router, &engine, case, gate_inputs).await;

        let (status, answered) = signal(&router, &id, "Approve", None).await;
        if admitted {
            assert_eq!(
                (status, &answered),
                (200, &json!({})),
                "case {case:?}: expected the approval to be accepted, got {status} with \
                 {answered}"
            );
            let execution = read(&router, case, &id).await;
            assert_eq!(
                (
                    text(&execution, "AutomationExecutionStatus"),
                    approval_status(&execution),
                ),
                (
                    "Success".to_string(),
                    Some(vec!["Approved".to_string()]),
                ),
                "case {case:?}: expected the released gate to carry the automation on, got \
                 {execution}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, INVALID_SIGNAL),
            "case {case:?}: expected the modelled invalid-signal refusal, got {status} with \
             {answered}"
        );
        let message = error_message(&answered);
        assert!(
            message.contains(&id) && message.contains("Approve"),
            "case {case:?}: expected the refusal to name the execution it refused and the \
             signal type, got {message:?}"
        );
        let execution = read(&router, case, &id).await;
        assert_eq!(
            (
                text(&execution, "AutomationExecutionStatus"),
                text(&step(&execution, GATE_STEP), "StepStatus"),
                approval_status(&execution),
                decisions(&execution),
            ),
            (
                "Waiting".to_string(),
                "Waiting".to_string(),
                None,
                Vec::new()
            ),
            "case {case:?}: expected the refused signal to leave the gate waiting with \
             nothing decided, got {execution}"
        );
    }
}

/// One row of [`an_approval_decision_is_recorded_on_the_gate_step`]: the case, the signal
/// type, the comment it carried, the status the gate records, the status the automation ends
/// in and the status the step after the gate is left in.
type DecisionRow = (
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
    &'static str,
    &'static str,
);

/// RULE 2: the decision an approver sends is RECORDED on the gate step — the status the gate
/// came to and one decision entry naming who decided, what they decided and the comment they
/// sent — and what the decision DOES is what the action says: an approval carries the walk on
/// past the gate, a rejection fails the step and the automation with it.
///
/// The rows differ along the signal type and along whether the signal carried a comment.
#[tokio::test]
async fn an_approval_decision_is_recorded_on_the_gate_step() {
    let caller = service_common::caller_principal::ambient_user_arn();

    // (case, the signal type, the comment it carried, the status the gate records, the
    // status the automation ends in, the status the step after the gate is left in)
    let rows: Vec<DecisionRow> = vec![
        (
            "an approval with a comment",
            "Approve",
            Some("looks good"),
            "Approved",
            "Success",
            "Success",
        ),
        (
            "an approval with no comment",
            "Approve",
            None,
            "Approved",
            "Success",
            "Success",
        ),
        (
            "a rejection with a comment",
            "Reject",
            Some("change window closed"),
            "Rejected",
            "Failed",
            "Pending",
        ),
        (
            "a rejection with no comment",
            "Reject",
            None,
            "Rejected",
            "Failed",
            "Pending",
        ),
    ];

    for (case, signal_type, comment, decided, ends, after) in rows {
        let (router, engine) = service();
        let id = waiting_at_the_gate(
            &router,
            &engine,
            case,
            json!({"Approvers": [caller.clone()], "MinRequiredApprovals": 1}),
        )
        .await;

        let payload = comment.map(|comment| json!({"Comment": [comment]}));
        let (status, answered) = signal(&router, &id, signal_type, payload).await;
        assert_eq!(
            (status, &answered),
            (200, &json!({})),
            "case {case:?}: expected the decision to be accepted, got {status} with {answered}"
        );

        let execution = read(&router, case, &id).await;
        assert_eq!(
            (
                text(&execution, "AutomationExecutionStatus"),
                approval_status(&execution),
                decisions(&execution),
                text(&step(&execution, AFTER_STEP), "StepStatus"),
            ),
            (
                ends.to_string(),
                Some(vec![decided.to_string()]),
                vec![(
                    caller.clone(),
                    decided.to_string(),
                    comment.map(str::to_string)
                )],
                after.to_string(),
            ),
            "case {case:?}: expected the decision recorded on the gate and the walk doing \
             what it says, got {execution}"
        );
    }
}

/// RULE 3: `MinRequiredApprovals` is how many of the principals a gate names have to approve
/// before the walk carries on: a gate that has fewer approvals than it requires is not
/// released — its decision is recorded and it keeps waiting — and one principal signalling
/// twice answers for ONE of them, so it cannot release such a gate on its own.
#[tokio::test]
async fn a_gate_is_released_only_once_it_has_the_approvals_it_requires() {
    let caller = service_common::caller_principal::ambient_user_arn();
    let (router, engine) = service();
    let case = "a gate requiring two approvals";
    let id = waiting_at_the_gate(
        &router,
        &engine,
        case,
        json!({
            "Approvers": [caller.clone(), "arn:aws:iam::000000000000:user/the-other-approver"],
            "MinRequiredApprovals": 2,
        }),
    )
    .await;

    for round in ["the first approval", "the same principal approving again"] {
        let (status, answered) = signal(&router, &id, "Approve", None).await;
        assert_eq!(
            (status, &answered),
            (200, &json!({})),
            "case {case:?} / {round:?}: expected the approval to be accepted, got {status} \
             with {answered}"
        );
        let execution = read(&router, case, &id).await;
        assert_eq!(
            (
                text(&execution, "AutomationExecutionStatus"),
                approval_status(&execution),
                decisions(&execution),
            ),
            (
                "Waiting".to_string(),
                None,
                vec![(caller.clone(), "Approved".to_string(), None)],
            ),
            "case {case:?} / {round:?}: expected one approval short of what the gate \
             requires to leave it waiting, got {execution}"
        );
    }
}

/// RULE 4: an `Interactive` execution runs ONLY the step a `StartStep` signal names; a step
/// no caller has started is no step execution it reports at all; and such an execution is its
/// caller's to END — the walk running out of steps leaves it waiting, and the completion its
/// caller sends is what finishes it.
#[tokio::test]
async fn an_interactive_execution_runs_and_ends_where_its_caller_says() {
    let (router, engine) = service();
    let case = "an interactive execution";
    runbook(
        &router,
        "Interactive-Steps",
        &json!({
            "schemaVersion": "0.3",
            "mainSteps": [
                {"name": "first", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
                {"name": "second", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
            ],
        }),
    )
    .await;
    let id = started(
        &router,
        case,
        &json!({"DocumentName": "Interactive-Steps", "Mode": "Interactive"}),
    )
    .await;
    pick_up(&engine);

    // Nothing has been started, so nothing is reported — and the execution waits.
    let execution = read(&router, case, &id).await;
    assert_eq!(
        (text(&execution, "AutomationExecutionStatus"), steps(&execution)),
        ("Waiting".to_string(), Vec::new()),
        "case {case:?}: expected an execution whose caller has started no step to report \
         none, got {execution}"
    );

    // The signal starts the step it NAMES and nothing else.
    let (status, answered) =
        signal(&router, &id, "StartStep", Some(json!({"StepName": ["first"]}))).await;
    assert_eq!(
        (status, &answered),
        (200, &json!({})),
        "case {case:?}: expected the StartStep signal to be accepted, got {status} with \
         {answered}"
    );
    let execution = read(&router, case, &id).await;
    assert_eq!(
        (text(&execution, "AutomationExecutionStatus"), steps(&execution)),
        (
            "Waiting".to_string(),
            vec![("first".to_string(), "Success".to_string())]
        ),
        "case {case:?}: expected only the step the signal named to have run, got {execution}"
    );

    // And the walk running out of steps leaves it waiting for its caller rather than ending
    // it: what ends it is the completion only this mode admits.
    let (status, answered) =
        signal(&router, &id, "StartStep", Some(json!({"StepName": ["second"]}))).await;
    assert_eq!(
        (status, &answered),
        (200, &json!({})),
        "case {case:?}: expected the second StartStep signal to be accepted, got {status} \
         with {answered}"
    );
    let execution = read(&router, case, &id).await;
    assert_eq!(
        (text(&execution, "AutomationExecutionStatus"), steps(&execution)),
        (
            "Waiting".to_string(),
            vec![
                ("first".to_string(), "Success".to_string()),
                ("second".to_string(), "Success".to_string()),
            ]
        ),
        "case {case:?}: expected the interactive execution to wait for its caller after its \
         last step, got {execution}"
    );
    let (status, answered) = call(
        &router,
        "StopAutomationExecution",
        &json!({"AutomationExecutionId": &id, "Type": "Complete"}),
    )
    .await;
    assert_eq!(
        (status, &answered),
        (200, &json!({})),
        "case {case:?}: expected the completion to be accepted, got {status} with {answered}"
    );
    assert_eq!(
        text(&read(&router, case, &id).await, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected the caller's completion to finish the execution"
    );
}

/// RULE 5: a signal the execution's state does not admit is refused with the execution it was
/// sent to named in the message, beside the signal type the request carried — so a caller
/// handling several executions can tell which one refused the signal.
///
/// The rows differ along WHY the state does not admit the signal: an execution that has been
/// cancelled, one that is running rather than parked at a step, and one that is parked at
/// another step than the signal names.
#[tokio::test]
async fn a_signal_the_state_does_not_admit_names_the_execution_it_refused() {
    let (router, engine) = service();
    runbook(
        &router,
        "Signal-States",
        &json!({
            "schemaVersion": "0.3",
            "mainSteps": [
                {"name": "hold", "action": "aws:sleep", "inputs": {"Duration": "PT5M"}},
                {"name": "park", "action": "aws:pause", "inputs": {}},
            ],
        }),
    )
    .await;

    // (case, whether the execution is cancelled first, the signal, the step the payload
    // names)
    let rows: Vec<(&str, bool, &str, &str)> = vec![
        ("a resume to a cancelled execution", true, "Resume", "park"),
        ("a resume to an execution that is running", false, "Resume", "park"),
        ("a start of a step the execution is not parked at", false, "StartStep", "park"),
    ];

    for (case, cancelled, signal_type, step_name) in rows {
        let id = started(&router, case, &json!({"DocumentName": "Signal-States"})).await;
        pick_up(&engine);
        let running = read(&router, case, &id).await;
        assert_eq!(
            text(&running, "AutomationExecutionStatus"),
            "InProgress",
            "case {case:?}: expected the execution to be running first, got {running}"
        );
        if cancelled {
            let (status, answered) = call(
                &router,
                "StopAutomationExecution",
                &json!({"AutomationExecutionId": &id}),
            )
            .await;
            assert_eq!(
                (status, &answered),
                (200, &json!({})),
                "case {case:?}: the execution must be stoppable first, got {status} with \
                 {answered}"
            );
        }

        let (status, refused) =
            signal(&router, &id, signal_type, Some(json!({"StepName": [step_name]}))).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, INVALID_SIGNAL),
            "case {case:?}: expected the modelled invalid-signal refusal, got {status} with \
             {refused}"
        );
        let message = error_message(&refused);
        assert!(
            message.contains(&id) && message.contains(signal_type),
            "case {case:?}: expected the refusal to name the execution and the signal type, \
             got {message:?}"
        );
    }
}
