// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for stopping the run a start has just answered for:
//! `StartPipelineExecution` followed at once by `StopPipelineExecution`, then by
//! `DescribePipelineExecution`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The rule under test: the run a start answered for is in flight, so a stop issued right
//! after the start is ACCEPTED — 200 answering the started run's own ARN — and the run winds
//! down to `Stopped`; only once the clock has taken a run to a terminal status does a stop of
//! it become the request-level refusal that names the status state holds for the run. The
//! rows span the steps a definition declares, because the window is the run's and not any one
//! step kind's: a single condition step, a chain of nested condition steps, a fail step, a
//! step whose work needs a runtime this emulator does not have, and one gated behind a
//! condition.
//!
//! A run whose callback step is still waiting for its token stops only when that token is
//! reported back — `StopPipelineExecution`'s own doc — which `pipeline_callback_stop_outcome`
//! asserts; this suite covers the runs nothing is waiting on.

use std::time::Instant;

use serde_json::{json, Value};

use super::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};
use super::pipeline_lifecycle::token;
use super::pipeline_run_outstanding_work::{
    definition_of, described, fail_step, gate, job_step, run_of, EXECUTING, POLL_SPACING,
    SETTLE_DEADLINE,
};

/// `PipelineExecutionStatus`' transient member a stopped run winds down through, and the
/// terminal one it reaches (`smithy_query(query="shape",shape="PipelineExecutionStatus")`
/// answers `CompletedWithFailures | Executing | Failed | Stopped | Stopping | Succeeded`).
const STOPPING: &str = "Stopping";
/// See [`STOPPING`].
const STOPPED: &str = "Stopped";

/// A chain of `depth` nested condition steps, each one's if-branch holding the next — a
/// definition every step of which is control flow the start call itself performs.
fn nested_gates(depth: usize) -> Value {
    let mut nested = json!([]);
    for level in (0..depth).rev() {
        nested = json!([gate(
            &format!("Gate{level}"),
            json!(1),
            json!(1),
            nested,
            json!([]),
        )]);
    }
    nested
}

/// RULE: a stop issued on the run a start has just answered for is accepted — 200 echoing
/// that run's ARN — and the run reaches `Stopped`; a stop of a run already past stopping is
/// refused with 400 `ValidationException` naming the run's ARN, the status state holds for
/// it, and the statuses a stop acts on.
#[tokio::test]
async fn a_stop_right_after_the_start_is_accepted_and_stops_the_run() {
    let emulator = Emulator::new();

    // Rows differ along the steps the definition declares: control flow the start performs
    // within the call, a chain of it, a fail step, work no runtime here performs, and that
    // work behind a condition step.
    let cases: Vec<(&str, Value)> = vec![
        (
            "one-condition-step",
            json!([gate("Gate", json!(1), json!(1), json!([]), json!([]))]),
        ),
        ("a-chain-of-nested-condition-steps", nested_gates(12)),
        (
            "a-fail-step",
            json!([fail_step("StopAtOnce", "nothing further to run")]),
        ),
        ("work-nothing-here-performs", json!([job_step("Train")])),
        (
            "work-behind-a-condition-step",
            json!([gate(
                "WorkGate",
                json!(1),
                json!(1),
                json!([job_step("Train")]),
                json!([]),
            )]),
        ),
    ];

    for (index, (case, steps)) in cases.into_iter().enumerate() {
        let name = format!("stoppable{index}");
        let definition = definition_of(json!([]), steps);
        let arn = run_of(&emulator, &name, &definition, json!([])).await;

        // The stop follows the start with nothing waited for in between: the run it answered
        // for is in flight, so there is something to stop.
        let accepted = emulator
            .ok(
                "StopPipelineExecution",
                &json!({
                    "PipelineExecutionArn": &arn,
                    "ClientRequestToken": token(&format!("stop-{name}")),
                }),
            )
            .await;
        assert_eq!(
            str_field(&accepted, "PipelineExecutionArn"),
            arn,
            "case {case:?}: the accepted stop answers the started run's own ARN, got \
             {accepted}"
        );

        // Wait for the CONDITION — the run left the statuses it winds down through —
        // rather than for a span.
        let deadline = Instant::now() + SETTLE_DEADLINE;
        let settled = loop {
            let reading = described(&emulator, &arn).await;
            let status = str_field(&reading, "PipelineExecutionStatus");
            if status != EXECUTING && status != STOPPING {
                break reading;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the stopped run never reached a terminal status, last read \
                 {reading}"
            );
            tokio::time::sleep(POLL_SPACING).await;
        };
        assert_eq!(
            str_field(&settled, "PipelineExecutionStatus"),
            STOPPED,
            "case {case:?}: the stop ended the run, so it reports {STOPPED}, got {settled}"
        );

        // A run past stopping has nothing left to stop, so a FURTHER stop — a call of its
        // own, presenting its own token — is refused for the status the run is in.
        let (code, refused) = emulator
            .call(
                "StopPipelineExecution",
                &json!({
                    "PipelineExecutionArn": &arn,
                    "ClientRequestToken": token(&format!("restop-{name}")),
                }),
            )
            .await;
        assert_eq!(
            (code, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException for a run past stopping, got \
             {code} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "Pipeline execution with ARN {arn} status '{STOPPED}'. Only pipelines with \
                 '{EXECUTING}' status can be stopped."
            ),
            "case {case:?}: the refusal names the run, its status and the status a stop acts \
             on, got {refused}"
        );

        // The refusal changed nothing: the run still reads exactly as it did.
        let again = described(&emulator, &arn).await;
        assert_eq!(
            again, settled,
            "case {case:?}: the stopped record is stable across reads, got {again}"
        );
    }
}
