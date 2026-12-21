// SPDX-License-Identifier: CC0-1.0

//! What an execution STARTED AFTER another one was abandoned runs, end to end over the
//! wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`), with S3 mounted beside CodePipeline
//! on one engine because a source action reads its object there.
//!
//! RULE: a stop releases the stage it abandoned, so the next execution of the pipeline
//! runs its actions exactly as the first one did — its source action resolves the revision
//! and succeeds, and every action of the stage behind it is reached, each as an action
//! execution of its own. An abandoned predecessor leaves nothing holding the stage.
//!
//! The rows differ along how many actions the second stage holds, which is what the
//! history a reader pages through is made of: one action, and a stage WIDE enough that
//! every one of its actions has to be opened at once.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern. IAM is not mounted here, so
/// `CreatePipeline`'s role check has no answer and the declaration is accepted.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The stage and action names the pipeline's source stage carries, and the stage behind
/// it whose actions wait for an approver.
const SOURCE_STAGE: &str = "Fetch";
const SOURCE_ACTION: &str = "Bundle";
const GATE_STAGE: &str = "Gate";

/// How long a wait for the clock-owed steps of an execution looks again for: each becomes
/// due `state::execution::ACTION_STEP` (300 ms) after the one before it, so this is a
/// generous ceiling at which the test reports what it last saw rather than a schedule
/// anything is timed against.
const WAIT: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_millis(50);

/// One emulator: the shared engine with CodePipeline and S3 on it, and the router that
/// dispatches to both.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    async fn cp(&self, operation: &str, body: &Value) -> (u16, Value) {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/codepipeline/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method("POST")
            .uri("https://codepipeline.us-east-1.amazonaws.com/")
            .header("host", "codepipeline.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or_else(|error| {
                panic!("{operation}: response body is not JSON ({error}): {body:?}")
            })
        };
        (status, parsed)
    }

    /// One CodePipeline call that must succeed.
    async fn ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self.cp(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One S3 request, path style, the way the emulated S3 service routes it.
    async fn s3(&self, method: &str, uri: &str, body: &[u8]) -> u16 {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.us-east-1.amazonaws.com{uri}"))
            .header("host", "s3.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a valid request");
        self.router.dispatch(request).await.status().as_u16()
    }

    /// Create a bucket and write the object the source action reads.
    async fn with_source(&self, bucket: &str, key: &str) {
        let status = self.s3("PUT", &format!("/{bucket}"), b"").await;
        assert_eq!(status, 200, "the bucket {bucket:?} must be created");
        let status = self
            .s3("PUT", &format!("/{bucket}/{key}"), b"the application bytes")
            .await;
        assert_eq!(status, 200, "the object {bucket}/{key} must be written");
    }

    /// Every action execution `ListActionExecutions` reports for one execution.
    async fn action_executions(&self, pipeline: &str, execution: &str) -> Vec<Value> {
        let listed = self
            .ok(
                "ListActionExecutions",
                &json!({
                    "pipelineName": pipeline,
                    "filter": {"pipelineExecutionId": execution},
                }),
            )
            .await;
        listed["actionExecutionDetails"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Wait until `execution` reports `expected` action executions, answering them.
    async fn wait_for_action_executions(
        &self,
        case: &str,
        pipeline: &str,
        execution: &str,
        expected: usize,
    ) -> Vec<Value> {
        let deadline = Instant::now() + WAIT;
        loop {
            let listed = self.action_executions(pipeline, execution).await;
            if listed.len() >= expected {
                return listed;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {expected} action executions of {execution}, got \
                 {} within {WAIT:?}",
                listed.len()
            );
            tokio::time::sleep(LOOK).await;
        }
    }

    /// The status of one execution.
    async fn execution_status(&self, pipeline: &str, execution: &str) -> String {
        let listed = self
            .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        listed["pipelineExecutionSummaries"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|summary| summary["pipelineExecutionId"] == json!(execution))
            .and_then(|summary| summary["status"].as_str())
            .unwrap_or_default()
            .to_string()
    }

    /// Wait until `execution` reaches `expected`.
    async fn wait_for_execution_status(
        &self,
        case: &str,
        pipeline: &str,
        execution: &str,
        expected: &str,
    ) {
        let deadline = Instant::now() + WAIT;
        loop {
            let status = self.execution_status(pipeline, execution).await;
            if status == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {execution} never reached {expected:?}, last {status:?}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }
}

/// The declaration of a pipeline whose first stage reads one S3 object and whose second
/// stage holds `approvals` manual approvals, all at the same run order — so reaching the
/// stage opens every one of them at once.
fn declaration(name: &str, bucket: &str, key: &str, approvals: usize) -> Value {
    let gates: Vec<Value> = (0..approvals)
        .map(|index| {
            json!({
                "name": format!("Approve{index}"),
                "actionTypeId": {
                    "category": "Approval", "owner": "AWS",
                    "provider": "Manual", "version": "1",
                },
                "runOrder": 1,
            })
        })
        .collect();
    json!({
        "pipeline": {
            "name": name,
            "roleArn": ROLE_ARN,
            "pipelineType": "V2",
            "artifactStore": {"type": "S3", "location": bucket},
            "stages": [
                {
                    "name": SOURCE_STAGE,
                    "actions": [{
                        "name": SOURCE_ACTION,
                        "actionTypeId": {
                            "category": "Source", "owner": "AWS",
                            "provider": "S3", "version": "1",
                        },
                        "configuration": {
                            "S3Bucket": bucket,
                            "S3ObjectKey": key,
                            "PollForSourceChanges": "false",
                        },
                        "outputArtifacts": [{"name": "Bundle"}],
                    }],
                },
                {"name": GATE_STAGE, "actions": gates},
            ],
        }
    })
}

/// RULE: an execution started after the previous one was abandoned runs its own actions —
/// its source action resolves the revision and succeeds, and every action of the stage
/// behind it is opened — so its history lists one action execution per declared action.
#[tokio::test]
async fn an_execution_started_after_an_abandoned_one_runs_every_action() {
    // (case, how many approvals the second stage holds)
    let rows: Vec<(&str, usize)> = vec![
        ("one action behind the source", 1),
        ("a wide stage, every action opened at once", 10),
    ];

    for (index, (case, approvals)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("restarted-{index}");
        let bucket = format!("restarted-bucket-{index}");
        emulator.with_source(&bucket, "source.zip").await;
        emulator
            .ok(
                "CreatePipeline",
                &declaration(&pipeline, &bucket, "source.zip", approvals),
            )
            .await;

        // The run the creation started: every declared action is reached, the source
        // action succeeds and the approvals wait for an approver.
        let listed = emulator
            .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let first = listed["pipelineExecutionSummaries"][0]["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the creation started a run, got {listed}"))
            .to_string();
        emulator
            .wait_for_action_executions(case, &pipeline, &first, approvals + 1)
            .await;

        // Abandoned: the run gives the stage up and reaches a terminal status.
        emulator
            .ok(
                "StopPipelineExecution",
                &json!({
                    "pipelineName": pipeline,
                    "pipelineExecutionId": first,
                    "abandon": true,
                    "reason": "no longer needed",
                }),
            )
            .await;
        emulator
            .wait_for_execution_status(case, &pipeline, &first, "Stopped")
            .await;

        // The next run performs its own actions: nothing the abandoned run held keeps it
        // out of either stage.
        let started = emulator
            .ok("StartPipelineExecution", &json!({"name": pipeline}))
            .await;
        let second = started["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start reports an id, got {started}"))
            .to_string();
        let listed = emulator
            .wait_for_action_executions(case, &pipeline, &second, approvals + 1)
            .await;
        assert_eq!(
            listed.len(),
            approvals + 1,
            "case {case:?}: expected one action execution per declared action, got \
             {listed:?}"
        );
        let source = listed
            .iter()
            .find(|detail| detail["actionName"] == json!(SOURCE_ACTION))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the source action is listed, got {listed:?}"));
        assert_eq!(
            source["status"],
            json!("Succeeded"),
            "case {case:?}: the restarted run's source action resolved its revision, got \
             {source}"
        );
        let waiting = listed
            .iter()
            .filter(|detail| {
                detail["stageName"] == json!(GATE_STAGE) && detail["status"] == json!("InProgress")
            })
            .count();
        assert_eq!(
            waiting, approvals,
            "case {case:?}: every action of the stage behind the source is opened, got \
             {listed:?}"
        );
        // And the revision the restarted run resolved is reported for it.
        let revisions = emulator
            .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await["pipelineExecutionSummaries"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|summary| summary["pipelineExecutionId"] == json!(second))
            .and_then(|summary| summary["sourceRevisions"].as_array().cloned())
            .unwrap_or_default();
        assert_eq!(
            revisions.len(),
            1,
            "case {case:?}: the restarted run reports the revision its source resolved, \
             got {revisions:?}"
        );
    }
}
