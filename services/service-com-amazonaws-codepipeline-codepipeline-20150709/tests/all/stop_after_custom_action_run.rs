// SPDX-License-Identifier: CC0-1.0

//! What an abandoning STOP does to a run that is waiting for a job worker — end to end
//! over the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: **a stop is served only against a run that is in progress**. An
//! abandoning stop of a run whose action is waiting for a worker is accepted, and that run
//! reaches the terminal `Stopped` — `StopPipelineExecution` documents it as "While
//! completing or abandoning in-progress actions, the pipeline execution is in a Stopping
//! state. After all in-progress actions are completed or abandoned, the pipeline execution
//! is in a Stopped state" — with no action of its own left running. A stop that follows is
//! refused HTTP 400 `PipelineExecutionNotStoppableException`, the one statement AWS makes
//! for both reasons a stop cannot be served, with the `pipelineExecutionId` and the
//! `pipelineName` taken from the request, and the run keeps the status it reached.
//!
//! The pipeline, the custom action type and the waits are the ones
//! `tests/all/worker_driven_runs_and_stops.rs` publishes — that suite pins the other half
//! of the rule, a run a worker drove to `Succeeded` — so both halves drive ONE execution
//! plane through the same harness.

use serde_json::json;

use crate::execution_engine::{creation_run, status_of, Emulator, WAIT};
use crate::worker_driven_runs_and_stops::{
    action_statuses, create_pipeline, not_stoppable_message, poll_for_job, stop, wait_for_status,
    BUILD_ACTION, BUILD_STAGE, POLL,
};

use std::time::Instant;

use serde_json::Value;

/// How far the worker got with the job of the run a stop is addressed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Worker {
    /// The job is waiting: no worker has polled for it.
    NeverPolled,
    /// A worker was handed the job and holds a nonce for it.
    Polled,
    /// A worker acknowledged the job, so the job is in progress with it.
    Acknowledged,
}

/// Wait until `GetPipelineState` reports the custom action `InProgress`, which is the run
/// having reached it and queued the job — without polling for that job, because a poll
/// would claim it.
///
/// The wait is for the CONDITION with a generous deadline: reaching an action is a step the
/// clock owes, so nothing here waits for a span of time.
async fn wait_until_the_action_is_reached(emulator: &Emulator, pipeline: &str, case: &str) {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = emulator
            .ok("GetPipelineState", &json!({"name": pipeline}))
            .await;
        let reported = state["stageStates"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|stage| stage["actionStates"].as_array().into_iter().flatten())
            .find(|action| action["actionName"] == json!(BUILD_ACTION))
            .map(|action| action["latestExecution"]["status"].clone())
            .unwrap_or(Value::Null);
        if reported == json!("InProgress") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the custom action was never reached, last {reported}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: an abandoning stop of a run that IS in progress is accepted, and that run reaches
/// the terminal `Stopped` with no action of its own left running; a stop that follows it is
/// refused `PipelineExecutionNotStoppableException` with AWS's statement and changes
/// nothing.
///
/// The rows differ along what the rule generalises over: how far the worker holding the
/// run's in-progress action had got when the stop arrived.
#[tokio::test]
async fn an_abandoning_stop_settles_a_run_waiting_for_a_worker() {
    let rows: Vec<(&str, Worker)> = vec![
        ("the job nobody polled for", Worker::NeverPolled),
        ("the job a worker was handed", Worker::Polled),
        ("the job a worker acknowledged", Worker::Acknowledged),
    ];

    for (row, (case, worker)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("abandon-{row}");
        let provider = format!("AbandonBuilder{row}");
        create_pipeline(&emulator, &pipeline, &provider).await;
        let execution = creation_run(&emulator, &pipeline).await;

        wait_until_the_action_is_reached(&emulator, &pipeline, case).await;
        if worker != Worker::NeverPolled {
            let job = poll_for_job(&emulator, &provider, case).await;
            if worker == Worker::Acknowledged {
                let job_id = job["id"].as_str().unwrap_or_default().to_string();
                let nonce = job["nonce"].as_str().unwrap_or_default().to_string();
                emulator
                    .ok("AcknowledgeJob", &json!({"jobId": job_id, "nonce": nonce}))
                    .await;
            }
        }

        let (status, code, message, body) =
            stop(&emulator, &pipeline, &execution, true, "abandon it").await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (200, "", ""),
            "case {case:?}: a run in progress is stoppable, got {body}"
        );
        assert_eq!(
            body["pipelineExecutionId"],
            json!(execution),
            "case {case:?}: the answer names the run that was stopped, got {body}"
        );

        // The abandoning stop carries the run to the terminal `Stopped`, and the action it
        // abandoned is left running nowhere.
        wait_for_status(&emulator, &pipeline, &execution, "Stopped", case).await;
        let reported = action_statuses(&emulator, &pipeline, &execution, BUILD_STAGE).await;
        assert!(
            !reported.is_empty() && reported.iter().all(|status| status != "InProgress"),
            "case {case:?}: a stopped run has no action still running, got {reported:?}"
        );

        let (status, code, message, body) =
            stop(&emulator, &pipeline, &execution, true, "again").await;
        assert_eq!(
            (status, code.as_str()),
            (400, "PipelineExecutionNotStoppableException"),
            "case {case:?}: a run that has stopped cannot be stopped again, got {body}"
        );
        assert_eq!(
            message,
            not_stoppable_message(&execution, &pipeline),
            "case {case:?}: the refusal carries AWS's statement"
        );
        assert_eq!(
            status_of(&emulator, &pipeline, &execution).await,
            "Stopped",
            "case {case:?}: the refused stop changed nothing"
        );
    }
}
