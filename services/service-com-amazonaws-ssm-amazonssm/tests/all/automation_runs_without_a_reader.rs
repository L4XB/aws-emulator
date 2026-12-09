// SPDX-License-Identifier: CC0-1.0

//! Whether an automation execution gets on with its work when NOBODY reads it.
//!
//! RULE under test: **a step an automation execution's walk has parked at is owed its run from
//! the instant the walk reached it, so this service performs it as the clock makes it due,
//! whether or not anybody reads the execution — a client that watches only what the runbook
//! DOES, the parameter its step writes, sees that effect without making one call about the
//! execution.**
//!
//! Why it matters beyond the write itself: an automation a RULE started — EventBridge calling
//! `StartAutomationExecution` for one of its targets — has no reader at all, because the client
//! is watching the resource the runbook touches rather than the execution. An execution that
//! only moves when somebody reports it then never runs its steps, so the effect the client is
//! waiting for never lands and nothing says why.
//!
//! Each case starts the runbook and then reads ONLY Parameter Store, until the value the step
//! writes is there or a generous deadline passes: nothing in the waiting loop reports or signals
//! the execution, which is what leaves the clock as the only thing that could have run the step.
//! The execution is read once at the end, after the effect has already been observed, to hold
//! the walk to the status it reached.
//!
//! An automation is `Pending` for a span after the start (`automation::PICKUP_DELAY`), which
//! each case moves the clock to through this service's own store
//! (`automation_step_actions::pick_up`) rather than sleeping for it; every wait below waits for
//! the CONDITION, not for a span.
//!
//! The rows differ along what the rule generalises over: how much of the walk the clock has to
//! carry before the step that writes (a single write, a write behind a step the clock itself
//! waits out, and two writes in a row), and so how many runs are owed with nobody reading.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{at_rest, pick_up, runbook, started, step, text};
use crate::parameter_store::{call, router_with_engine};

/// How long a case looks for the step's effect before failing. Generous: nothing here measures
/// how fast the host runs, and the loop stops as soon as the write is there.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again, so the loop costs nothing while the clock
/// gets on with the work.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(20);

/// The value every runbook below writes, taken from the runbook's own parameter — so the value
/// observed in Parameter Store is one the walk resolved rather than one a step spelled out.
const MARKER: &str = "written-by-the-clock";

/// A step writing the runbook's `Marker` parameter into the parameter `parameter`, through the
/// API the step itself names.
fn write_step(name: &str, parameter: &str) -> Value {
    json!({
        "name": name,
        "action": "aws:executeAwsApi",
        "inputs": {
            "Service": "ssm",
            "Api": "PutParameter",
            "Name": parameter,
            "Value": "{{ Marker }}",
            "Type": "String",
        },
    })
}

/// A step the CLOCK has to wait out before the walk reaches what follows it.
fn sleep_step(name: &str) -> Value {
    json!({
        "name": name,
        "action": "aws:sleep",
        "inputs": { "Duration": "PT1S" },
    })
}

/// The value Parameter Store holds for `name`, or `None` while this Region holds no such
/// parameter. Reads Parameter Store alone: nothing about any automation execution.
async fn parameter_value(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (status, response) = call(router, "GetParameter", &json!({ "Name": name })).await;
    (status == 200)
        .then(|| response["Parameter"]["Value"].as_str().map(str::to_string))
        .flatten()
}

/// Look again until Parameter Store holds `name`, and answer the value it holds — or fail the
/// case at [`DEADLINE`].
async fn written(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(value) = parameter_value(router, name).await {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the step's write to {name:?} within {DEADLINE:?} with \
             nothing reading the execution, and Parameter Store still holds no such parameter"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// RULE: the steps of a started automation run as the clock makes them due, so the effect of a
/// step is there for a client that never reads the execution.
#[tokio::test]
async fn a_parked_step_runs_with_nothing_reading_the_execution() {
    let (router, engine) = router_with_engine();

    // (the row, the runbook, its steps, the parameters its steps write in order)
    let rows: Vec<(&str, &str, Vec<Value>, Vec<&str>)> = vec![
        (
            "one step that writes",
            "Unread-One-Write",
            vec![write_step("write", "/unread/one")],
            vec!["/unread/one"],
        ),
        (
            "a write behind a step the clock waits out",
            "Unread-Write-After-Sleep",
            vec![sleep_step("hold"), write_step("write", "/unread/after-sleep")],
            vec!["/unread/after-sleep"],
        ),
        (
            "two writes in a row",
            "Unread-Two-Writes",
            vec![
                write_step("first", "/unread/first"),
                write_step("second", "/unread/second"),
            ],
            vec!["/unread/first", "/unread/second"],
        ),
    ];

    for (row, name, steps, writes) in &rows {
        let case = &format!("an automation nobody reads: {row}");
        let content = json!({
            "schemaVersion": "0.3",
            "description": "Writes the marker it was started with.",
            "parameters": { "Marker": { "type": "String", "default": MARKER } },
            "mainSteps": steps,
        });
        runbook(&router, name, &content).await;
        let execution_id = started(&router, case, &json!({ "DocumentName": name })).await;
        // The ONE transition the service owes a started automation, moved to through the store
        // rather than waited out.
        pick_up(&engine);

        // Every write the runbook makes, observed through Parameter Store alone: no call about
        // the execution is made until the loop above has already seen the effect.
        for parameter in writes {
            let value = written(&router, case, parameter).await;
            assert_eq!(
                value, MARKER,
                "case {case:?}: expected the value the walk resolved in {parameter:?}, got \
                 {value:?}"
            );
        }

        // And the execution the clock carried reports the walk it performed: every step of the
        // runbook succeeded and the execution itself reached a terminal status.
        let execution = at_rest(&router, case, &execution_id).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the automation to reach Success, got {execution}"
        );
        for declared in steps {
            let step_name = declared["name"].as_str().unwrap_or_default();
            let performed = step(&execution, step_name);
            assert_eq!(
                text(&performed, "StepStatus"),
                "Success",
                "case {case:?}: expected the step {step_name:?} to have run, got {execution}"
            );
        }
    }
}
