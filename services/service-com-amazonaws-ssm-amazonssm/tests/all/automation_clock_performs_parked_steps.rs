// SPDX-License-Identifier: CC0-1.0

//! Who performs the work an Automation step parked at, and what that means for the caller
//! reading the execution.
//!
//! RULE under test: **a step whose action a HOST run performs — an API call into this
//! emulator, a script — is run by the service's own CLOCK, so a report of an execution is
//! answered in the span a read takes rather than in the span that work takes, and several
//! executions started one after another all reach a terminal status with nothing but reads of
//! the surface: a start that arrives while the clock is performing another execution's step
//! does not stop that execution from finishing.**
//!
//! Why it matters: a client polls `GetAutomationExecution` (or lists executions) while a
//! runbook runs. If the poll is what performs the parked step's API call or script, the poll
//! is held open for as long as that work takes — the client times out and never observes the
//! progress, and a listing of the Region is held open for the parked work of EVERY execution
//! it reports. It also matters for the step itself: a clock busy with one run must not be
//! taken for one that ended and stopped where it stands, or the step it took stays claimed
//! with nothing recorded for it and its execution makes no progress at all.
//!
//! The rows differ along what the rule generalises over: how many executions are in flight at
//! once and which of them the reads are about. Every case goes through the front door a client
//! uses — the shared harness in `all/parameter_store.rs` dispatches `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` — and the runbooks, starts and reads to rest go
//! through this crate's own Automation harness ([`super::automation_step_actions`]). Nothing
//! here touches the service's state: the pickup each start is owed and every step the walk
//! parks at are the service's own to perform.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::automation_step_actions::{at_rest, runbook, started, text};
use crate::parameter_store::call;

/// The parameter each case's step READS through its own API call, and the value it holds.
const PROBE_PARAMETER: &str = "/clock/probe";
const PROBE_VALUE: &str = "read-by-the-step";

/// A runbook whose single step calls one API of this emulator and selects an output out of
/// what that API answered — the class of step a host run performs.
fn api_step_runbook() -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "one API call",
        "mainSteps": [{
            "name": "read",
            "action": "aws:executeAwsApi",
            "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": PROBE_PARAMETER},
            "outputs": [
                {"Name": "Held", "Selector": "$.Parameter.Value", "Type": "String"}
            ],
        }],
        "outputs": ["read.Held"],
    })
}

/// Put the parameter the step reads, through the front door.
async fn given_the_probe(router: &MultiServiceRouter) {
    let (status, put) = call(
        router,
        "PutParameter",
        &json!({"Name": PROBE_PARAMETER, "Value": PROBE_VALUE, "Type": "String"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the parameter the step reads must be stored first, got {status} with {put}"
    );
}

/// Start an automation of `name` and answer the id it minted.
async fn start(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    started(router, case, &json!({"DocumentName": name})).await
}

/// RULE: the clock carries every execution in flight to a terminal status, whatever the reads
/// are about and however many starts arrive while it works — and the step's output is what the
/// API it called really answered.
#[tokio::test]
async fn the_clock_carries_every_execution_whose_step_a_host_run_performs() {
    let router = crate::parameter_store::router();
    given_the_probe(&router).await;
    runbook(&router, "Clock-ApiStep", &api_step_runbook()).await;

    // (case, how many executions this round starts before anything is read)
    let rows: Vec<(&str, usize)> = vec![
        ("one execution in flight", 1),
        ("three executions started one after another", 3),
    ];

    for (case, count) in rows {
        // Every start is made BEFORE any read, so nothing a read does can be what carries the
        // first of them on: the later starts arrive while the clock is performing the earlier
        // executions' steps.
        let mut ids: Vec<String> = Vec::new();
        for position in 0..count {
            ids.push(start(&router, case, "Clock-ApiStep").await);
            assert_eq!(
                ids.len(),
                position + 1,
                "case {case:?}: expected one execution id per start"
            );
        }

        for id in &ids {
            let execution = at_rest(&router, case, id).await;
            assert_eq!(
                text(&execution, "AutomationExecutionStatus"),
                "Success",
                "case {case:?}: expected the execution to end Success, got {execution}"
            );
            // The step's output is selected out of what the API really answered, so a step
            // nothing ran could not report it.
            assert_eq!(
                execution["Outputs"]["read.Held"],
                json!([PROBE_VALUE]),
                "case {case:?}: expected the run to report what its API call answered, got \
                 {execution}"
            );
            assert_eq!(
                execution["StepExecutions"][0]["Outputs"]["Held"],
                json!([PROBE_VALUE]),
                "case {case:?}: expected the step to carry the value it selected, got \
                 {execution}"
            );
        }
    }
}

/// RULE: a LISTING of the Region's executions is a read too — it reports what the clock has
/// materialised for every execution it names, and the executions it reported go on to reach a
/// terminal status.
#[tokio::test]
async fn a_listing_reports_what_the_clock_has_carried_the_region_to() {
    let router = crate::parameter_store::router();
    given_the_probe(&router).await;
    runbook(&router, "Clock-ApiStep-Listed", &api_step_runbook()).await;

    let case = "two executions read through the listing";
    let first = start(&router, case, "Clock-ApiStep-Listed").await;
    let second = start(&router, case, "Clock-ApiStep-Listed").await;

    // The listing answers while the executions are still in flight: it is a read, so what it
    // reports is a status of the enum and never a failure of the work it did not perform.
    let (status, listed) = call(
        &router,
        "DescribeAutomationExecutions",
        &json!({"Filters": [{"Key": "ExecutionId", "Values": [first.clone()]}]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAutomationExecutions, got {status} with \
         {listed}"
    );
    let reported = text(
        &listed["AutomationExecutionMetadataList"][0],
        "AutomationExecutionStatus",
    );
    let known: &[&str] = &["Pending", "InProgress", "Waiting", "Success", "Failed", "TimedOut"];
    assert!(
        known.contains(&reported.as_str()),
        "case {case:?}: expected the listing to report a status of the modelled enum, got \
         {reported:?} in {listed}"
    );

    for id in [&first, &second] {
        let execution = at_rest(&router, case, id).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the listed execution to reach Success, got {execution}"
        );
    }
}
