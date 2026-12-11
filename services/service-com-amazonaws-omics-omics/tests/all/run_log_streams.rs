// SPDX-License-Identifier: CC0-1.0

//! Where a run's LOGS live: the CloudWatch Logs group this service publishes them in.
//!
//! A run's logs are not this service's to hold. HealthOmics publishes them, on the account's
//! behalf, into the log group it owns — `/aws/omics/WorkflowLog` — as the streams the run's
//! `logLocation` names, so a client enumerates, reads and reclaims them through CloudWatch
//! Logs itself. This suite therefore mounts CloudWatch Logs BESIDE this service on ONE engine,
//! exactly as the assembled router mounts them, and asserts every claim through that service's
//! own API: what it answers is answered by the service that owns the streams, and by nothing of
//! this one.
//!
//! The RULES under test:
//!
//! 1. The group is there from the moment a run that logs is accepted: `DescribeLogStreams`
//!    against it answers 200 (an empty page before anything has been written), where it answers
//!    `ResourceNotFoundException` on an emulator no such run has ever been started on.
//! 2. A run that has stopped has published its own streams in that group — its event log, the
//!    engine's account, one stream per task that wrote output, and its manifest — so each of
//!    them is enumerable, readable and DELETABLE: `DeleteLogStream` answers 200 and the stream
//!    is gone afterwards.
//! 3. `GetRun` reports the ARN of each stream the run has published, and each ARN is the one
//!    CloudWatch Logs itself reports for that stream.
//! 4. A run whose `logLevel` is `OFF` publishes none: no stream of that group names it, and a
//!    delete of one is refused.
//! 5. A run BATCH publishes a stream of its OWN in the same group — what the batch did, as
//!    against what any of its runs did — which is enumerable and deletable in the same way.
//!
//! The rows differ along what the rule generalises over: the run's log level, whether the run
//! completed or failed, how many tasks it performed, and whether a task wrote anything to its
//! standard streams.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::run_output_objects::{definition_zip, POLL_DEADLINE, POLL_PAUSE, WORKFLOW_NAME};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The log group HealthOmics publishes a run's logs in.
const LOG_GROUP: &str = "/aws/omics/WorkflowLog";

/// Where the runs of this suite send their outputs. No object store is mounted here — this
/// suite is about the logs — so nothing is stored there, which the run's own status does not
/// depend on.
const OUTPUT_URI: &str = "s3://omics-run-logs/runs";

/// One emulator with this service and CloudWatch Logs mounted on the SAME engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(service_com_amazonaws_omics_omics::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One restJson1 call against this service.
    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        self.dispatch("omics", method, path, &[], body).await
    }

    /// One awsJson1_1 call against CloudWatch Logs.
    async fn logs(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.dispatch(
            "logs",
            "POST",
            "/",
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", &format!("Logs_20140328.{operation}")),
            ],
            Some(body),
        )
        .await
    }

    async fn dispatch(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> (u16, Value) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDOMICSTEST/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=0000"
        );
        let payload = body
            .map(|body| serde_json::to_vec(body).expect("a serializable body"))
            .unwrap_or_default();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", host)
            .header("content-type", "application/json")
            .header("authorization", credential);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create a workflow whose definition is `document`, and answer its id.
    async fn create_workflow(&self, case: &str, document: &str) -> String {
        let (status, created) = self
            .call(
                "POST",
                "/workflow",
                Some(&json!({
                    "requestId": format!("wf-{case}"),
                    "name": format!("wf-{case}"),
                    "engine": "WDL",
                    "definitionZip": definition_zip(document),
                })),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateWorkflow, got {created:?}"
        );
        created
            .get("id")
            .and_then(Value::as_str)
            .expect("CreateWorkflow reports the workflow id")
            .to_string()
    }

    /// Start a run of `document` with `log_level`, and answer its id.
    async fn start_run(&self, case: &str, document: &str, log_level: Option<&str>) -> String {
        let workflow_id = self.create_workflow(case, document).await;
        let mut request = json!({
            "workflowId": workflow_id,
            "requestId": format!("run-{case}"),
            "roleArn": "arn:aws:iam::000000000000:role/OmicsWorkflowRole",
            "outputUri": OUTPUT_URI,
        });
        if let Some(level) = log_level {
            request["logLevel"] = json!(level);
        }
        let (status, started) = self.call("POST", "/run", Some(&request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from StartRun, got {started:?}"
        );
        started
            .get("id")
            .and_then(Value::as_str)
            .expect("StartRun reports the run id")
            .to_string()
    }

    /// Poll `GetRun` until the run reports `status`, and answer that reading.
    async fn settled_run(&self, case: &str, run_id: &str, expected: &str) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, body) = self.call("GET", &format!("/run/{run_id}"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetRun, got {body:?}"
            );
            if body.get("status").and_then(Value::as_str) == Some(expected) {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the run to settle {expected} within \
                 {POLL_DEADLINE:?}, last read {body:?}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The ids of the tasks the run itself reports, in the order it lists them.
    async fn task_ids(&self, case: &str, run_id: &str) -> Vec<String> {
        let (status, body) = self
            .call("GET", &format!("/run/{run_id}/task"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ListRunTasks, got {body:?}"
        );
        body.get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        item.get("taskId")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every stream of [`LOG_GROUP`] whose name starts with `prefix`, as `(name, arn)` pairs in
    /// the order CloudWatch Logs reports them.
    async fn streams(&self, case: &str, prefix: &str) -> Vec<(String, String)> {
        let (status, body) = self
            .logs(
                "DescribeLogStreams",
                &json!({ "logGroupName": LOG_GROUP, "logStreamNamePrefix": prefix }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from DescribeLogStreams for {prefix:?}, got {body:?}"
        );
        body.get("logStreams")
            .and_then(Value::as_array)
            .map(|streams| {
                streams
                    .iter()
                    .map(|stream| {
                        (
                            stream
                                .get("logStreamName")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            stream
                                .get("arn")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The messages one stream of [`LOG_GROUP`] carries, oldest first.
    async fn events(&self, case: &str, stream: &str) -> Vec<String> {
        let (status, body) = self
            .logs(
                "GetLogEvents",
                &json!({
                    "logGroupName": LOG_GROUP,
                    "logStreamName": stream,
                    "startFromHead": true,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetLogEvents for {stream:?}, got {body:?}"
        );
        body.get("events")
            .and_then(Value::as_array)
            .map(|events| {
                events
                    .iter()
                    .map(|event| {
                        event
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The ARN CloudWatch Logs names one stream of [`LOG_GROUP`] by, built the way every ARN of
/// this emulator is.
fn stream_arn(stream: &str) -> String {
    engine::emulator_arn(
        "logs",
        REGION,
        &format!("log-group:{LOG_GROUP}:log-stream:{stream}"),
    )
}

/// One row: a definition, the log level the run carries, and what the run must leave in the
/// log group.
struct Row {
    case: &'static str,
    document: String,
    /// The `logLevel` the run is started with, or `None` for a run that names none.
    /// Source: `smithy_query(query="shape",shape="RunLogLevel")` -> OFF | FATAL | ERROR | ALL.
    log_level: Option<&'static str>,
    /// The terminal `RunStatus` the run must reach.
    status: &'static str,
    /// One entry per task the run must perform, in the order the run reports them, holding
    /// the lines that task's command must have left on its standard streams. An entry that is
    /// empty is a task that wrote nothing, which publishes no stream of its own.
    tasks: Vec<Vec<&'static str>>,
    /// Whether this run publishes any stream at all.
    publishes: bool,
}

fn rows() -> Vec<Row> {
    vec![
        // A run that completes, with one task whose command writes to BOTH standard streams:
        // its own stream carries exactly what the command wrote.
        Row {
            case: "a completed run whose task wrote to both standard streams",
            document: format!(
                "version 1.1\n\n\
                 task speak {{\n  \
                   command <<<\n    echo out-one\n    echo out-two\n  >>>\n  \
                   output {{\n    String said = read_string(stdout())\n  }}\n\
                 }}\n\n\
                 workflow {WORKFLOW_NAME} {{\n  \
                   call speak\n  \
                   output {{\n    String said = speak.said\n  }}\n\
                 }}\n"
            ),
            log_level: None,
            status: "COMPLETED",
            tasks: vec![vec!["out-one", "out-two"]],
            publishes: true,
        },
        // A run that completes with NO task at all: the run's own streams are still published,
        // and there is no task stream to find.
        Row {
            case: "a completed run with no task",
            document: format!(
                "version 1.1\n\n\
                 workflow {WORKFLOW_NAME} {{\n  \
                   output {{\n    Int total = 1 + 1\n  }}\n\
                 }}\n"
            ),
            log_level: Some("ALL"),
            status: "COMPLETED",
            tasks: Vec::new(),
            publishes: true,
        },
        // TWO tasks, so a run publishes one stream per task it performed.
        Row {
            case: "a completed run with two tasks",
            document: format!(
                "version 1.1\n\n\
                 task first {{\n  \
                   command <<<\n    echo first-done\n  >>>\n  \
                   output {{\n    String said = read_string(stdout())\n  }}\n\
                 }}\n\n\
                 task second {{\n  \
                   command <<<\n    echo second-done\n  >>>\n  \
                   output {{\n    String said = read_string(stdout())\n  }}\n\
                 }}\n\n\
                 workflow {WORKFLOW_NAME} {{\n  \
                   call first\n  \
                   call second\n  \
                   output {{\n    \
                     String one = first.said\n    \
                     String two = second.said\n  }}\n\
                 }}\n"
            ),
            log_level: Some("ERROR"),
            status: "COMPLETED",
            tasks: vec![vec!["first-done"], vec!["second-done"]],
            publishes: true,
        },
        // A run whose work this emulator does not carry out: it FAILS, and the streams of a
        // stopped run are published for it exactly as for one that completed.
        Row {
            case: "a run whose work was not carried out",
            document: format!(
                "version 1.1\n\n\
                 workflow {WORKFLOW_NAME} {{\n  \
                   scatter (item in [1, 2]) {{\n    Int doubled = item * 2\n  }}\n\
                 }}\n"
            ),
            log_level: Some("FATAL"),
            status: "FAILED",
            tasks: Vec::new(),
            publishes: true,
        },
        // Logging turned OFF: the run publishes nothing at all. Last row, so the group itself
        // is there from the runs above — what is asserted here is that NO stream of it names
        // this run.
        Row {
            case: "a run with logging turned off",
            document: format!(
                "version 1.1\n\n\
                 workflow {WORKFLOW_NAME} {{\n  \
                   output {{\n    Int total = 2 + 2\n  }}\n\
                 }}\n"
            ),
            log_level: Some("OFF"),
            status: "COMPLETED",
            tasks: Vec::new(),
            publishes: false,
        },
    ]
}

#[tokio::test]
async fn the_log_group_is_there_from_the_moment_a_run_that_logs_is_started() {
    let emulator = Emulator::new();

    // Nothing has been started, so CloudWatch Logs holds no such group and says so.
    let (status, body) = emulator
        .logs(
            "DescribeLogStreams",
            &json!({ "logGroupName": LOG_GROUP }),
        )
        .await;
    assert_eq!(
        status, 400,
        "before any run: expected 400 from DescribeLogStreams, got {body:?}"
    );

    let run_id = emulator
        .start_run(
            "group-on-start",
            &format!(
                "version 1.1\n\nworkflow {WORKFLOW_NAME} {{\n  \
                 output {{\n    Int total = 1 + 1\n  }}\n}}\n"
            ),
            Some("ALL"),
        )
        .await;
    assert!(
        !run_id.is_empty(),
        "the start must report the run it accepted"
    );

    // The run was accepted with logging on, so the group it logs into is there — and a
    // paginator over it yields a page rather than raising.
    let (status, body) = emulator
        .logs(
            "DescribeLogStreams",
            &json!({ "logGroupName": LOG_GROUP }),
        )
        .await;
    assert_eq!(
        status, 200,
        "after StartRun: expected 200 from DescribeLogStreams, got {body:?}"
    );
    assert!(
        body.get("logStreams").and_then(Value::as_array).is_some(),
        "after StartRun: expected a logStreams page, got {body:?}"
    );
}

#[tokio::test]
async fn a_stopped_runs_log_streams_are_held_reported_and_deletable_by_cloudwatch_logs() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        let run_id = emulator
            .start_run(case, &row.document, row.log_level)
            .await;
        let settled = emulator.settled_run(case, &run_id, row.status).await;
        // The run's own UUID, which its manifest stream is named by alongside its id.
        let run_uuid = settled
            .get("uuid")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: GetRun reports the run's uuid"))
            .to_string();

        // The tasks the run itself reports, which is what its task streams are named by.
        let task_ids = emulator.task_ids(case, &run_id).await;
        assert_eq!(
            task_ids.len(),
            row.tasks.len(),
            "case {case:?}: expected {} task(s) of the run, got {task_ids:?}",
            row.tasks.len()
        );

        let run_stream = format!("run/{run_id}");
        let engine_stream = format!("run/{run_id}/engine");
        let manifest_stream = format!("manifest/run/{run_id}/{run_uuid}");
        let mut expected: Vec<String> = Vec::new();
        if row.publishes {
            expected.push(run_stream.clone());
            expected.push(engine_stream.clone());
            for (task_id, lines) in task_ids.iter().zip(&row.tasks) {
                if !lines.is_empty() {
                    expected.push(format!("run/{run_id}/task/{task_id}"));
                }
            }
            expected.push(manifest_stream.clone());
        }

        // What CloudWatch Logs holds for this run, read through its own enumeration. Both
        // prefixes a run's streams live under are asked for.
        let mut held: Vec<(String, String)> = emulator.streams(case, &run_stream).await;
        held.extend(emulator.streams(case, &format!("manifest/run/{run_id}")).await);
        let names: Vec<String> = held.iter().map(|(name, _)| name.clone()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        let mut wanted = expected.clone();
        wanted.sort();
        assert_eq!(
            sorted, wanted,
            "case {case:?}: expected CloudWatch Logs to hold {wanted:?} for the run, got \
             {names:?}"
        );

        // What `GetRun` reports about them: the ARN of each published stream, and the same ARN
        // the service that holds the stream reports for it.
        let location = settled.get("logLocation");
        if row.publishes {
            let location = location.unwrap_or_else(|| {
                panic!("case {case:?}: expected a logLocation, got {settled:?}")
            });
            for (member, stream) in [
                ("runLogStream", &run_stream),
                ("engineLogStream", &engine_stream),
                ("manifestLogStream", &manifest_stream),
            ] {
                let reported = location.get(member).and_then(Value::as_str);
                let arn = stream_arn(stream);
                assert_eq!(
                    reported,
                    Some(arn.as_str()),
                    "case {case:?}: expected {member} to be {arn:?}, got {reported:?}"
                );
                let held_arn = held
                    .iter()
                    .find(|(name, _)| name == stream)
                    .map(|(_, arn)| arn.clone());
                assert_eq!(
                    held_arn.as_deref(),
                    Some(arn.as_str()),
                    "case {case:?}: expected CloudWatch Logs to name {stream:?} {arn:?}, got \
                     {held_arn:?}"
                );
            }
        } else {
            assert!(
                location.is_none() || location == Some(&Value::Null),
                "case {case:?}: a run that publishes no log reports no logLocation, got \
                 {location:?}"
            );
        }

        // The run's own stream carries the events of its steps, and each task's stream exactly
        // what that task's command wrote.
        if row.publishes {
            let events = emulator.events(case, &run_stream).await;
            assert!(
                events.iter().any(|record| record.contains(&run_id)
                    && record.contains(row.status)),
                "case {case:?}: expected the run's own stream to report it ending \
                 {}, got {events:?}",
                row.status
            );
            for (task_id, lines) in task_ids.iter().zip(&row.tasks) {
                if lines.is_empty() {
                    continue;
                }
                let stream = format!("run/{run_id}/task/{task_id}");
                let written = emulator.events(case, &stream).await;
                assert_eq!(
                    written,
                    lines.iter().map(|line| line.to_string()).collect::<Vec<_>>(),
                    "case {case:?}: expected {stream:?} to carry what the command wrote, got \
                     {written:?}"
                );
            }
            // The manifest names the run and every task it performed, as one record each.
            let manifest = emulator.events(case, &manifest_stream).await;
            assert_eq!(
                manifest.len(),
                1 + task_ids.len(),
                "case {case:?}: expected one manifest record for the run and one per task, \
                 got {manifest:?}"
            );
            for record in &manifest {
                let document: Value = serde_json::from_str(record).unwrap_or_else(|error| {
                    panic!("case {case:?}: a manifest record is JSON: {error}: {record:?}")
                });
                assert_eq!(
                    document.get("runId").and_then(Value::as_str),
                    Some(run_id.as_str()),
                    "case {case:?}: every manifest record names its run, got {document:?}"
                );
            }
        }

        // Every stream the run published is DELETABLE through CloudWatch Logs, and is gone
        // afterwards; a stream that was never published is refused.
        for stream in &expected {
            let (status, body) = emulator
                .logs(
                    "DeleteLogStream",
                    &json!({ "logGroupName": LOG_GROUP, "logStreamName": stream }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from DeleteLogStream for {stream:?}, got {body:?}"
            );
            let (status, body) = emulator
                .logs(
                    "DeleteLogStream",
                    &json!({ "logGroupName": LOG_GROUP, "logStreamName": stream }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 deleting {stream:?} twice, got {body:?}"
            );
        }
        if !row.publishes {
            let (status, body) = emulator
                .logs(
                    "DeleteLogStream",
                    &json!({ "logGroupName": LOG_GROUP, "logStreamName": run_stream }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: a run that publishes no log has no stream to delete, got \
                 {status} {body:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_settled_run_batch_publishes_its_own_log_stream_in_the_same_group() {
    let case = "a batch of two run settings";
    let emulator = Emulator::new();
    let workflow_id = emulator
        .create_workflow(
            "batch-log",
            &format!(
                "version 1.1\n\nworkflow {WORKFLOW_NAME} {{\n  \
                 output {{\n    Int total = 3 + 4\n  }}\n}}\n"
            ),
        )
        .await;

    let run_setting_ids = ["first", "second"];
    let (status, started) = emulator
        .call(
            "POST",
            "/runBatch",
            Some(&json!({
                "requestId": "batch-log",
                "defaultRunSetting": {
                    "workflowId": workflow_id,
                    "roleArn": "arn:aws:iam::000000000000:role/OmicsWorkflowRole",
                    "outputUri": OUTPUT_URI,
                },
                "batchRunSettings": {
                    "inlineSettings": run_setting_ids
                        .iter()
                        .map(|id| json!({ "runSettingId": id }))
                        .collect::<Vec<_>>(),
                },
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from StartRunBatch, got {started:?}"
    );
    let batch_id = started
        .get("id")
        .and_then(Value::as_str)
        .expect("StartRunBatch reports the batch id")
        .to_string();

    // Poll the CONDITION — the batch resting in a terminal state — rather than waiting a span.
    // Source: `DeleteBatch` names them (PROCESSED | FAILED | CANCELLED | RUNS_DELETE_FAILED |
    // RUNS_DELETED).
    let terminal = ["PROCESSED", "FAILED", "CANCELLED", "RUNS_DELETE_FAILED", "RUNS_DELETED"];
    let deadline = Instant::now() + POLL_DEADLINE;
    let settled = loop {
        let (status, body) = emulator
            .call("GET", &format!("/runBatch/{batch_id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetBatch, got {body:?}"
        );
        let reported = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if terminal.contains(&reported.as_str()) {
            break reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the batch to settle within {POLL_DEADLINE:?}, last read \
             {body:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    };

    // The batch's OWN stream is one CloudWatch Logs holds, carrying what the batch did.
    let batch_stream = format!("runBatch/{batch_id}");
    let held = emulator.streams(case, &batch_stream).await;
    let names: Vec<String> = held.iter().map(|(name, _)| name.clone()).collect();
    assert_eq!(
        names,
        vec![batch_stream.clone()],
        "case {case:?}: expected CloudWatch Logs to hold {batch_stream:?}, got {names:?}"
    );
    let events = emulator.events(case, &batch_stream).await;
    assert!(
        events
            .iter()
            .any(|record| record.contains(&batch_id) && record.contains(&settled)),
        "case {case:?}: expected the batch's stream to report it ending {settled}, got \
         {events:?}"
    );
    for run_setting_id in run_setting_ids {
        assert!(
            events.iter().any(|record| record.contains(run_setting_id)),
            "case {case:?}: expected the batch's stream to report the submission of \
             {run_setting_id:?}, got {events:?}"
        );
    }

    // And it is reclaimed through the service that holds it, exactly as a run's streams are.
    let (status, body) = emulator
        .logs(
            "DeleteLogStream",
            &json!({ "logGroupName": LOG_GROUP, "logStreamName": batch_stream }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from DeleteLogStream for {batch_stream:?}, got {body:?}"
    );
    let (status, body) = emulator
        .logs(
            "DeleteLogStream",
            &json!({ "logGroupName": LOG_GROUP, "logStreamName": batch_stream }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 deleting {batch_stream:?} twice, got {body:?}"
    );
}
