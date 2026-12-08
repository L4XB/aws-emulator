// SPDX-License-Identifier: CC0-1.0

//! What a run a job WORKER drives reaches — end to end over the wire this service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: **a run nothing holds out of its first stage is admitted by the
//! call that started it**, so a start that follows it waits behind it rather than
//! displacing it — every run in flight runs the stages whose turn it gets, and the run a
//! worker answers with `PutJobSuccessResult` has its action retired, its stage rolled up
//! and itself moved to the terminal `Succeeded`, where `GetPipelineExecution` observes it.
//! A stop addressed at it afterwards is refused HTTP 400
//! `PipelineExecutionNotStoppableException` — the one statement AWS makes for both reasons
//! a stop cannot be served, carrying the `pipelineExecutionId` and the `pipelineName` the
//! request gave — and leaves the run's status untouched. The other half of that rule, an
//! abandoning stop of a run that IS in progress, is pinned by
//! `tests/all/stop_after_custom_action_run.rs`, which drives the same pipeline through the
//! helpers this suite publishes.
//!
//! The harness is the execution plane's own (`tests/all/execution_engine.rs`), so these
//! pipelines run their real source actions through the emulated S3 service and every
//! assertion goes through the router.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, source_stage, status_of, Emulator, WAIT,
};

/// The bucket the source object of these pipelines lives in.
const SOURCE_BUCKET: &str = "worker-driven-source";

/// That object's key.
const SOURCE_KEY: &str = "source.zip";

/// The bytes it carries.
const PAYLOAD: &[u8] = b"the bytes a worker builds";

/// The artifact the source action produces and the custom action consumes.
const ARTIFACT: &str = "SourceOutput";

/// The custom action's stage and the action in it.
///
/// `pub(crate)` with the helpers below: the `stop_after_custom_action_run` suite drives
/// the same pipeline through them rather than growing a second copy.
pub(crate) const BUILD_STAGE: &str = "Build";
pub(crate) const BUILD_ACTION: &str = "Builder";

/// How long a wait re-reads the operation it polls.
pub(crate) const POLL: Duration = Duration::from_millis(25);

/// The Build stage, running ONE `Custom`-owned action: CodePipeline performs none of it,
/// so the run that reaches it waits for a job worker.
fn build_stage(provider: &str) -> Value {
    json!({
        "name": BUILD_STAGE,
        "actions": [{
            "name": BUILD_ACTION,
            "actionTypeId": {
                "category": "Build", "owner": "Custom", "provider": provider, "version": "1",
            },
            "inputArtifacts": [{"name": ARTIFACT}],
            "runOrder": 1,
        }],
    })
}

/// Register the `Custom` build action type the pipelines below declare, with the artifact
/// counts that action's declaration satisfies.
async fn register(emulator: &Emulator, provider: &str) {
    emulator
        .ok(
            "CreateCustomActionType",
            &json!({
                "category": "Build",
                "provider": provider,
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 1, "maximumCount": 1},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 0},
            }),
        )
        .await;
}

/// Create the pipeline one case runs: an S3 source stage feeding the custom build stage.
pub(crate) async fn create_pipeline(emulator: &Emulator, pipeline: &str, provider: &str) {
    emulator.bucket(&artifact_bucket(pipeline)).await;
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, PAYLOAD).await;
    register(emulator, provider).await;
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                json!([
                    source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                    build_stage(provider),
                ]),
                None,
            ),
        )
        .await;
}

/// Hold or release the build stage's inbound transition.
async fn transition(emulator: &Emulator, pipeline: &str, enabled: bool) {
    let operation = match enabled {
        true => "EnableStageTransition",
        false => "DisableStageTransition",
    };
    let mut body = json!({
        "pipelineName": pipeline,
        "stageName": BUILD_STAGE,
        "transitionType": "Inbound",
    });
    if !enabled {
        body["reason"] = json!("holding the build stage for this case");
    }
    emulator.ok(operation, &body).await;
}

/// Start a run of `pipeline` and answer the id the start minted.
async fn start(emulator: &Emulator, pipeline: &str) -> String {
    let started = emulator
        .ok("StartPipelineExecution", &json!({"name": pipeline}))
        .await;
    started["pipelineExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("starting {pipeline} must report an execution id: {started}"))
        .to_string()
}

/// Whether `execution` has run `stage` to `Succeeded`, as `ListActionExecutions` reports
/// it.
async fn stage_succeeded(emulator: &Emulator, pipeline: &str, execution: &str, stage: &str) -> bool {
    let page = emulator
        .ok(
            "ListActionExecutions",
            &json!({"pipelineName": pipeline, "filter": {"pipelineExecutionId": execution}}),
        )
        .await;
    page["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|detail| detail["stageName"] == json!(stage) && detail["status"] == json!("Succeeded"))
}

/// The statuses `ListActionExecutions` reports for `execution`'s runs of `stage`.
pub(crate) async fn action_statuses(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    stage: &str,
) -> Vec<String> {
    let page = emulator
        .ok(
            "ListActionExecutions",
            &json!({"pipelineName": pipeline, "filter": {"pipelineExecutionId": execution}}),
        )
        .await;
    page["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|detail| detail["stageName"] == json!(stage))
        .map(|detail| detail["status"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Poll `GetPipelineExecution` until `execution` reports `expected`.
///
/// The wait is for the CONDITION with a generous deadline: every step of a run is one the
/// clock owes, so nothing here waits for a span of time.
pub(crate) async fn wait_for_status(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    expected: &str,
    case: &str,
) {
    let deadline = Instant::now() + WAIT;
    let mut last = String::new();
    while Instant::now() < deadline {
        last = status_of(emulator, pipeline, execution).await;
        if last == expected {
            return;
        }
        tokio::time::sleep(POLL).await;
    }
    panic!("case {case:?}: expected {execution} to report {expected}, got {last:?}");
}

/// Poll `PollForJobs` for the custom action type until a job is handed out, and answer it.
pub(crate) async fn poll_for_job(emulator: &Emulator, provider: &str, case: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let answer = emulator
            .ok(
                "PollForJobs",
                &json!({"actionTypeId": {
                    "category": "Build", "owner": "Custom", "provider": provider, "version": "1",
                }}),
            )
            .await;
        if let Some(job) = answer["jobs"].as_array().and_then(|jobs| jobs.first()) {
            return job.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no job reached a worker, last answer {answer}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Poll until every run of `runs` has run its source stage to `Succeeded`.
///
/// The wait is for the CONDITION with a generous deadline: a run waiting its turn moves
/// when the run ahead of it leaves the stage, and every step of either is one the clock
/// owes.
async fn wait_until_every_run_has_run_its_source_stage(
    emulator: &Emulator,
    pipeline: &str,
    runs: &[String],
    case: &str,
) {
    let deadline = Instant::now() + WAIT;
    loop {
        let mut ran = Vec::new();
        for run in runs {
            ran.push(stage_succeeded(emulator, pipeline, run, "Source").await);
        }
        if ran.iter().all(|succeeded| *succeeded) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: every run runs its source stage, got {ran:?} for {runs:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The message `PipelineExecutionNotStoppableException` carries: fixed text with the two
/// values the REQUEST gave.
pub(crate) fn not_stoppable_message(execution: &str, pipeline: &str) -> String {
    format!(
        "The pipeline execution with ID '{execution}' in '{pipeline}' can't be stopped now. \
         Either it does not exist in the pipeline, or the pipeline execution has no action \
         executions in progress."
    )
}

/// Stop `execution`, answering the status, the error code and the message of the answer
/// (the code and the message empty for an accepted stop).
pub(crate) async fn stop(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    abandon: bool,
    reason: &str,
) -> (u16, String, String, Value) {
    let (status, body) = emulator
        .cp(
            "StopPipelineExecution",
            &json!({
                "pipelineName": pipeline,
                "pipelineExecutionId": execution,
                "abandon": abandon,
                "reason": reason,
            }),
        )
        .await;
    let code = body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    let message = body["message"].as_str().unwrap_or_default().to_string();
    (status, code, message, body)
}

/// RULE: every run the pipeline admits runs the stages whose turn it gets, and the run a
/// worker answers with `PutJobSuccessResult` reaches the terminal `Succeeded`; a stop
/// addressed at it afterwards — abandoning or not — is refused
/// `PipelineExecutionNotStoppableException` with AWS's statement and changes nothing.
///
/// The rows differ along what the rule generalises over: how many runs are in flight
/// behind the one the pipeline's creation started (none, one, two), and whether the custom
/// action's stage was held closed while they caught up with each other.
#[tokio::test]
async fn a_worker_driven_run_settles_and_a_later_stop_is_refused() {
    // (case, starts made behind the creation's run, whether the build stage is held,
    //  the status the runs that are not the worker's reach)
    let rows: Vec<(&str, usize, bool, &str)> = vec![
        (
            "the run the creation started, nothing behind it",
            0,
            false,
            "Succeeded",
        ),
        (
            "one start behind it, the build stage held and released",
            1,
            true,
            "Superseded",
        ),
        (
            "two starts behind it, the build stage held and released",
            2,
            true,
            "Superseded",
        ),
        (
            // Nothing held: the creation's run takes the build stage itself, so the start
            // behind it waits at that boundary with its own source stage already run.
            "one start behind it, nothing held",
            1,
            false,
            "InProgress",
        ),
    ];

    for (row, (case, starts, hold, others)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("worker-{row}");
        let provider = format!("WorkerBuilder{row}");
        create_pipeline(&emulator, &pipeline, &provider).await;
        if hold {
            transition(&emulator, &pipeline, false).await;
        }

        let mut runs = vec![creation_run(&emulator, &pipeline).await];
        for _ in 0..starts {
            runs.push(start(&emulator, &pipeline).await);
            // Every run in flight runs its SOURCE stage: a start made while another run
            // holds that stage waits behind it and runs once it has left, and is not
            // displaced before it has run anything. The next start is made only once that
            // has happened for all of them, because a run a NEWER start catches still
            // waiting at a stage it cannot enter IS superseded there — the rule
            // `tests/all/execution_entry_turn_taking.rs` pins.
            wait_until_every_run_has_run_its_source_stage(&emulator, &pipeline, &runs, case).await;
        }
        wait_until_every_run_has_run_its_source_stage(&emulator, &pipeline, &runs, case).await;

        if hold {
            transition(&emulator, &pipeline, true).await;
        }

        // The job the engine queued names the run that reached the custom action, and that
        // run is the one still in progress.
        let job = poll_for_job(&emulator, &provider, case).await;
        let driver = job["data"]["pipelineContext"]["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a job names the run it belongs to: {job}"))
            .to_string();
        assert!(
            runs.contains(&driver),
            "case {case:?}: the job belongs to a run of this pipeline, got {driver} of {runs:?}"
        );
        assert_eq!(
            status_of(&emulator, &pipeline, &driver).await,
            "InProgress",
            "case {case:?}: the run waiting for the worker is in progress"
        );

        let job_id = job["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a job carries an id: {job}"))
            .to_string();
        let nonce = job["nonce"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a dispatched job carries a nonce: {job}"))
            .to_string();
        emulator
            .ok("AcknowledgeJob", &json!({"jobId": job_id, "nonce": nonce}))
            .await;
        emulator
            .ok("PutJobSuccessResult", &json!({"jobId": job_id}))
            .await;

        // The worker's success retires the action, the stage and the run: the run reaches
        // the terminal `Succeeded` and its build stage is reported as having run.
        wait_for_status(&emulator, &pipeline, &driver, "Succeeded", case).await;
        assert!(
            stage_succeeded(&emulator, &pipeline, &driver, BUILD_STAGE).await,
            "case {case:?}: the worker's result is the build stage's outcome, got {:?}",
            action_statuses(&emulator, &pipeline, &driver, BUILD_STAGE).await
        );
        for run in runs.iter().filter(|run| **run != driver) {
            wait_for_status(&emulator, &pipeline, run, others, case).await;
        }

        // A stop addressed at a run that is no longer in progress cannot be served,
        // whichever way it was asked for, and the run keeps the status it reached.
        for abandon in [true, false] {
            let (status, code, message, body) =
                stop(&emulator, &pipeline, &driver, abandon, "rejected").await;
            assert_eq!(
                (status, code.as_str()),
                (400, "PipelineExecutionNotStoppableException"),
                "case {case:?}: abandon={abandon}: a settled run is not stoppable, got {body}"
            );
            assert_eq!(
                message,
                not_stoppable_message(&driver, &pipeline),
                "case {case:?}: abandon={abandon}: the refusal carries AWS's statement"
            );
            assert_eq!(
                status_of(&emulator, &pipeline, &driver).await,
                "Succeeded",
                "case {case:?}: abandon={abandon}: the refused stop changed nothing"
            );
        }
    }
}

