// SPDX-License-Identifier: CC0-1.0

//! What a job worker's LATE result does — the report that reaches this service after the
//! action its job belonged to has stopped being work — end to end over the wire the service
//! speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: **a job this service ISSUED to a worker stays a job of this account
//! for as long as its execution is retained, so a result reported for it is answered as a
//! report about that job rather than about an id the service never had — accepted as the
//! no-op it is (HTTP 200, an empty body) when the action it belonged to is no longer
//! running and there is nothing left for it to move, refused `InvalidJobStateException`
//! when the worker itself already carried the job to a terminal status, and refused
//! `JobNotFoundException` only for an id this service never issued.**
//!
//! The rows differ along what the rule generalises over: WHICH result the worker reports
//! (success, failure), how OFTEN it reports it, and what state the job is in when the
//! report arrives (its action abandoned by a stop, the job already terminal, the id never
//! issued).
//!
//! The harness comes from `tests/all/pipeline_lifecycle.rs`, so every assertion goes
//! through the same router the production emulator builds.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{Emulator, ROLE_ARN};

/// How long a wait for a condition the clock owes looks before giving up: each step of an
/// execution becomes due a span after the one before it, so this is a generous ceiling at
/// which a test reports what it last saw rather than a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(30);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(25);

/// The custom action type the pipeline's source action is of, which is what makes its job
/// one a worker polls for ("PollForJobs is valid only for action types with Custom in the
/// owner field").
const CATEGORY: &str = "Source";
/// See [`CATEGORY`].
const PROVIDER: &str = "MyWorker";

/// The stage and action the job under test belongs to.
const STAGE: &str = "Mint";
/// See [`STAGE`].
const ACTION: &str = "Src";

/// The stage that would run next, which nothing a late report does may start.
const LATER_STAGE: &str = "Use";

/// The `ActionTypeId` of [`CATEGORY`]/[`PROVIDER`], as the wire carries it.
fn action_type() -> Value {
    json!({
        "category": CATEGORY,
        "owner": "Custom",
        "provider": PROVIDER,
        "version": "1",
    })
}

/// A pipeline whose FIRST stage is the custom action — so the run the pipeline's creation
/// starts reaches it at once and queues its job — and whose second stage would act on what
/// it produced.
fn declaration(name: &str) -> Value {
    json!({"pipeline": {
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": "my-bucket"},
        "stages": [
            {
                "name": STAGE,
                "actions": [{
                    "name": ACTION,
                    "actionTypeId": action_type(),
                    "configuration": {"Anything": "at all"},
                    "outputArtifacts": [{"name": "SourceOut"}],
                }],
            },
            {
                "name": LATER_STAGE,
                "actions": [{
                    "name": "Relay",
                    "actionTypeId": {
                        "category": "Build",
                        "owner": "Custom",
                        "provider": "MyBuilder",
                        "version": "1",
                    },
                    "inputArtifacts": [{"name": "SourceOut"}],
                }],
            },
        ],
    }})
}

/// The status `GetPipelineState` reports for one action of `pipeline`, or `None` while that
/// action has no execution of its own.
async fn action_status(emulator: &Emulator, pipeline: &str, stage: &str, action: &str) -> Option<String> {
    let state = emulator
        .ok("GetPipelineState", &json!({"name": pipeline}))
        .await;
    state["stageStates"]
        .as_array()?
        .iter()
        .find(|reported| reported["stageName"] == json!(stage))?["actionStates"]
        .as_array()?
        .iter()
        .find(|reported| reported["actionName"] == json!(action))?["latestExecution"]["status"]
        .as_str()
        .map(str::to_string)
}

/// The status `GetPipelineExecution` reports for `execution`.
async fn execution_status(emulator: &Emulator, pipeline: &str, execution: &str) -> String {
    let read = emulator
        .ok(
            "GetPipelineExecution",
            &json!({"pipelineName": pipeline, "pipelineExecutionId": execution}),
        )
        .await;
    read["pipelineExecution"]["status"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Wait until `action` of `stage` reports `status`, or give up after [`WAIT`].
async fn wait_for_action(emulator: &Emulator, pipeline: &str, stage: &str, status: &str) {
    let deadline = Instant::now() + WAIT;
    loop {
        let reported = action_status(emulator, pipeline, stage, ACTION).await;
        if reported.as_deref() == Some(status) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the action {ACTION:?} of {stage:?} never reported {status:?}, last {reported:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// A pipeline whose custom action holds a job a worker has CLAIMED: the registration, the
/// pipeline, the poll that handed the job out and the acknowledgement that claimed it.
///
/// Answers the job's id and the id of the execution the pipeline's creation started.
async fn claimed_job(emulator: &Emulator, pipeline: &str) -> (String, String) {
    emulator
        .ok(
            "CreateCustomActionType",
            &json!({
                "category": CATEGORY,
                "provider": PROVIDER,
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
            }),
        )
        .await;
    emulator.ok("CreatePipeline", &declaration(pipeline)).await;
    wait_for_action(emulator, pipeline, STAGE, "InProgress").await;

    let deadline = Instant::now() + WAIT;
    let job = loop {
        let answered = emulator
            .ok("PollForJobs", &json!({"actionTypeId": action_type()}))
            .await;
        let job = answered["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .next()
            .cloned();
        if let Some(job) = job {
            break job;
        }
        assert!(
            Instant::now() < deadline,
            "no job was queued for {pipeline}, last {answered}"
        );
        tokio::time::sleep(LOOK).await;
    };
    let job_id = job["id"].as_str().unwrap_or_default().to_string();
    let nonce = job["nonce"].as_str().unwrap_or_default().to_string();
    emulator
        .ok("AcknowledgeJob", &json!({"jobId": job_id, "nonce": nonce}))
        .await;

    let listed = emulator
        .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
        .await;
    let execution = listed["pipelineExecutionSummaries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|summary| summary["trigger"]["triggerType"] == json!("CreatePipeline"))
        .and_then(|summary| summary["pipelineExecutionId"].as_str())
        .unwrap_or_else(|| panic!("creating {pipeline} ran it once, got {listed}"))
        .to_string();
    (job_id, execution)
}

/// The body of a worker's result for `job_id` — the two reports a worker can make, each
/// carrying what that operation models.
fn result_body(operation: &str, job_id: &str) -> Value {
    if operation == "PutJobFailureResult" {
        return json!({
            "jobId": job_id,
            "failureDetails": {
                "type": "JobFailed",
                "message": "the worker reported after the action had been abandoned",
            },
        });
    }
    json!({"jobId": job_id, "executionDetails": {"summary": "finished late"}})
}

/// RULE: the action of an abandoned execution is no longer work, so its worker's late
/// result is accepted as the no-op it is — HTTP 200 with an empty body — and moves nothing:
/// the action stays `Abandoned`, the execution stays `Stopped`, and the stage that would
/// have run next does not start, however often the worker reports.
#[tokio::test]
async fn a_late_result_for_an_abandoned_action_is_accepted_and_moves_nothing() {
    // (case, the result the worker reports)
    let rows: [(&str, &str); 2] = [
        (
            "a success reported after the abandon",
            "PutJobSuccessResult",
        ),
        (
            "a failure reported after the abandon",
            "PutJobFailureResult",
        ),
    ];

    for (index, (case, operation)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("abandoned-{index}");
        let (job_id, execution) = claimed_job(&emulator, &pipeline).await;

        emulator
            .ok(
                "StopPipelineExecution",
                &json!({
                    "pipelineName": pipeline,
                    "pipelineExecutionId": execution,
                    "abandon": true,
                    "reason": "no longer needed",
                }),
            )
            .await;
        wait_for_action(&emulator, &pipeline, STAGE, "Abandoned").await;
        assert_eq!(
            execution_status(&emulator, &pipeline, &execution).await,
            "Stopped",
            "case {case:?}: the abandoning stop settles the execution"
        );

        // The late report is accepted, twice over: a worker that is unsure its report
        // arrived may repeat it, and neither report asks for anything the job can give.
        for attempt in 1..=2 {
            let (status, answered) = emulator
                .call(operation, &result_body(operation, &job_id))
                .await;
            assert_eq!(
                (status, answered.is_null() || answered == json!({})),
                (200, true),
                "case {case:?}: report {attempt} is accepted with an empty body, got {status} \
                 with {answered}"
            );
            assert_eq!(
                (
                    action_status(&emulator, &pipeline, STAGE, ACTION).await,
                    execution_status(&emulator, &pipeline, &execution).await,
                ),
                (Some("Abandoned".to_string()), "Stopped".to_string()),
                "case {case:?}: report {attempt} moved the action or its execution"
            );
            assert_eq!(
                action_status(&emulator, &pipeline, LATER_STAGE, "Relay").await,
                None,
                "case {case:?}: report {attempt} started the stage that would have run next"
            );
        }
    }
}

/// RULE: the two reports a late result is NOT: a job the worker itself carried to a
/// terminal status takes no second, different outcome (`InvalidJobStateException`), and
/// only an id this service never issued is `JobNotFoundException`.
#[tokio::test]
async fn a_terminated_job_and_an_unissued_id_are_refused_for_what_each_is() {
    let emulator = Emulator::new();
    let pipeline = "terminated-job";
    let (job_id, _) = claimed_job(&emulator, pipeline).await;

    // An id of the right shape that this service never issued: a job id is a v4 UUID, so
    // the refusal below is about the id being unknown rather than malformed.
    let unissued = "00000000-0000-4000-8000-000000000000";
    let (status, code, message) = emulator
        .refusal(
            "PutJobSuccessResult",
            &result_body("PutJobSuccessResult", unissued),
        )
        .await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (
            400,
            "JobNotFoundException",
            format!("Job with id '{unissued}' does not exist").as_str()
        ),
        "an id this service never issued is answered as the unknown job it is"
    );

    // The worker reports its own outcome, which the job takes...
    emulator
        .ok(
            "PutJobSuccessResult",
            &result_body("PutJobSuccessResult", &job_id),
        )
        .await;
    // ...and a SECOND, different outcome for it is the state error, naming the job the
    // request named.
    let (status, code, message) = emulator
        .refusal(
            "PutJobFailureResult",
            &result_body("PutJobFailureResult", &job_id),
        )
        .await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (
            400,
            "InvalidJobStateException",
            format!("Job with id {job_id} has already terminated").as_str()
        ),
        "a job the worker carried to a terminal status takes no second outcome"
    );
}
