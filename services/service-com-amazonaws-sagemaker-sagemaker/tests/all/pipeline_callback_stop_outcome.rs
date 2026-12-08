// SPDX-License-Identifier: CC0-1.0

//! What ends a pipeline run the caller asked to stop: the stop itself, or the answer the
//! Callback step it was holding open was still waiting for.
//!
//! The rules under test:
//!
//! * a stop that finds a step still awaiting the outcome its worker holds the callback token
//!   for does NOT end the run — "a pipeline execution won't stop while a callback step is
//!   running", and "only when SageMaker Pipelines receives one of these calls will it stop
//!   the pipeline execution" (`StopPipelineExecution`'s own doc) — so the run waits in
//!   `Stopping` and the ANSWER decides which terminal status it reports: `Succeeded` when
//!   every step of the run reported success, `Failed` when one reported failure, exactly as
//!   it would had nobody asked the run to stop. The step keeps what its worker reported: the
//!   output parameters of a success, the worker's own reason of a failure;
//! * a stop that finds nothing awaiting an answer IS what ended the run, so that run reports
//!   the terminal `Stopped` with no failure reason.
//!
//! The arrangement reaches Amazon SQS (the queue a callback step hands its work over
//! through) and IAM (the run's role), so this suite reuses the multi-service harness of
//! [`super::pipeline_callback_step`] rather than building a second one.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state;

use super::inference_deployment_lifecycle::str_field;
use super::pipeline_callback_step::{
    callback_metadata, callback_step, given_role, sole_step, Emulator,
};
use super::pipeline_lifecycle::token;

/// How many times [`a_stop_with_nothing_awaiting_an_answer_ends_the_run_stopped`] arranges a
/// run it can still stop before giving up.
///
/// A run with nothing awaiting an answer is one the clock is already owed a terminal status
/// for, so an arrangement can lose that race on a slow host and find the run has ended. The
/// case then arranges a FRESH run instead of waiting on a span: what it needs is a stop that
/// really acted on a running run, and each attempt is independent.
const STOPPABLE_ARRANGEMENT_ATTEMPTS: usize = 12;

/// What the worker answers the token with once the run has been asked to stop.
#[derive(Debug, Clone)]
enum Answer {
    /// `SendPipelineExecutionStepSuccess`, carrying these output parameters.
    Success(Value),
    /// `SendPipelineExecutionStepFailure`, carrying this reason — or none at all.
    Failure(Option<&'static str>),
}

impl Answer {
    /// The operation this answer is sent to.
    fn operation(&self) -> &'static str {
        match self {
            Self::Success(_) => "SendPipelineExecutionStepSuccess",
            Self::Failure(_) => "SendPipelineExecutionStepFailure",
        }
    }

    /// The request body this answer sends for `callback_token`.
    fn body(&self, callback_token: &str) -> Value {
        match self {
            Self::Success(outputs) => json!({
                "CallbackToken": callback_token,
                "OutputParameters": outputs,
            }),
            Self::Failure(Some(reason)) => json!({
                "CallbackToken": callback_token,
                "FailureReason": reason,
            }),
            Self::Failure(None) => json!({ "CallbackToken": callback_token }),
        }
    }

    /// The `StepStatus` the answered step reports
    /// (`smithy_query(query="shape",shape="StepStatus")`).
    fn step_status(&self) -> &'static str {
        match self {
            Self::Success(_) => "Succeeded",
            Self::Failure(_) => "Failed",
        }
    }

    /// The `PipelineExecutionStatus` the answer leaves the run in
    /// (`smithy_query(query="shape",shape="PipelineExecutionStatus")`): the answer decides
    /// it, so a stopped run reaches the same one a run nobody stopped would.
    fn run_status(&self) -> &'static str {
        match self {
            Self::Success(_) => "Succeeded",
            Self::Failure(_) => "Failed",
        }
    }
}

/// RULE: a stop of a run held open by a Callback step leaves the run's terminal status to the
/// answer that step is waiting for — success ends it `Succeeded` with the answered output
/// parameters on the step, failure ends it `Failed` with the worker's own reason on the step —
/// and never pins it to `Stopped`.
#[tokio::test]
async fn the_answer_to_a_stopped_runs_callback_decides_its_terminal_status() {
    /// One arrangement: the step's declared name and what the worker answers after the stop.
    struct Row {
        case: &'static str,
        step_name: &'static str,
        answer: Answer,
    }
    // Rows differ along the answer (success, failure), along what that answer carries
    // (output parameters, none, a reason, no reason) and along the step's declared name.
    let rows = [
        Row {
            case: "a worker that finished the work after the stop",
            step_name: "AwaitApproval",
            answer: Answer::Success(json!([{ "Name": "approver", "Value": "withdrawn" }])),
        },
        Row {
            case: "a worker that finished with nothing to report",
            step_name: "W",
            answer: Answer::Success(json!([])),
        },
        Row {
            case: "a worker that aborted with its own reason",
            step_name: "Await_Signoff-2",
            answer: Answer::Failure(Some("cancelled by its consumer")),
        },
        Row {
            case: "a worker that aborted without a reason",
            step_name: "WaitForTheHumanToDecideBeforeTheModelIsPromoted",
            answer: Answer::Failure(None),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let queue_url = emulator.given_queue(&format!("stopanswers{index}")).await;
        let role = given_role(&emulator, &format!("stopanswer{index}")).await;
        let execution = emulator
            .given_run(
                &format!("stopanswerpipe{index}"),
                &role,
                json!([callback_step(row.step_name, &queue_url, json!({ "ticket": "T-1" }))]),
            )
            .await;
        let dispatched = emulator.messages(&queue_url).await;
        let opened: Value = serde_json::from_str(
            dispatched
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: the step hands its work over")),
        )
        .expect("the callback message is JSON");
        let held = str_field(&opened, "token");

        // The stop asks the waiting worker to wind the work down, and the run waits for it.
        emulator
            .sagemaker_ok(
                "StopPipelineExecution",
                &json!({
                    "PipelineExecutionArn": execution,
                    "ClientRequestToken": token(&format!("stopanswer{index}")),
                }),
            )
            .await;
        assert_eq!(
            str_field(&emulator.execution(&execution).await, "PipelineExecutionStatus"),
            "Stopping",
            "case {case:?}: a run with a step still awaiting an answer is stopping, not \
             stopped"
        );
        let told = emulator.messages(&queue_url).await;
        let stopping: Value = serde_json::from_str(
            told.first()
                .unwrap_or_else(|| panic!("case {case:?}: the stop tells the waiting step")),
        )
        .expect("the stop message is JSON");
        assert_eq!(
            (str_field(&stopping, "token"), str_field(&stopping, "status")),
            (held.clone(), "Stopping".to_string()),
            "case {case:?}: the stop repeats the token the step still awaits an answer for, \
             got {stopping}"
        );

        // The ANSWER ends the run, and decides where.
        let answered = emulator
            .sagemaker_ok(row.answer.operation(), &row.answer.body(&held))
            .await;
        assert_eq!(
            str_field(&answered, "PipelineExecutionArn"),
            execution,
            "case {case:?}: the answer names the run its token belonged to, got {answered}"
        );
        let settled = emulator.settled_execution(case, &execution).await;
        assert_eq!(
            str_field(&settled, "PipelineExecutionStatus"),
            row.answer.run_status(),
            "case {case:?}: the answer decides the stopped run's terminal status, expected \
             {:?}, got {settled}",
            row.answer.run_status()
        );

        // The step keeps exactly what its worker reported.
        let step = sole_step(case, &emulator.steps(&execution).await);
        assert_eq!(
            (str_field(&step, "StepName"), str_field(&step, "StepStatus")),
            (row.step_name.to_string(), row.answer.step_status().to_string()),
            "case {case:?}: the answered step reports the outcome its worker gave it, got \
             {step}"
        );
        match &row.answer {
            Answer::Success(outputs) => {
                assert_eq!(
                    callback_metadata(case, &step).get("OutputParameters"),
                    Some(outputs),
                    "case {case:?}: the answered step reports the output parameters the \
                     worker sent, got {step}"
                );
                assert_eq!(
                    settled.get("FailureReason"),
                    None,
                    "case {case:?}: a run that succeeded reports no failure reason, got \
                     {settled}"
                );
            }
            Answer::Failure(reason) => {
                // The STEP carries the worker's own reason (and the service's own sentence
                // when the worker gave none); the RUN reports the one sentence the service
                // words for a run a step failure ended.
                let expected = reason.map_or_else(
                    state::callback_step_failed_without_a_reason,
                    str::to_string,
                );
                assert_eq!(
                    step.get("FailureReason").and_then(Value::as_str),
                    Some(expected.as_str()),
                    "case {case:?}: the failed step reports the reason it was given, got \
                     {step}"
                );
                assert_eq!(
                    str_field(&settled, "FailureReason"),
                    state::PIPELINE_EXECUTION_STEP_FAILURE,
                    "case {case:?}: the run reports the service's sentence for a step \
                     failure, got {settled}"
                );
            }
        }
    }
}

/// How one row of [`a_stop_with_nothing_awaiting_an_answer_ends_the_run_stopped`] arranges a
/// run that is still running with nothing awaiting a worker's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NothingAwaits {
    /// A run whose only step is of a kind nothing here performs, so it dispatched no step at
    /// all and no worker was ever told anything.
    NoStepWasPerformed,
    /// A run whose Callback step has ALREADY been answered, so its token is spent and
    /// nothing is waiting on it when the stop arrives.
    TheCallbackWasAlreadyAnswered,
}

/// RULE: a stop that finds nothing awaiting a worker's answer is what ended the run, so the
/// run reports the terminal `Stopped` with no failure reason — whether the run never
/// dispatched a step or its Callback step had already been answered.
#[tokio::test]
async fn a_stop_with_nothing_awaiting_an_answer_ends_the_run_stopped() {
    for arrangement in [
        NothingAwaits::NoStepWasPerformed,
        NothingAwaits::TheCallbackWasAlreadyAnswered,
    ] {
        let case = format!("{arrangement:?}");
        let emulator = Emulator::new();
        let queue_url = emulator.given_queue(&format!("stopnone{arrangement:?}")).await;
        let role = given_role(&emulator, &format!("stopnone{arrangement:?}")).await;
        let mut stopped: Option<String> = None;
        for attempt in 0..STOPPABLE_ARRANGEMENT_ATTEMPTS {
            let name = format!("stopnonepipe{arrangement:?}{attempt}");
            let steps = match arrangement {
                NothingAwaits::NoStepWasPerformed => json!([{
                    "Name": "Train",
                    "Type": "Training",
                    "Arguments": { "TrainingJobName": name },
                }]),
                NothingAwaits::TheCallbackWasAlreadyAnswered => {
                    json!([callback_step("HandOver", &queue_url, json!({}))])
                }
            };
            let execution = emulator.given_run(&name, &role, steps).await;
            if arrangement == NothingAwaits::TheCallbackWasAlreadyAnswered {
                let dispatched = emulator.messages(&queue_url).await;
                let opened: Value = serde_json::from_str(
                    dispatched
                        .first()
                        .unwrap_or_else(|| panic!("case {case}: the step hands its work over")),
                )
                .expect("the callback message is JSON");
                emulator
                    .sagemaker_ok(
                        "SendPipelineExecutionStepSuccess",
                        &json!({
                            "CallbackToken": str_field(&opened, "token"),
                            "OutputParameters": [],
                        }),
                    )
                    .await;
            }
            // The run is still running only until the clock settles it, so a stop that
            // arrives after that is refused: arrange another run rather than wait on a span.
            let (status, _) = emulator
                .sagemaker(
                    "StopPipelineExecution",
                    &json!({
                        "PipelineExecutionArn": execution,
                        "ClientRequestToken": token(&format!("stopnone{arrangement:?}{attempt}")),
                    }),
                )
                .await;
            if status == 200 {
                stopped = Some(execution);
                break;
            }
        }
        let execution = stopped.unwrap_or_else(|| {
            panic!(
                "case {case}: a run this stop could act on must be arranged within \
                 {STOPPABLE_ARRANGEMENT_ATTEMPTS} attempts"
            )
        });
        let settled = emulator.settled_execution(&case, &execution).await;
        assert_eq!(
            str_field(&settled, "PipelineExecutionStatus"),
            "Stopped",
            "case {case}: a stop that found nothing awaiting an answer is what ended the \
             run, got {settled}"
        );
        assert_eq!(
            settled.get("FailureReason"),
            None,
            "case {case}: a run the stop ended reports no failure reason, got {settled}"
        );
    }
}
