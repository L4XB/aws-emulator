// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the side of the pipeline-execution status rule where a run
//! DOES hold work: `StartPipelineExecution` followed by `DescribePipelineExecution`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The rule under test: a run that holds work nothing here performs — a step whose work
//! needs a runtime this emulator does not have, which stands in for the work SageMaker would
//! be doing — is reported `Executing` however many times it is read while the clock owes its
//! move, and the CLOCK moves it to the modelled failure state. The window in which a run
//! whose steps were all performed within the start call is `Executing` — the same rule where
//! the least is left to account for — is asserted in `pipeline_control_flow_run_settles`,
//! which shares this suite's fixtures.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::inference_deployment_lifecycle::{str_field, Emulator};
use super::pipeline_lifecycle::{create_body, token, DEFINITION_VERSION};

/// How long a run that holds work may be polled for its clock-owed move before the test
/// gives up. Generous on purpose: the test waits for the CONDITION (the run left
/// `Executing`), not for a span, so a loaded host only polls more often.
pub(crate) const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long to wait between two polls of the same run.
pub(crate) const POLL_SPACING: Duration = Duration::from_millis(20);

/// `PipelineExecutionStatus`'s non-terminal member a run with work left is reported in
/// (`smithy_query(query="shape",shape="PipelineExecutionStatus")` answers
/// `CompletedWithFailures | Executing | Failed | Stopped | Stopping | Succeeded`).
pub(crate) const EXECUTING: &str = "Executing";

/// A pipeline definition declaring `parameters` and `steps`, in the published schema
/// version.
pub(crate) fn definition_of(parameters: Value, steps: Value) -> String {
    json!({
        "Version": DEFINITION_VERSION,
        "Metadata": {},
        "Parameters": parameters,
        "Steps": steps,
    })
    .to_string()
}

/// A `Condition` step comparing `left` and `right` for equality, with the steps of each
/// branch nested under `Arguments` the way SageMaker's own definitions nest them.
pub(crate) fn gate(
    name: &str,
    left: Value,
    right: Value,
    if_steps: Value,
    else_steps: Value,
) -> Value {
    json!({
        "Name": name,
        "Type": "Condition",
        "Arguments": {
            "Conditions": [{ "Type": "Equals", "LeftValue": left, "RightValue": right }],
            "IfSteps": if_steps,
            "ElseSteps": else_steps,
        },
    })
}

/// A `Fail` step ending the run with `message`.
pub(crate) fn fail_step(name: &str, message: &str) -> Value {
    json!({ "Name": name, "Type": "Fail", "Arguments": { "ErrorMessage": message } })
}

/// A step whose work needs a runtime this emulator does not have, so a run holding it has
/// work left to account for.
pub(crate) fn job_step(name: &str) -> Value {
    json!({
        "Name": name,
        "Type": "Training",
        "Arguments": { "TrainingJobName": name },
    })
}

/// A reference to the pipeline parameter `name`, as a definition writes one.
pub(crate) fn parameter_reference(name: &str) -> Value {
    json!({ "Get": format!("Parameters.{name}") })
}

/// Create the pipeline `name` around `definition` and start one run of it, carrying
/// `parameters`; answers the run's `PipelineExecutionArn`.
pub(crate) async fn run_of(
    emulator: &Emulator,
    name: &str,
    definition: &str,
    parameters: Value,
) -> String {
    emulator
        .ok("CreatePipeline", &create_body(name, definition, &token(name)))
        .await;
    let mut body = json!({ "PipelineName": name, "ClientRequestToken": token(name) });
    if parameters.as_array().is_some_and(|assigned| !assigned.is_empty()) {
        body["PipelineParameters"] = parameters;
    }
    str_field(
        &emulator.ok("StartPipelineExecution", &body).await,
        "PipelineExecutionArn",
    )
}

/// The run `arn` as `DescribePipelineExecution` reports it.
pub(crate) async fn described(emulator: &Emulator, arn: &str) -> Value {
    emulator
        .ok(
            "DescribePipelineExecution",
            &json!({ "PipelineExecutionArn": arn }),
        )
        .await
}

/// The listing's summary of the run `arn` among `pipeline_name`'s runs.
pub(crate) async fn summary_of(emulator: &Emulator, pipeline_name: &str, arn: &str) -> Value {
    let listing = emulator
        .ok(
            "ListPipelineExecutions",
            &json!({ "PipelineName": pipeline_name }),
        )
        .await;
    listing
        .get("PipelineExecutionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a summary list in {listing}"))
        .iter()
        .find(|summary| str_field(summary, "PipelineExecutionArn") == arn)
        .unwrap_or_else(|| panic!("expected the run {arn} in {listing}"))
        .clone()
}

/// RULE: a run that holds work nothing here performs is reported `Executing` while the clock
/// owes its move, however many times it is read, and reaches the modelled failure state —
/// with the reason that says nothing ran the step — once that move falls due.
#[tokio::test]
async fn a_run_that_holds_work_is_executing_until_the_clock_moves_it() {
    let emulator = Emulator::new();

    // Rows differ along WHERE the work nothing performs sits: declared beside the
    // pipeline's own steps, and inside the branch a condition step handed control to.
    let cases: Vec<(&str, Value)> = vec![
        ("declared-outright", json!([job_step("Train")])),
        (
            "inside-the-branch-control-went-to",
            json!([gate(
                "ReachingGate",
                json!(1),
                json!(1),
                json!([job_step("Train")]),
                json!([]),
            )]),
        ),
    ];

    for (index, (case, steps)) in cases.into_iter().enumerate() {
        let name = format!("working{index}");
        let definition = definition_of(json!([]), steps);
        let arn = run_of(&emulator, &name, &definition, json!([])).await;

        // The run holds work, so it is reported non-terminal — and reading it repeatedly
        // makes no difference to that.
        for poll in 0..3 {
            let reading = described(&emulator, &arn).await;
            assert_eq!(
                str_field(&reading, "PipelineExecutionStatus"),
                EXECUTING,
                "case {case:?}/poll {poll}: a run with work left is reported {EXECUTING}, \
                 got {reading}"
            );
        }

        // Wait for the CONDITION — the run left `Executing` — rather than for a span.
        let deadline = Instant::now() + SETTLE_DEADLINE;
        let settled = loop {
            let reading = described(&emulator, &arn).await;
            if str_field(&reading, "PipelineExecutionStatus") != EXECUTING {
                break reading;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the run never left {EXECUTING}, last read {reading}"
            );
            tokio::time::sleep(POLL_SPACING).await;
        };
        assert_eq!(
            str_field(&settled, "PipelineExecutionStatus"),
            "Failed",
            "case {case:?}: a run nothing performed the work of ends in the modelled \
             failure state, got {settled}"
        );
        assert!(
            settled
                .get("FailureReason")
                .and_then(Value::as_str)
                .is_some_and(|reason| !reason.is_empty()),
            "case {case:?}: that run says why, got {settled}"
        );
    }
}
