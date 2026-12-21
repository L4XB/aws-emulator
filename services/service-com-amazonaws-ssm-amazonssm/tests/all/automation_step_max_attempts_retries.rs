// SPDX-License-Identifier: CC0-1.0

//! The TRIES an Automation step is given, and what the walk does with a step that fails one of
//! them.
//!
//! RULE under test: **`maxAttempts` is the number of times the service runs a step's action,
//! so a step the runbook gave more than one try is not failed by one failure — the walk runs
//! its action again, and a later try that succeeds carries the walk on as any success does —
//! while a step whose tries are spent, and a step the runbook gave one try, fails the
//! execution.**
//!
//! Why it matters: a runbook that waits for a resource to become readable declares its retries
//! and relies on them; against a service that does not retry, such a runbook fails the first
//! time the resource is not there yet, and every step after it is left unrun.
//!
//! The rows differ along what the rule generalises over: how many tries the step declares
//! (none at all, one, several), and whether a later try finds the work it needs done. Every
//! case goes through the front door a client uses — the runbooks, the starts and the reads are
//! this crate's own Automation harness ([`super::automation_step_actions`]) — and nothing here
//! touches the service's state: the step's action reads a parameter of this same emulator
//! through its own API, so a try that succeeded is one that really read it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::automation_step_actions::{
    read, runbook, started, text, LOOK_AGAIN_AFTER, SETTLE_DEADLINE, TERMINAL_STATUSES,
};
use crate::parameter_store::{call, router};

/// A runbook whose single step reads `parameter` through this emulator's own API, declaring
/// `tries` as its `maxAttempts` — left off entirely when the case declares none.
fn runbook_content(parameter: &str, tries: Option<i64>) -> Value {
    let mut step = json!({
        "name": "read",
        "action": "aws:executeAwsApi",
        "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": parameter},
        "outputs": [{"Name": "Held", "Selector": "$.Parameter.Value", "Type": "String"}],
    });
    if let Some(tries) = tries {
        step["maxAttempts"] = json!(tries);
    }
    json!({
        "schemaVersion": "0.3",
        "description": "one read, retried as the step declares",
        "mainSteps": [step],
        "outputs": ["read.Held"],
    })
}

/// Read `execution_id` until `holds` is true of it, and answer that read — or fail the case at
/// [`SETTLE_DEADLINE`].
///
/// The shared harness reads an execution to REST; a case here also waits for a try to have
/// failed while the execution is still running, which is what this takes a predicate for.
async fn read_until(
    router: &MultiServiceRouter,
    case: &str,
    execution_id: &str,
    waiting_for: &str,
    holds: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = ::std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let execution = read(router, case, execution_id).await;
        if holds(&execution) {
            return execution;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: expected {waiting_for} within {SETTLE_DEADLINE:?}, got {execution}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Whether an execution has come to rest.
fn settled(execution: &Value) -> bool {
    TERMINAL_STATUSES.contains(&text(execution, "AutomationExecutionStatus").as_str())
}

/// The step the runbook declares, out of an execution read.
fn the_step(execution: &Value) -> Value {
    execution["StepExecutions"][0].clone()
}

/// RULE: a step with tries LEFT is not failed by one failing try — the execution is still
/// running with the last try's message on the step — and a later try that finds the work done
/// succeeds and carries the walk on.
#[tokio::test]
async fn a_step_with_tries_left_is_run_again() {
    let router = router();
    let case = "a step whose first try cannot read the parameter";
    let parameter = "/retries/appears-later";
    runbook(
        &router,
        "Retries-UntilSuccess",
        &runbook_content(parameter, Some(10)),
    )
    .await;
    let id = started(
        &router,
        case,
        &json!({"DocumentName": "Retries-UntilSuccess"}),
    )
    .await;

    // The parameter is not there yet, so the first try is refused by the API the step calls:
    // the step carries that try's failure while the execution goes on running.
    let in_flight = read_until(&router, case, &id, "a try to have failed", |execution| {
        !the_step(execution)["FailureMessage"].is_null()
    })
    .await;
    assert!(
        !settled(&in_flight),
        "case {case:?}: expected the execution to be running still while tries are left, got \
         {in_flight}"
    );
    assert_eq!(
        the_step(&in_flight)["MaxAttempts"],
        json!(10),
        "case {case:?}: expected the step to report the tries the runbook gave it, got \
         {in_flight}"
    );

    // The work the step was waiting for is done, so a later try reads the parameter and the
    // step succeeds with what that read answered.
    let (status, put) = call(
        &router,
        "PutParameter",
        &json!({"Name": parameter, "Value": "now-readable", "Type": "String"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the parameter the later try reads must be stored, got {status} with \
         {put}"
    );
    let settled_at = read_until(&router, case, &id, "the execution to settle", settled).await;
    assert_eq!(
        text(&settled_at, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected a later try to carry the execution to Success, got {settled_at}"
    );
    assert_eq!(
        settled_at["Outputs"]["read.Held"],
        json!(["now-readable"]),
        "case {case:?}: expected the run to report what the try that succeeded read, got \
         {settled_at}"
    );
    assert_eq!(
        text(&the_step(&settled_at), "StepStatus"),
        "Success",
        "case {case:?}: expected the step itself to end Success, got {settled_at}"
    );
}

/// RULE: a step whose tries are SPENT fails the execution, and so does a step the runbook gave
/// one try or none at all.
#[tokio::test]
async fn a_step_whose_tries_are_spent_fails_the_execution() {
    let router = router();

    // (case, the runbook's name, the tries it declares)
    let rows: Vec<(&str, &str, Option<i64>)> = vec![
        ("a step that declares no tries at all", "Retries-None", None),
        ("a step given a single try", "Retries-One", Some(1)),
        ("a step given three tries", "Retries-Three", Some(3)),
    ];

    for (case, name, tries) in rows {
        // The parameter is never put, so every try is refused the same way.
        runbook(&router, name, &runbook_content("/retries/never-there", tries)).await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;
        let settled_at = read_until(&router, case, &id, "the execution to settle", settled).await;

        assert_eq!(
            text(&settled_at, "AutomationExecutionStatus"),
            "Failed",
            "case {case:?}: expected the execution to fail once its tries were spent, got \
             {settled_at}"
        );
        assert_eq!(
            text(&the_step(&settled_at), "StepStatus"),
            "Failed",
            "case {case:?}: expected the step to be reported failed, got {settled_at}"
        );
        // What failed it is the refusal the API it called answered, whichever try it was.
        let stated = text(&the_step(&settled_at), "FailureMessage");
        assert!(
            stated.contains("GetParameter"),
            "case {case:?}: expected the failure to name the call that was refused, got \
             {stated:?}"
        );
        // Nothing is reported for work that did not happen.
        assert_eq!(
            the_step(&settled_at)["Outputs"],
            json!({}),
            "case {case:?}: expected no outputs for a step no try succeeded, got {settled_at}"
        );
    }
}
