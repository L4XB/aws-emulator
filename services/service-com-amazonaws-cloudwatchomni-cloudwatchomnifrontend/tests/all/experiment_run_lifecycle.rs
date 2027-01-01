// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for CloudWatchOmni's experiment-RUN surface: `PutExperimentRunResults`,
//! `CompleteExperimentRun`, `StopExperimentRun`, `GetExperimentRun` and
//! `DeleteExperimentRun`.
//!
//! The rule under test: **a reported run is state this service HOLDS — the first
//! `PutExperimentRunResults` for a `runId` creates it from the `run` block that call carries,
//! every later call reports more cases into that same run, each case's status is derived from
//! the scores the producer reported and the rule the run holds, and the run's counts, rates and
//! evaluator metrics are read off those cases; completing the run ends it, computes its verdict
//! and writes its record and one record per case into the log stream `{experimentId}/{runId}` of
//! the experiment's results log group; and a run that has ended, or whose id was deleted, takes
//! no more results.** Every assertion below is made against what the operations themselves
//! answer and what CloudWatch Logs itself holds, never against a copy kept beside them.
//!
//! Two services have to agree for the completion row to hold: this service owns the experiment
//! and its runs, and CloudWatch Logs holds the group, the stream and the events the run's
//! records land in. Both are mounted on ONE engine here, in THIS crate's test target, the way
//! `core/router/src/lib.rs` mounts them — CloudWatch Logs as a dev-dependency for this harness
//! — so the suite drives both services without the one test binary that links every service
//! crate of the workspace.
//!
//! The rows differ along what each rule generalises over: the execution outcome a case was
//! reported with and the scores it carried (which is what decides its status), whether the run
//! holds a rule to pass or fail a case against, how many calls the cases arrive in, and which
//! end the run reaches (completed, stopped, deleted).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::complete_experiment_run::{
    CompleteExperimentRun, CompleteExperimentRunError, CompleteExperimentRunErrorModeled,
};
use omni::ops::create_experiment::CreateExperiment;
use omni::ops::delete_experiment_run::{
    DeleteExperimentRun, DeleteExperimentRunError, DeleteExperimentRunErrorModeled,
};
use omni::ops::get_experiment_run::{
    GetExperimentRun, GetExperimentRunError, GetExperimentRunErrorModeled,
};
use omni::ops::put_experiment_run_results::{
    PutExperimentRunResults, PutExperimentRunResultsError, PutExperimentRunResultsErrorModeled,
};
use omni::ops::stop_experiment_run::{StopExperimentRun, StopExperimentRunError};
use omni::ops::types::{
    CaseCriterion, CaseEvaluatorResult, CaseTurn, CompleteExperimentRunInput, CreateExperimentInput,
    CustomTarget, DatasetExperimentConfig, DeleteExperimentRunInput, EvaluatorCriterion,
    EvaluatorRef, ExperimentCaseResult, ExperimentConfig, ExperimentEvaluator, ExperimentProducer,
    ExperimentRunDataset, ExperimentRunDetails, ExperimentRule, ExperimentTarget, GateBound,
    GetExperimentRunInput, PutExperimentRunResultsInput, ReportedRunInfo, RuleThreshold, RunGate,
    RunMetric, StopExperimentRunInput, TargetConfig, TargetDefinition, TargetUnitValue,
};
use omni::scaffolded::Scaffolded;

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The evaluator every run below is scored with.
const EVALUATOR: &str = "helpfulness";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them, plus the request metadata a handler reads.
struct Omni {
    engine: Arc<engine::InMemoryEngine>,
    service: omni::EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

impl Omni {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(omni::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        let (parts, ()) = http::Request::builder()
            .method("POST")
            .uri("/service/CloudWatchOmniFrontend/operation/Unused")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEMULATOR/20260101/{REGION}/cloudwatch/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(())
            .expect("a well-formed request")
            .into_parts();
        Self {
            service: omni::EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts,
        }
    }

    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    /// Create an experiment writing its run results to `log_group`, and answer its id.
    async fn experiment(&self, log_group: &str) -> String {
        let created = CreateExperiment::new(Arc::clone(&self.engine))
            .handle(
                CreateExperimentInput {
                    client_token: None,
                    name: Some("answers".to_string()),
                    description: None,
                    target: ExperimentTarget {
                        name: Some("Answer service".to_string()),
                        service_name: "answer-service".to_string(),
                        environment: "staging".to_string(),
                        // A target the producer drives itself, which is the kind a reported
                        // run tests: "Any other target, such as a prompt, a model, or a
                        // script. Reported runs only" (`TargetDefinition$custom`).
                        definition: TargetDefinition::Custom(TargetUnitValue {}),
                    },
                    experiment_type: "DATASET".to_string(),
                    experiment_config: ExperimentConfig::Dataset(DatasetExperimentConfig {
                        execution_role_arn: "arn:aws:iam::000000000000:role/OmniRunner".to_string(),
                        results_log_group: log_group.to_string(),
                        trace_log_groups: None,
                        collect_trace_stats: None,
                    }),
                    tags: None,
                },
                &self.ctx(),
            )
            .await
            .expect("the create is accepted");
        created.experiment.experiment_id
    }

    async fn put(
        &self,
        input: &PutExperimentRunResultsInput,
    ) -> Result<omni::ops::types::PutExperimentRunResultsOutput, PutExperimentRunResultsError> {
        PutExperimentRunResults::new(Arc::clone(&self.engine))
            .handle(input.clone(), &self.ctx())
            .await
    }

    async fn complete(
        &self,
        experiment_id: &str,
        run_id: &str,
    ) -> Result<ExperimentRunDetails, CompleteExperimentRunError> {
        CompleteExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                CompleteExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .map(|output| output.run)
    }

    async fn stop(
        &self,
        experiment_id: &str,
        run_id: &str,
        detail: Option<&str>,
    ) -> Result<ExperimentRunDetails, StopExperimentRunError> {
        StopExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                StopExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                    detail: detail.map(str::to_string),
                },
                &self.ctx(),
            )
            .await
            .map(|output| output.run)
    }

    async fn get(
        &self,
        experiment_id: &str,
        run_id: &str,
    ) -> Result<ExperimentRunDetails, GetExperimentRunError> {
        GetExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                GetExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
            .map(|output| output.run)
    }

    async fn delete(
        &self,
        experiment_id: &str,
        run_id: &str,
    ) -> Result<omni::ops::types::DeleteExperimentRunOutput, DeleteExperimentRunError> {
        DeleteExperimentRun::new(Arc::clone(&self.engine))
            .handle(
                DeleteExperimentRunInput {
                    experiment_id: experiment_id.to_string(),
                    run_id: run_id.to_string(),
                },
                &self.ctx(),
            )
            .await
    }

    /// Call one CloudWatch Logs operation, answered with its status and parsed body.
    async fn logs(&self, operation: &str, request: &Value) -> (u16, Value) {
        let http_request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("logs.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEMULATOR/20260101/{REGION}/logs/aws4_request, \
                     SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(Bytes::from(request.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(http_request).await;
        let status = response.status().as_u16();
        let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, payload)
    }

    /// The records CloudWatch Logs holds in one stream of `log_group`, parsed.
    async fn records(&self, log_group: &str, log_stream: &str) -> Vec<Value> {
        let (status, payload) = self
            .logs(
                "GetLogEvents",
                &json!({ "logGroupName": log_group, "logStreamName": log_stream }),
            )
            .await;
        assert_eq!(
            status, 200,
            "expected the run's log stream to be readable, got {status} with {payload}"
        );
        payload["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|event| {
                serde_json::from_str(event["message"].as_str().unwrap_or("null"))
                    .unwrap_or(Value::Null)
            })
            .collect()
    }
}

/// Require a modelled failure with the status and error code the model declares for it, and
/// answer its message.
fn expect_modelled_error<O: std::fmt::Debug, E: OperationError + std::fmt::Debug>(
    case: &str,
    result: Result<O, E>,
    expected_status: u16,
    expected_code: &str,
) -> E {
    match result {
        Ok(output) => panic!(
            "case {case:?}: expected {expected_code} ({expected_status}), got Ok({output:?})"
        ),
        Err(error) => {
            assert_eq!(
                error.shape_name(),
                expected_code,
                "case {case:?}: expected error code {expected_code}, got {error:?}"
            );
            assert_eq!(
                error.http_status(),
                expected_status,
                "case {case:?}: expected HTTP {expected_status} for {expected_code}, got {}",
                error.http_status()
            );
            error
        }
    }
}

/// The log group this suite's experiments write their results to: inside the namespace this
/// service writes and creates groups in.
fn log_group(leaf: &str) -> String {
    format!("{}{leaf}", omni::state::RESULTS_LOG_GROUP_PREFIX)
}

/// A trace id of the form `ExperimentTraceId` admits — 32 hexadecimal digits — for `case_id`'s
/// turns, so a case a producer reports as COMPLETED carries the trace every turn of one needs.
fn trace_id(case_id: &str) -> String {
    let digits: String = case_id.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("{digits:0<32}").chars().take(32).collect()
}

/// One case as a producer reports it: `score` and `label` are what the evaluator answered,
/// `error` the code it failed with.
fn case(
    case_id: &str,
    execution_status: &str,
    score: Option<f64>,
    error: Option<&str>,
) -> ExperimentCaseResult {
    let scored = score.is_some() || error.is_some();
    ExperimentCaseResult {
        case_id: case_id.to_string(),
        session_id: Some(format!("session-{case_id}")),
        execution_status: execution_status.to_string(),
        status_reason: matches!(execution_status, "TARGET_ERROR" | "TIMED_OUT")
            .then(|| "TARGET_INVOKE_ERROR".to_string()),
        turns: (execution_status != "NOT_RUN").then(|| {
            vec![CaseTurn {
                trace_id: Some(trace_id(case_id)),
                input: Some(format!("ask {case_id}")),
                output: Some(format!("answer {case_id}")),
                truncated: None,
            }]
        }),
        evaluators: scored.then(|| {
            vec![CaseEvaluatorResult {
                evaluator_id: EVALUATOR.to_string(),
                score,
                label: None,
                explanation: None,
                explanation_truncated: None,
                error: error.map(|code| omni::ops::types::ScoringError {
                    code: code.to_string(),
                }),
            }]
        }),
    }
}

/// The definition of a reported run testing `case_count` cases, with a rule requiring the
/// evaluator to score at least 0.5 when `rule` is set.
fn run_info(case_count: i32, rule: bool) -> ReportedRunInfo {
    ReportedRunInfo {
        producer: ExperimentProducer {
            kind: "SDK".to_string(),
            name: "omni-harness".to_string(),
            version: Some("1.2.3".to_string()),
            external_id: None,
        },
        rule: rule.then(|| ExperimentRule {
            source: "INLINE".to_string(),
            name: Some("answers must help".to_string()),
            case_criteria: Some(vec![CaseCriterion::Evaluator(EvaluatorCriterion {
                evaluator_id: EVALUATOR.to_string(),
                threshold: RuleThreshold::minScore(0.5),
            })]),
            gates: Vec::new(),
            content_hash: None,
        }),
        control: None,
        evaluators: Some(vec![ExperimentEvaluator {
            evaluator_id: EVALUATOR.to_string(),
            rating_scale: Some("NUMERIC".to_string()),
            score_direction: Some("HIGHER_IS_BETTER".to_string()),
        }]),
        target: Some(TargetConfig::Custom(CustomTarget {
            version: Some("answers-v7".to_string()),
            endpoint: None,
        })),
        dataset: ExperimentRunDataset {
            source: "FILE".to_string(),
            id: None,
            name: Some("answer-cases".to_string()),
            version: Some("3".to_string()),
            case_count: Some(case_count),
            content_hash: None,
        },
        metadata: None,
        description: Some("the nightly answer check".to_string()),
        started_at: None,
    }
}

/// A report of `results` into `run_id`, carrying `run` when it is the call that creates it.
fn put_input(
    experiment_id: &str,
    run_id: &str,
    run: Option<ReportedRunInfo>,
    results: Vec<ExperimentCaseResult>,
) -> PutExperimentRunResultsInput {
    PutExperimentRunResultsInput {
        experiment_id: experiment_id.to_string(),
        run_id: run_id.to_string(),
        client_token: None,
        run,
        results,
    }
}

/// A case's status is derived from HOW it ran and from what the run's rule asks of its scores,
/// and the first call for a `runId` is the one that creates the run.
///
/// The rows span every `CaseExecutionStatus` the model declares, a score meeting the rule's
/// criterion and one below it, a scorer that answered with an error, and — in the second run —
/// the same scores on a run with no rule to pass or fail them against.
#[tokio::test]
async fn a_reported_cases_status_follows_from_its_scores_and_the_runs_rule() {
    let omni = Omni::new();
    let group = log_group("derivation");
    let experiment_id = omni.experiment(&group).await;

    let judged = [
        ("a score meeting the rule's criterion", case("met", "COMPLETED", Some(0.9), None), "PASSED"),
        ("a score below it", case("below", "COMPLETED", Some(0.1), None), "FAILED"),
        (
            "a scorer that answered with an error",
            case("unscored", "COMPLETED", None, Some("SCORING_ERROR")),
            "NOT_SCORED",
        ),
        (
            "a case the target failed to answer",
            case("errored", "TARGET_ERROR", None, None),
            "TARGET_ERROR",
        ),
        (
            "a case that ran out of time",
            case("slow", "TIMED_OUT", None, None),
            "TIMED_OUT",
        ),
        (
            "a case that was never run",
            case("skipped", "NOT_RUN", None, None),
            "NOT_RUN",
        ),
    ];
    let reported = omni
        .put(&put_input(
            &experiment_id,
            "run-judged",
            Some(run_info(6, true)),
            judged.iter().map(|(_, result, _)| result.clone()).collect(),
        ))
        .await
        .expect("a well-formed report is accepted");
    assert!(
        reported.run_created,
        "the first call for a runId creates the run, got runCreated {}",
        reported.run_created
    );
    assert_eq!(
        reported.case_writes.len(),
        judged.len(),
        "expected one caseWrites entry per submitted result, got {:?}",
        reported.case_writes
    );
    for ((label, result, expected), write) in judged.iter().zip(&reported.case_writes) {
        assert_eq!(
            (write.case_id.as_str(), write.status.as_str()),
            (result.case_id.as_str(), *expected),
            "case {label:?}: expected {expected:?} for {:?}, got {write:?}",
            result.case_id
        );
    }

    // The same scores on a run with NO rule: a case that ran and was scored is COMPLETED,
    // because there is nothing to pass or fail it against.
    let unjudged = omni
        .put(&put_input(
            &experiment_id,
            "run-unjudged",
            Some(run_info(2, false)),
            vec![
                case("met", "COMPLETED", Some(0.9), None),
                case("below", "COMPLETED", Some(0.1), None),
            ],
        ))
        .await
        .expect("a well-formed report is accepted");
    for write in &unjudged.case_writes {
        assert_eq!(
            write.status, "COMPLETED",
            "case {:?}: a run with no rule reports a scored case as COMPLETED, got {write:?}",
            write.case_id
        );
    }

    // A later call reports MORE cases into the same run rather than creating a second one.
    let more = omni
        .put(&put_input(
            &experiment_id,
            "run-unjudged",
            None,
            vec![case("third", "COMPLETED", Some(0.4), None)],
        ))
        .await
        .expect("a later report into an open run is accepted");
    assert!(
        !more.run_created,
        "a later call reports into the run that already exists, got runCreated {}",
        more.run_created
    );
    let run = omni
        .get(&experiment_id, "run-unjudged")
        .await
        .expect("the run reads back");
    let summary = run.summary.expect("a run reports its case summary");
    assert_eq!(
        (summary.cases_reported, summary.cases_total),
        (Some(3), Some(3)),
        "expected the cases of both calls to be held on one run, got {summary:?}"
    );
}

/// Completing a run ends it, reads its verdict off the cases it holds, and writes its record
/// and one record per case into the log stream of the experiment's results log group.
#[tokio::test]
async fn a_completed_run_writes_its_record_and_one_per_case_to_its_log_stream() {
    let omni = Omni::new();
    let group = log_group("completion");
    // The results log group is the ACCOUNT's: CloudWatch Logs holds it because a client created
    // it, and this service writes into it.
    let (created, payload) = omni
        .logs("CreateLogGroup", &json!({ "logGroupName": group }))
        .await;
    assert_eq!(
        created, 200,
        "expected the results log group to be created, got {created} with {payload}"
    );
    let experiment_id = omni.experiment(&group).await;
    omni.put(&put_input(
        &experiment_id,
        "nightly-1",
        Some(run_info(2, true)),
        vec![
            case("met", "COMPLETED", Some(0.9), None),
            case("below", "COMPLETED", Some(0.1), None),
        ],
    ))
    .await
    .expect("a well-formed report is accepted");

    let completed = omni
        .complete(&experiment_id, "nightly-1")
        .await
        .expect("an open run is completed");
    assert_eq!(
        completed.status, "COMPLETED",
        "a completed run reports the status it reached, got {completed:?}"
    );
    let summary = completed
        .summary
        .as_ref()
        .expect("a completed run reports its case summary");
    assert_eq!(
        (summary.passed, summary.failed, summary.not_run, summary.pass_rate),
        (Some(1), Some(1), Some(0), Some(0.5)),
        "the counts and the pass rate are read off the run's cases, got {summary:?}"
    );
    let metrics = completed
        .metrics
        .as_ref()
        .expect("a completed run reports its evaluator metrics");
    assert_eq!(
        metrics
            .iter()
            .map(|metric| (metric.evaluator_id.as_str(), metric.average, metric.scored_count))
            .collect::<Vec<_>>(),
        vec![(EVALUATOR, Some(0.5), Some(2))],
        "the evaluator's statistics are read off the scores its cases carried, got {metrics:?}"
    );

    // The records are in CloudWatch Logs itself, in the stream named after the run.
    let records = omni
        .records(&group, &format!("{experiment_id}/nightly-1"))
        .await;
    let names: Vec<&str> = records
        .iter()
        .filter_map(|record| record["name"].as_str())
        .collect();
    assert_eq!(
        names,
        vec!["experiment.run", "experiment.case", "experiment.case"],
        "expected the run's own record and one per case, got {records:?}"
    );
    let run_record = &records[0];
    let attributes = &run_record["attributes"];
    assert_eq!(
        (
            attributes["experiment.id"].as_str(),
            attributes["run.id"].as_str(),
            attributes["status"].as_str(),
            attributes["summary.casesTotal"].as_i64(),
            attributes["summary.notRun"].as_i64(),
        ),
        (
            Some(experiment_id.as_str()),
            Some("nightly-1"),
            Some("COMPLETED"),
            Some(2),
            Some(0),
        ),
        "the run record reports the run it is the record of, got {run_record:?}"
    );
    assert_eq!(
        run_record["resource"]["attributes"]["service.name"].as_str(),
        Some("answer-service"),
        "every record names the service under test, got {run_record:?}"
    );
    assert_eq!(
        run_record["resource"]["attributes"]["deployment.environment.name"].as_str(),
        Some("staging"),
        "every record names the environment the target runs in, got {run_record:?}"
    );
    let case_ids: Vec<&str> = records[1..]
        .iter()
        .filter_map(|record| record["attributes"]["case.id"].as_str())
        .collect();
    assert_eq!(
        case_ids,
        vec!["met", "below"],
        "expected one record per reported case, got {records:?}"
    );
    assert_eq!(
        records[1]["attributes"]["status"].as_str(),
        Some("PASSED"),
        "a case's record carries the status the service derived for it, got {:?}",
        records[1]
    );

    // "The number of case records written, across every attempt and revision."
    assert_eq!(
        completed.case_records_written,
        Some(2),
        "a completed run counts the case records it wrote, got {completed:?}"
    );
}

/// A run that has ended takes no more results, a stop ends an open run as DID_NOT_FINISH with
/// the detail it was given, and a deleted run's id resolves to nothing and cannot be reused.
#[tokio::test]
async fn an_ended_run_takes_no_more_results_and_a_deleted_run_id_is_not_reusable() {
    let omni = Omni::new();
    let group = log_group("endings");
    let (created, _) = omni
        .logs("CreateLogGroup", &json!({ "logGroupName": group }))
        .await;
    assert_eq!(created, 200, "expected the results log group to be created");
    let experiment_id = omni.experiment(&group).await;

    for (label, run_id, stop) in [
        ("a completed run", "ended-complete", false),
        ("a stopped run", "ended-stop", true),
    ] {
        omni.put(&put_input(
            &experiment_id,
            run_id,
            Some(run_info(1, true)),
            vec![case("met", "COMPLETED", Some(0.9), None)],
        ))
        .await
        .unwrap_or_else(|error| panic!("case {label:?}: expected the report to be accepted, got {error:?}"));
        let ended = if stop {
            let stopped = omni
                .stop(&experiment_id, run_id, Some("the release was pulled"))
                .await
                .unwrap_or_else(|error| panic!("case {label:?}: expected the stop to be accepted, got {error:?}"));
            assert_eq!(
                (stopped.status.as_str(), stopped.status_reason.as_deref(), stopped.status_detail.as_deref()),
                ("DID_NOT_FINISH", Some("STOPPED"), Some("the release was pulled")),
                "case {label:?}: a stopped run ends as DID_NOT_FINISH with the detail it was given, got {stopped:?}"
            );
            // "Stopping a run that is STOPPING or has ended returns its current state."
            let again = omni
                .stop(&experiment_id, run_id, Some("and again"))
                .await
                .unwrap_or_else(|error| panic!("case {label:?}: expected the second stop to be accepted, got {error:?}"));
            assert_eq!(
                again.status_detail.as_deref(),
                Some("the release was pulled"),
                "case {label:?}: a second stop reports what the first one left, got {again:?}"
            );
            stopped
        } else {
            omni.complete(&experiment_id, run_id)
                .await
                .unwrap_or_else(|error| panic!("case {label:?}: expected the completion to be accepted, got {error:?}"))
        };
        assert!(
            ended.completed_at.is_some(),
            "case {label:?}: a run that has ended reports when it did, got {ended:?}"
        );

        // A run that has ended "takes no more results".
        let refused = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                None,
                vec![case("late", "COMPLETED", Some(0.9), None)],
            ))
            .await;
        let error = expect_modelled_error(label, refused, 409, "ConflictException");
        assert!(
            format!("{error:?}").contains("RUN_TERMINAL"),
            "case {label:?}: expected the run-terminal refusal, got {error:?}"
        );

        // The run is released, and its id cannot be reused afterwards.
        omni.delete(&experiment_id, run_id)
            .await
            .unwrap_or_else(|error| panic!("case {label:?}: expected the delete to be accepted, got {error:?}"));
        let missing = omni.get(&experiment_id, run_id).await;
        let error = expect_modelled_error(label, missing, 404, "ResourceNotFoundException");
        assert!(
            format!("{error:?}").contains(&format!("Experiment run not found: {run_id}")),
            "case {label:?}: expected the miss to name the run, got {error:?}"
        );
        // "Deleting a run that does not exist or was already deleted succeeds."
        omni.delete(&experiment_id, run_id)
            .await
            .unwrap_or_else(|error| panic!("case {label:?}: expected the second delete to succeed, got {error:?}"));
        let reused = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                Some(run_info(1, true)),
                vec![case("met", "COMPLETED", Some(0.9), None)],
            ))
            .await;
        let error = expect_modelled_error(label, reused, 409, "ConflictException");
        assert!(
            format!("{error:?}").contains("RUN_ID_DELETED"),
            "case {label:?}: expected the deleted-id refusal, got {error:?}"
        );
    }
}

/// A retry carrying the `clientToken` of a report that was already applied is ANSWERED rather
/// than applied again, which is what `@idempotent` promises.
#[tokio::test]
async fn a_retried_report_is_answered_rather_than_applied_twice() {
    let omni = Omni::new();
    let group = log_group("idempotency");
    let experiment_id = omni.experiment(&group).await;
    let mut input = put_input(
        &experiment_id,
        "retried",
        Some(run_info(2, true)),
        vec![case("met", "COMPLETED", Some(0.9), None)],
    );
    input.client_token = Some("token-1".to_string());

    let first = omni.put(&input).await.expect("the first call is accepted");
    let retry = omni.put(&input).await.expect("the retry is answered");
    assert_eq!(
        (
            retry.run_created,
            retry
                .case_writes
                .iter()
                .map(|write| write.case_id.clone())
                .collect::<Vec<_>>()
        ),
        (
            first.run_created,
            first
                .case_writes
                .iter()
                .map(|write| write.case_id.clone())
                .collect::<Vec<_>>()
        ),
        "a retry answers what the call it repeats answered, got {retry:?}"
    );
    let run = omni
        .get(&experiment_id, "retried")
        .await
        .expect("the run reads back");
    let summary = run.summary.expect("a run reports its case summary");
    assert_eq!(
        summary.cases_reported,
        Some(1),
        "a retry reports no case twice, got {summary:?}"
    );
}

/// A run whose results could not be written to the experiment's results log group did NOT
/// finish: the run record IS the result of the run, so a completion that lands nowhere is
/// reported as such instead of as a success.
#[tokio::test]
async fn a_completion_whose_records_land_nowhere_did_not_finish() {
    let omni = Omni::new();
    // No `CreateLogGroup` for this one: the account holds no such group, and a service that
    // writes into a destination it was pointed at creates none.
    let experiment_id = omni.experiment(&log_group("absent")).await;
    omni.put(&put_input(
        &experiment_id,
        "orphan",
        Some(run_info(1, true)),
        vec![case("met", "COMPLETED", Some(0.9), None)],
    ))
    .await
    .expect("a well-formed report is accepted");

    let ended = omni
        .complete(&experiment_id, "orphan")
        .await
        .expect("the completion is answered");
    assert_eq!(
        (ended.status.as_str(), ended.status_reason.as_deref()),
        ("DID_NOT_FINISH", Some("RESULTS_WRITE_FAILED")),
        "a run whose results could not be written did not finish, got {ended:?}"
    );
}

/// The whole text a call made against a run that has ended is refused with, written out here
/// rather than read off the service so the suite pins the wording and not the constant.
const RUN_TERMINAL_MESSAGE: &str = "RUN_TERMINAL: the run has ended or is ending";

/// The whole text a delete of a run that has NOT ended is refused with — the sibling run-state
/// conflict of the one above, written out here for the same reason.
const RUN_ACTIVE_MESSAGE: &str =
    "RUN_ACTIVE: the run is RUNNING or STOPPING. Stop or complete it first, then delete it";

/// The message one of `PutExperimentRunResults`' modelled refusals states.
fn put_message(case: &str, error: &PutExperimentRunResultsError) -> String {
    match error {
        Scaffolded::Modeled(PutExperimentRunResultsErrorModeled::ValidationException(refusal)) => {
            refusal.message.clone()
        }
        Scaffolded::Modeled(PutExperimentRunResultsErrorModeled::ConflictException(refusal)) => {
            refusal.message.clone()
        }
        other => panic!("case {case:?}: expected a modelled refusal stating a message, got {other:?}"),
    }
}

/// The message `CompleteExperimentRun`'s modelled conflict states.
fn complete_message(case: &str, error: &CompleteExperimentRunError) -> String {
    match error {
        Scaffolded::Modeled(CompleteExperimentRunErrorModeled::ConflictException(refusal)) => {
            refusal.message.clone()
        }
        other => panic!("case {case:?}: expected the modelled conflict, got {other:?}"),
    }
}

/// The message `DeleteExperimentRun`'s modelled conflict states.
fn delete_message(case: &str, error: &DeleteExperimentRunError) -> String {
    match error {
        Scaffolded::Modeled(DeleteExperimentRunErrorModeled::ConflictException(refusal)) => {
            refusal.message.clone()
        }
        other => panic!("case {case:?}: expected the modelled conflict, got {other:?}"),
    }
}

/// The message `GetExperimentRun`'s modelled miss states.
fn get_message(case: &str, error: &GetExperimentRunError) -> String {
    match error {
        Scaffolded::Modeled(GetExperimentRunErrorModeled::ResourceNotFoundException(miss)) => {
            miss.message.clone()
        }
        other => panic!("case {case:?}: expected the modelled miss, got {other:?}"),
    }
}

/// One case criterion requiring `evaluator_id` to score at least 0.5.
fn criterion(evaluator_id: &str) -> CaseCriterion {
    CaseCriterion::Evaluator(EvaluatorCriterion {
        evaluator_id: evaluator_id.to_string(),
        threshold: RuleThreshold::minScore(0.5),
    })
}

/// One run-level gate on the average score of `evaluator_id` — the one `RunMetric` member that
/// names an evaluator, the rest measuring the run as a whole.
fn average_gate(evaluator_id: &str) -> RunGate {
    RunGate {
        metric: RunMetric::evaluatorAverage(EvaluatorRef {
            evaluator_id: evaluator_id.to_string(),
        }),
        bound: Some(GateBound::Min(0.5)),
    }
}

/// The definition of a reported run whose rule is `case_criteria` and `gates`, otherwise the
/// same run every row of this suite reports.
fn run_info_ruled(
    case_count: i32,
    case_criteria: Vec<CaseCriterion>,
    gates: Vec<RunGate>,
) -> ReportedRunInfo {
    ReportedRunInfo {
        rule: Some(ExperimentRule {
            source: "INLINE".to_string(),
            name: Some("answers must help".to_string()),
            case_criteria: Some(case_criteria),
            gates,
            content_hash: None,
        }),
        ..run_info(case_count, false)
    }
}

/// A rule may name only the evaluators the run is scored with: a rule naming any other is
/// refused with the modelled `ValidationException`, naming the member that named it and the id
/// it named, and the run that call would have created is never created.
///
/// The rows differ along WHERE in the rule the evaluator is named — a case criterion, a later
/// case criterion, a run-level gate on an evaluator's average — because every place the rule
/// names one is checked against the same declared set, and along the index the refusal reports,
/// which is the position in the request.
#[tokio::test]
async fn a_rule_may_name_only_the_evaluators_the_run_declares() {
    let omni = Omni::new();
    let experiment_id = omni.experiment(&log_group("rule-evaluators")).await;

    let refused = [
        (
            "the first case criterion",
            "rule-first-criterion",
            run_info_ruled(2, vec![criterion("tone")], Vec::new()),
            "RULE_EVALUATOR_UNKNOWN: run.rule.caseCriteria[0].evaluator names evaluator 'tone', \
             which is not one of the run's evaluators",
        ),
        (
            "a later case criterion, after one naming a declared evaluator",
            "rule-second-criterion",
            run_info_ruled(
                2,
                vec![criterion(EVALUATOR), criterion("brevity.v2")],
                Vec::new(),
            ),
            "RULE_EVALUATOR_UNKNOWN: run.rule.caseCriteria[1].evaluator names evaluator \
             'brevity.v2', which is not one of the run's evaluators",
        ),
        (
            "a run-level gate on an undeclared evaluator's average",
            "rule-gate",
            run_info_ruled(2, vec![criterion(EVALUATOR)], vec![average_gate("tone")]),
            "RULE_EVALUATOR_UNKNOWN: run.rule.gates[0].metric.evaluatorAverage names evaluator \
             'tone', which is not one of the run's evaluators",
        ),
    ];
    for (label, run_id, info, expected) in refused {
        let result = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                Some(info),
                vec![case("met", "COMPLETED", Some(0.9), None)],
            ))
            .await;
        let error = expect_modelled_error(label, result, 400, "ValidationException");
        let message = put_message(label, &error);
        assert_eq!(
            message, expected,
            "case {label:?}: expected {expected:?}, got {message:?}"
        );

        // "nothing is written": the run the refused call would have created does not exist.
        let missing = omni.get(&experiment_id, run_id).await;
        let miss = expect_modelled_error(label, missing, 404, "ResourceNotFoundException");
        let message = get_message(label, &miss);
        let expected_miss = format!("Experiment run not found: {run_id}");
        assert_eq!(
            message, expected_miss,
            "case {label:?}: expected {expected_miss:?}, got {message:?}"
        );
    }

    // A rule naming the run's own evaluator in BOTH places is the rule of the run it creates.
    let accepted = omni
        .put(&put_input(
            &experiment_id,
            "rule-declared",
            Some(run_info_ruled(
                2,
                vec![criterion(EVALUATOR)],
                vec![average_gate(EVALUATOR)],
            )),
            vec![case("met", "COMPLETED", Some(0.9), None)],
        ))
        .await
        .expect("a rule naming only the run's evaluators is accepted");
    assert!(
        accepted.run_created,
        "a rule naming only the run's evaluators creates the run, got {accepted:?}"
    );
    let run = omni
        .get(&experiment_id, "rule-declared")
        .await
        .expect("the run reads back");
    assert_eq!(
        (run.run_id.as_str(), run.status.as_str()),
        ("rule-declared", "RUNNING"),
        "the created run reads back as the open run it is, got {run:?}"
    );
}

/// A call made against a run that has ended is refused with the modelled `ConflictException`
/// stating the whole terminal-run text, whichever operation made it and however the run ended.
///
/// The rows differ along how the run reached its terminal status — completed, or stopped — and
/// the calls differ along which operation is refused: a further report, and a completion of a
/// run that ended without finishing. A completion of a run that already COMPLETED is the
/// `@idempotent` repeat instead, so it is checked as such.
#[tokio::test]
async fn a_call_against_a_run_that_has_ended_states_the_terminal_conflict() {
    let omni = Omni::new();
    let group = log_group("terminal");
    let (created, payload) = omni
        .logs("CreateLogGroup", &json!({ "logGroupName": group }))
        .await;
    assert_eq!(
        created, 200,
        "expected the results log group to be created, got {created} with {payload}"
    );
    let experiment_id = omni.experiment(&group).await;

    for (label, run_id, stopped) in [
        ("a run that was completed", "terminal-complete", false),
        ("a run that was stopped", "terminal-stop", true),
    ] {
        omni.put(&put_input(
            &experiment_id,
            run_id,
            Some(run_info(2, true)),
            vec![case("met", "COMPLETED", Some(0.9), None)],
        ))
        .await
        .unwrap_or_else(|error| {
            panic!("case {label:?}: expected the report to be accepted, got {error:?}")
        });
        // A run that has NOT ended refuses the delete instead, with the sibling conflict: both
        // refusals state the run's state and what the caller has to do about it.
        let early = omni.delete(&experiment_id, run_id).await;
        let error = expect_modelled_error(label, early, 409, "ConflictException");
        let message = delete_message(label, &error);
        assert_eq!(
            message, RUN_ACTIVE_MESSAGE,
            "case {label:?}: expected {RUN_ACTIVE_MESSAGE:?}, got {message:?}"
        );
        let ended = if stopped {
            omni.stop(&experiment_id, run_id, Some("the release was pulled"))
                .await
                .unwrap_or_else(|error| {
                    panic!("case {label:?}: expected the stop to be accepted, got {error:?}")
                })
        } else {
            omni.complete(&experiment_id, run_id)
                .await
                .unwrap_or_else(|error| {
                    panic!("case {label:?}: expected the completion to be accepted, got {error:?}")
                })
        };
        assert!(
            matches!(ended.status.as_str(), "COMPLETED" | "DID_NOT_FINISH"),
            "case {label:?}: expected the run to have ended, got {ended:?}"
        );

        let late = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                None,
                vec![case("late", "COMPLETED", Some(0.9), None)],
            ))
            .await;
        let error = expect_modelled_error(label, late, 409, "ConflictException");
        let message = put_message(label, &error);
        assert_eq!(
            message, RUN_TERMINAL_MESSAGE,
            "case {label:?}: expected {RUN_TERMINAL_MESSAGE:?}, got {message:?}"
        );

        let again = omni.complete(&experiment_id, run_id).await;
        if stopped {
            let error = expect_modelled_error(label, again, 409, "ConflictException");
            let message = complete_message(label, &error);
            assert_eq!(
                message, RUN_TERMINAL_MESSAGE,
                "case {label:?}: expected {RUN_TERMINAL_MESSAGE:?}, got {message:?}"
            );
        } else {
            let repeated = again.unwrap_or_else(|error| {
                panic!("case {label:?}: expected the idempotent repeat, got {error:?}")
            });
            assert_eq!(
                repeated.status, "COMPLETED",
                "case {label:?}: completing a completed run answers the state it reached, got \
                 {repeated:?}"
            );
        }
    }
}

/// The case `reported` with one turn per entry of `traced`, in that order, each carrying a
/// trace id only where the entry is `true`.
fn turns_traced(reported: ExperimentCaseResult, traced: &[bool]) -> ExperimentCaseResult {
    let case_id = reported.case_id.clone();
    ExperimentCaseResult {
        turns: Some(
            traced
                .iter()
                .enumerate()
                .map(|(turn, traced)| CaseTurn {
                    trace_id: traced.then(|| trace_id(&case_id)),
                    input: Some(format!("ask {case_id} turn {turn}")),
                    output: Some(format!("answer {case_id} turn {turn}")),
                    truncated: None,
                })
                .collect(),
        ),
        ..reported
    }
}

/// Every turn of a case reported as COMPLETED carries a trace id, and a case that did not
/// complete may only END in untraced turns: a batch breaking that is refused with the modelled
/// `ValidationException` naming the item and the turn, and nothing of it is written.
///
/// The rows differ along the execution status of the offending case, how many turns it reports,
/// WHERE the untraced turns sit in them, and which item of the batch carries them — which is
/// what the refusal's two variables are read from.
#[tokio::test]
async fn a_turn_carries_a_trace_id_unless_it_is_a_trailing_turn_of_an_unfinished_case() {
    let omni = Omni::new();
    let experiment_id = omni.experiment(&log_group("turn-traces")).await;

    for (label, run_id, results, expected) in [
        (
            "a completed case whose only turn is untraced",
            "trace-first-case",
            vec![turns_traced(
                case("met", "COMPLETED", Some(0.9), None),
                &[false],
            )],
            Some((0_usize, 0_usize)),
        ),
        (
            "a later completed case whose second turn is untraced",
            "trace-second-case",
            vec![
                case("met", "COMPLETED", Some(0.9), None),
                turns_traced(
                    case("partly-traced", "COMPLETED", Some(0.8), None),
                    &[true, false, true],
                ),
            ],
            Some((1, 1)),
        ),
        (
            "a case the target errored on with an untraced turn before a traced one",
            "trace-middle-turn",
            vec![turns_traced(
                case("errored", "TARGET_ERROR", None, Some("TARGET_INVOKE_ERROR")),
                &[false, true],
            )],
            Some((0, 0)),
        ),
        (
            "a case that timed out ending in untraced turns",
            "trace-trailing-turns",
            vec![turns_traced(
                case("slow", "TIMED_OUT", None, Some("TARGET_INVOKE_ERROR")),
                &[true, false, false],
            )],
            None,
        ),
        (
            "a case that was never run, which reports no turn at all",
            "trace-no-turns",
            vec![case("skipped", "NOT_RUN", None, None)],
            None,
        ),
    ] {
        let result = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                Some(run_info(2, false)),
                results,
            ))
            .await;
        match expected {
            Some((item, turn)) => {
                let error = expect_modelled_error(label, result, 400, "ValidationException");
                let message = put_message(label, &error);
                let expected = omni::state::trace_id_required_message(item, turn);
                assert_eq!(
                    message, expected,
                    "case {label:?}: expected {expected:?}, got {message:?}"
                );

                // "nothing is written": the run the refused call would have created does not
                // exist, so a reader of it is answered the modelled miss.
                let missing = omni.get(&experiment_id, run_id).await;
                let miss = expect_modelled_error(label, missing, 404, "ResourceNotFoundException");
                let reported = get_message(label, &miss);
                let expected_miss = format!("Experiment run not found: {run_id}");
                assert_eq!(
                    reported, expected_miss,
                    "case {label:?}: expected {expected_miss:?}, got {reported:?}"
                );
            }
            None => {
                let accepted = result.unwrap_or_else(|error| {
                    panic!("case {label:?}: expected the report to be accepted, got {error:?}")
                });
                assert!(
                    accepted.run_created,
                    "case {label:?}: the accepted report creates the run, got {accepted:?}"
                );
                let run = omni
                    .get(&experiment_id, run_id)
                    .await
                    .unwrap_or_else(|error| {
                        panic!("case {label:?}: expected the run to read back, got {error:?}")
                    });
                assert_eq!(
                    run.run_id, run_id,
                    "case {label:?}: the created run reads back, got {run:?}"
                );
            }
        }
    }
}

/// The whole text a report made under the id of a run that was DELETED is refused with, written
/// out here rather than read off the service so the suite pins the wording and not the constant.
const RUN_ID_DELETED_MESSAGE: &str =
    "RUN_ID_DELETED: a deleted run had this run id, and run ids are never reused. Use a new runId";

/// The whole text the call that would CREATE a run, carrying no `run` block, is refused with —
/// written out here for the same reason.
const RUN_INFO_REQUIRED_MESSAGE: &str =
    "RUN_INFO_REQUIRED: run is required on the PutExperimentRunResults call that creates the run";

/// A `runId` of `length` characters the `ExperimentRunId` pattern `^[a-zA-Z0-9_.-]+$` admits,
/// built from `leaf` and padded with a character of that pattern's own set.
fn run_id_of(leaf: &str, length: usize) -> String {
    let mut id: String = leaf.chars().take(length).collect();
    while id.len() < length {
        id.push('a');
    }
    id
}

/// A report under the id of a run that was deleted is refused with the modelled
/// `ConflictException` stating the WHOLE deleted-id text, which is fixed for the error class:
/// every such refusal reads the same way, whatever the request carried.
///
/// The rows differ along what the rule generalises over — the form and length of the runId
/// (the shortest the model admits, the longest, and one using every character class of its
/// pattern), how the run reached its terminal status before it was deleted, whether the
/// refused call repeats the `run` block or omits it, and how many cases the batch carries.
#[tokio::test]
async fn a_report_under_a_deleted_runs_id_states_the_whole_deleted_id_conflict() {
    let omni = Omni::new();
    let group = log_group("deleted-ids");
    let (created, payload) = omni
        .logs("CreateLogGroup", &json!({ "logGroupName": group }))
        .await;
    assert_eq!(
        created, 200,
        "expected the results log group to be created, got {created} with {payload}"
    );
    let experiment_id = omni.experiment(&group).await;

    // `ExperimentRunId` is @length 1..128 @pattern ^[a-zA-Z0-9_.-]+$
    // (smithy_query operation=PutExperimentRunResults, input member runId).
    let rows: Vec<(&str, String, bool, bool, usize)> = vec![
        ("the shortest runId the model admits", run_id_of("d", 1), false, true, 1),
        ("the longest runId the model admits", run_id_of("deleted-", 128), true, false, 2),
        (
            "a runId using every character class of its pattern",
            "Deleted_run.9-X".to_string(),
            false,
            false,
            3,
        ),
    ];
    for (label, run_id, stopped, repeats_run_block, batch) in rows {
        let run_id = run_id.as_str();
        omni.put(&put_input(
            &experiment_id,
            run_id,
            Some(run_info(3, true)),
            vec![case("met", "COMPLETED", Some(0.9), None)],
        ))
        .await
        .unwrap_or_else(|error| {
            panic!("case {label:?}: expected the report to be accepted, got {error:?}")
        });
        if stopped {
            omni.stop(&experiment_id, run_id, Some("the release was pulled"))
                .await
                .unwrap_or_else(|error| {
                    panic!("case {label:?}: expected the stop to be accepted, got {error:?}")
                });
        } else {
            omni.complete(&experiment_id, run_id)
                .await
                .unwrap_or_else(|error| {
                    panic!("case {label:?}: expected the completion to be accepted, got {error:?}")
                });
        }
        omni.delete(&experiment_id, run_id)
            .await
            .unwrap_or_else(|error| {
                panic!("case {label:?}: expected the delete to be accepted, got {error:?}")
            });

        let results: Vec<ExperimentCaseResult> = (0..batch)
            .map(|index| case(&format!("again-{index}"), "COMPLETED", Some(0.9), None))
            .collect();
        let reused = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                repeats_run_block.then(|| run_info(3, true)),
                results,
            ))
            .await;
        let error = expect_modelled_error(label, reused, 409, "ConflictException");
        let message = put_message(label, &error);
        assert_eq!(
            message, RUN_ID_DELETED_MESSAGE,
            "case {label:?}: expected {RUN_ID_DELETED_MESSAGE:?}, got {message:?}"
        );

        // The refusal writes nothing: the id still resolves to no run.
        let missing = omni.get(&experiment_id, run_id).await;
        let miss = expect_modelled_error(label, missing, 404, "ResourceNotFoundException");
        let reported = get_message(label, &miss);
        let expected_miss = format!("Experiment run not found: {run_id}");
        assert_eq!(
            reported, expected_miss,
            "case {label:?}: expected {expected_miss:?}, got {reported:?}"
        );
    }
}

/// The call that would CREATE a run and carries no `run` block is refused with the modelled
/// `ValidationException` stating the WHOLE run-required text — fixed for the error class, and
/// naming the input member and the operation whose creating call needs it — while a later call
/// into a run that exists may omit the same member.
///
/// The rows differ along what the rule generalises over — the form and length of the runId,
/// how many cases the omitting call carries, and whether the experiment already holds another
/// run — none of which the refusal reads anything from.
#[tokio::test]
async fn a_creating_report_without_the_run_member_states_the_whole_run_required_refusal() {
    let omni = Omni::new();
    let group = log_group("run-required");
    let experiment_id = omni.experiment(&group).await;

    // A run of this experiment that DOES exist, so the refusal below is about the call, not
    // about an empty experiment.
    omni.put(&put_input(
        &experiment_id,
        "already-held",
        Some(run_info(3, true)),
        vec![case("met", "COMPLETED", Some(0.9), None)],
    ))
    .await
    .expect("the experiment's first run is created");

    let rows: Vec<(&str, String, usize)> = vec![
        ("the shortest runId the model admits", run_id_of("n", 1), 1),
        ("the longest runId the model admits", run_id_of("new-run-", 128), 2),
        (
            "a runId using every character class of its pattern",
            "New_run.9-X".to_string(),
            3,
        ),
    ];
    for (label, run_id, batch) in rows {
        let run_id = run_id.as_str();
        let results: Vec<ExperimentCaseResult> = (0..batch)
            .map(|index| case(&format!("case-{index}"), "COMPLETED", Some(0.9), None))
            .collect();
        let refused = omni
            .put(&put_input(&experiment_id, run_id, None, results.clone()))
            .await;
        let error = expect_modelled_error(label, refused, 400, "ValidationException");
        let message = put_message(label, &error);
        assert_eq!(
            message, RUN_INFO_REQUIRED_MESSAGE,
            "case {label:?}: expected {RUN_INFO_REQUIRED_MESSAGE:?}, got {message:?}"
        );

        // "nothing is written": the run that call would have created does not exist.
        let missing = omni.get(&experiment_id, run_id).await;
        let miss = expect_modelled_error(label, missing, 404, "ResourceNotFoundException");
        let reported = get_message(label, &miss);
        let expected_miss = format!("Experiment run not found: {run_id}");
        assert_eq!(
            reported, expected_miss,
            "case {label:?}: expected {expected_miss:?}, got {reported:?}"
        );

        // "Required on the call that creates the run; optional afterwards": the same batch,
        // carrying the run block, creates the run, and a later call may omit the member.
        let accepted = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                Some(run_info(3, true)),
                results,
            ))
            .await
            .unwrap_or_else(|error| {
                panic!("case {label:?}: expected the creating report to be accepted, got {error:?}")
            });
        assert!(
            accepted.run_created,
            "case {label:?}: the report carrying the run block creates the run, got {accepted:?}"
        );
        let later = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                None,
                vec![case("later", "COMPLETED", Some(0.9), None)],
            ))
            .await
            .unwrap_or_else(|error| {
                panic!("case {label:?}: expected the later report to be accepted, got {error:?}")
            });
        assert!(
            !later.run_created,
            "case {label:?}: a later report into the run creates nothing, got {later:?}"
        );
    }
}

/// A case that RAN is reported as NOT_SCORED only where scoring failed for it — an evaluator
/// that answered with an error, or a case criterion of the run's rule with no result to judge
/// it against; a case the run has no criterion to judge is COMPLETED, whether or not an
/// evaluator scored it.
///
/// The rows differ along what the producer reported for the case — a score meeting the rule's
/// criterion, a score below it, no evaluator result at all, and a scorer that errored — and
/// along whether the run holds a rule to judge it by, which is what decides whether a case with
/// nothing to judge it is COMPLETED or could not be scored.
#[tokio::test]
async fn a_case_that_ran_is_not_scored_only_where_scoring_failed() {
    let omni = Omni::new();
    let experiment_id = omni.experiment(&log_group("not-scored")).await;

    for (label, run_id, ruled, reported, expected) in [
        (
            "a scored case on a run with no rule",
            "unruled-scored",
            false,
            case("scored", "COMPLETED", Some(0.9), None),
            "COMPLETED",
        ),
        (
            "a case no evaluator answered for, on a run with no rule",
            "unruled-unscored",
            false,
            case("unscored", "COMPLETED", None, None),
            "COMPLETED",
        ),
        (
            "a case whose scorer errored, on a run with no rule",
            "unruled-errored",
            false,
            case("errored", "COMPLETED", None, Some("SCORING_ERROR")),
            "NOT_SCORED",
        ),
        (
            "a score meeting the rule's criterion",
            "ruled-met",
            true,
            case("met", "COMPLETED", Some(0.9), None),
            "PASSED",
        ),
        (
            "a score below the rule's criterion",
            "ruled-below",
            true,
            case("below", "COMPLETED", Some(0.1), None),
            "FAILED",
        ),
        (
            "a case the rule's criterion has no result to judge",
            "ruled-unscored",
            true,
            case("unscored", "COMPLETED", None, None),
            "NOT_SCORED",
        ),
        (
            "a case whose scorer errored under a rule",
            "ruled-errored",
            true,
            case("errored", "COMPLETED", None, Some("SCORING_ERROR")),
            "NOT_SCORED",
        ),
    ] {
        let case_id = reported.case_id.clone();
        let written = omni
            .put(&put_input(
                &experiment_id,
                run_id,
                Some(run_info(1, ruled)),
                vec![reported],
            ))
            .await
            .unwrap_or_else(|error| {
                panic!("case {label:?}: expected the report to be accepted, got {error:?}")
            });
        let write = written
            .case_writes
            .first()
            .unwrap_or_else(|| panic!("case {label:?}: expected one caseWrites entry"));
        assert_eq!(
            (write.case_id.as_str(), write.status.as_str()),
            (case_id.as_str(), expected),
            "case {label:?}: expected {expected:?}, got {write:?}"
        );

        // The status the write answered is the status the run HOLDS for that case, which is
        // what every later read of the run counts.
        let run = omni
            .get(&experiment_id, run_id)
            .await
            .unwrap_or_else(|error| panic!("case {label:?}: the run reads back, got {error:?}"));
        let summary = run
            .summary
            .unwrap_or_else(|| panic!("case {label:?}: a run reports its case summary"));
        let counted = match expected {
            "PASSED" => summary.passed,
            "FAILED" => summary.failed,
            "COMPLETED" => summary.completed,
            _ => summary.not_scored,
        };
        assert_eq!(
            counted,
            Some(1),
            "case {label:?}: expected the case counted under {expected:?}, got {summary:?}"
        );
    }
}

/// A declared dataset case the producer never reported counts as NOT RUN whatever status the
/// run carries, and `casesDone` counts only the cases that reached an outcome of their own —
/// those counted under passed, failed and completed.
///
/// The rows differ along the mix of outcomes the reported cases carry, along how many of the
/// declared cases were reported at all, and along where the run ends up: still open, stopped
/// without finishing, or completed.
#[tokio::test]
async fn unreported_cases_count_as_not_run_and_only_finished_cases_are_done() {
    let omni = Omni::new();
    let group = log_group("accounting");
    let (created, payload) = omni
        .logs("CreateLogGroup", &json!({ "logGroupName": group }))
        .await;
    assert_eq!(
        created, 200,
        "expected the results log group to be created, got {created} with {payload}"
    );
    let experiment_id = omni.experiment(&group).await;

    // Four of five declared cases reported, one case per outcome the rule and the execution
    // status can produce.
    omni.put(&put_input(
        &experiment_id,
        "accounting-open",
        Some(run_info(5, true)),
        vec![
            case("met", "COMPLETED", Some(0.9), None),
            case("below", "COMPLETED", Some(0.1), None),
            case("errored", "TARGET_ERROR", None, None),
            case("slow", "TIMED_OUT", None, None),
        ],
    ))
    .await
    .expect("a well-formed report is accepted");

    /// The counters this rule is about, in the order they are asserted.
    type Counters = (
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<f64>,
    );
    let counters = |summary: &omni::ops::types::ExperimentCaseSummary| -> Counters {
        (
            summary.cases_total,
            summary.cases_reported,
            summary.cases_done,
            summary.not_run,
            summary.not_scored_rate,
        )
    };

    let open = omni
        .get(&experiment_id, "accounting-open")
        .await
        .expect("the open run reads back")
        .summary
        .expect("a run reports its case summary");
    assert_eq!(
        counters(&open),
        (Some(5), Some(4), Some(2), Some(1), Some(0.0)),
        "an open run counts its unreported case as not run and its two judged cases as done, \
         got {open:?}"
    );

    // A stop ends the run without finishing it: the cases it never heard about are still cases
    // that were never run, and the rates are read off the cases that are done.
    let stopped = omni
        .stop(&experiment_id, "accounting-open", Some("enough"))
        .await
        .expect("an open run is stopped")
        .summary
        .expect("a stopped run reports its case summary");
    assert_eq!(
        counters(&stopped),
        (Some(5), Some(4), Some(2), Some(1), Some(0.0)),
        "a stopped run keeps the accounting of the cases it heard about, got {stopped:?}"
    );

    // A run with NO rule, two of three declared cases reported: one scored and one whose
    // scorer errored, so exactly one of them reached an outcome of its own.
    omni.put(&put_input(
        &experiment_id,
        "accounting-completed",
        Some(run_info(3, false)),
        vec![
            case("scored", "COMPLETED", Some(0.4), None),
            case("errored", "COMPLETED", None, Some("SCORING_ERROR")),
        ],
    ))
    .await
    .expect("a well-formed report is accepted");
    let completed = omni
        .complete(&experiment_id, "accounting-completed")
        .await
        .expect("an open run is completed")
        .summary
        .expect("a completed run reports its case summary");
    assert_eq!(
        counters(&completed),
        (Some(3), Some(2), Some(1), Some(1), Some(1.0 / 3.0)),
        "a completed run counts its unreported case as not run and rates it against its whole \
         dataset, got {completed:?}"
    );
    assert_eq!(
        (
            completed.completed,
            completed.not_scored,
            completed.pass_rate
        ),
        (Some(1), Some(1), None),
        "a run with no rule reports no pass rate and counts the case nothing could score under \
         notScored, got {completed:?}"
    );
}

/// "The number of case records written, across every attempt and revision": every result an
/// accepted report carries is one more record the run has written, whether it is the first
/// report of that case or a revision of one the run already holds — and a retry answered from
/// the producer's `clientToken` reports nothing, so it writes nothing.
#[tokio::test]
async fn a_run_counts_every_case_record_it_accepts() {
    let omni = Omni::new();
    let group = log_group("records-written");
    let (created, _) = omni
        .logs("CreateLogGroup", &json!({ "logGroupName": group }))
        .await;
    assert_eq!(created, 200, "expected the results log group to be created");
    let experiment_id = omni.experiment(&group).await;

    let written = |run: &ExperimentRunDetails| -> (Option<i32>, Option<i32>) {
        (
            run.case_records_written,
            run.summary.as_ref().and_then(|summary| summary.cases_reported),
        )
    };

    // The creating call's two results are two records.
    omni.put(&put_input(
        &experiment_id,
        "records",
        Some(run_info(4, true)),
        vec![
            case("met", "COMPLETED", Some(0.9), None),
            case("below", "COMPLETED", Some(0.1), None),
        ],
    ))
    .await
    .expect("a well-formed report is accepted");
    let after_create = omni
        .get(&experiment_id, "records")
        .await
        .expect("the run reads back");
    assert_eq!(
        written(&after_create),
        (Some(2), Some(2)),
        "the creating report's records are counted, got {after_create:?}"
    );

    // A later report of a further case is one more record, and a REVISION of a case the run
    // already holds is one more record of the same case.
    omni.put(&put_input(
        &experiment_id,
        "records",
        None,
        vec![case("third", "COMPLETED", Some(0.7), None)],
    ))
    .await
    .expect("a later report is accepted");
    omni.put(&put_input(
        &experiment_id,
        "records",
        None,
        vec![case("met", "COMPLETED", Some(0.6), None)],
    ))
    .await
    .expect("a revision of a reported case is accepted");
    let after_revision = omni
        .get(&experiment_id, "records")
        .await
        .expect("the run reads back");
    assert_eq!(
        written(&after_revision),
        (Some(4), Some(3)),
        "a revision is a further record of a case the run already holds, got {after_revision:?}"
    );

    // A retry carrying the clientToken of a report that was already applied reports nothing
    // new, so it writes no further record.
    let mut retried = put_input(
        &experiment_id,
        "records",
        None,
        vec![case("fourth", "COMPLETED", Some(0.8), None)],
    );
    retried.client_token = Some("records-token".to_string());
    omni.put(&retried).await.expect("the report is accepted");
    omni.put(&retried).await.expect("the retry is answered");
    let after_retry = omni
        .get(&experiment_id, "records")
        .await
        .expect("the run reads back");
    assert_eq!(
        written(&after_retry),
        (Some(5), Some(4)),
        "a retry of an applied report writes no further record, got {after_retry:?}"
    );

    // Ending the run writes the run's records to its log stream; the counter is of the case
    // records the producer reported, so completing the run does not count them again.
    let completed = omni
        .complete(&experiment_id, "records")
        .await
        .expect("an open run is completed");
    assert_eq!(
        completed.case_records_written,
        Some(5),
        "completing the run does not count its case records a second time, got {completed:?}"
    );
}

/// What a READ of a run reports for the two counters a producer's accounting depends on:
/// `caseRecordsWritten` is "the number of case records written, across every attempt and
/// revision", so it is the number of results the run has accepted, and `summary.notRun` is
/// "the number of cases with status NOT_RUN, including cases that were never reported", so it
/// is the cases the run holds with that status plus every case its dataset declared that no
/// report ever named.
///
/// The rows differ along how many cases the dataset declares against how many were reported —
/// more, exactly as many, fewer, and a dataset declaring no count at all
/// (`ExperimentRunDataset$caseCount` is optional for a reported run) — along whether a reported
/// case carries the NOT_RUN outcome itself, and along how many calls the records arrive in.
#[tokio::test]
async fn a_read_of_a_run_reports_the_records_it_wrote_and_the_cases_that_never_ran() {
    let omni = Omni::new();
    let experiment_id = omni.experiment(&log_group("run-counters")).await;

    /// The counters a row expects, in the order they are asserted: records written, not run,
    /// cases total and cases reported.
    type Counters = (i32, i32, i32, i32);

    for (label, run_id, declared, batches, expected) in [
        (
            "a dataset declaring more cases than were reported",
            "counters-partial",
            Some(3),
            vec![vec![case("met", "COMPLETED", Some(0.9), None)]],
            (1, 2, 3, 1) as Counters,
        ),
        (
            "a case reported as NOT_RUN beside cases that were never reported",
            "counters-skipped",
            Some(4),
            vec![vec![
                case("met", "COMPLETED", Some(0.9), None),
                case("skipped", "NOT_RUN", None, None),
            ]],
            (2, 3, 4, 2),
        ),
        (
            "every declared case reported, over two calls",
            "counters-whole",
            Some(2),
            vec![
                vec![case("met", "COMPLETED", Some(0.9), None)],
                vec![case("below", "COMPLETED", Some(0.1), None)],
            ],
            (2, 0, 2, 2),
        ),
        (
            "a revision of a case the run already holds",
            "counters-revised",
            Some(2),
            vec![
                vec![case("met", "COMPLETED", Some(0.9), None)],
                vec![case("below", "COMPLETED", Some(0.1), None)],
                vec![case("met", "COMPLETED", Some(0.4), None)],
            ],
            (3, 0, 2, 2),
        ),
        (
            "a dataset declaring fewer cases than were reported",
            "counters-overrun",
            Some(1),
            vec![vec![
                case("met", "COMPLETED", Some(0.9), None),
                case("below", "COMPLETED", Some(0.1), None),
                case("third", "COMPLETED", Some(0.7), None),
            ]],
            (3, 0, 3, 3),
        ),
        (
            "a dataset declaring no case count",
            "counters-undeclared",
            None,
            vec![vec![
                case("met", "COMPLETED", Some(0.9), None),
                case("skipped", "NOT_RUN", None, None),
            ]],
            (2, 1, 2, 2),
        ),
    ] {
        let mut creating = Some({
            let mut info = run_info(declared.unwrap_or(1), true);
            info.dataset.case_count = declared;
            info
        });
        for results in batches {
            omni.put(&put_input(&experiment_id, run_id, creating.take(), results))
                .await
                .unwrap_or_else(|error| {
                    panic!("case {label:?}: expected the report to be accepted, got {error:?}")
                });
        }

        let run = omni
            .get(&experiment_id, run_id)
            .await
            .unwrap_or_else(|error| panic!("case {label:?}: the run reads back, got {error:?}"));
        let summary = run
            .summary
            .clone()
            .unwrap_or_else(|| panic!("case {label:?}: a run reports its case summary"));
        assert_eq!(
            (
                run.case_records_written,
                summary.not_run,
                summary.cases_total,
                summary.cases_reported
            ),
            (
                Some(expected.0),
                Some(expected.1),
                Some(expected.2),
                Some(expected.3)
            ),
            "case {label:?}: expected {expected:?} records written, not run, total and \
             reported, got {run:?}"
        );
    }
}

/// `EvaluatorMetric$average` is the mean of the scores the evaluator reported for the run, so
/// it is the figure a client averaging the same scores arrives at rather than the error that
/// adding them one after another leaves in the last place.
///
/// The rows differ along the scores the evaluator reported — how many there are, and whether
/// their decimal sum is exact in binary — including sets whose naive accumulation reports a
/// value one place above the mean (0.6000000000000001 for a mean of 0.6), and one whose mean
/// is not a terminating decimal at all.
#[tokio::test]
async fn an_evaluators_average_is_the_mean_of_the_scores_it_reported() {
    let omni = Omni::new();
    let experiment_id = omni.experiment(&log_group("averages")).await;

    for (label, run_id, scores, expected) in [
        ("one score", "mean-one", vec![0.7], 0.7),
        ("two scores whose sum is not exact in binary", "mean-two", vec![0.4, 0.8], 0.6),
        ("two tenths", "mean-tenths", vec![0.1, 0.2], 0.15),
        ("three tenths", "mean-three-tenths", vec![0.1, 0.2, 0.3], 0.2),
        (
            "three scores whose mean does not terminate",
            "mean-thirds",
            vec![3.0, 3.0, 4.0],
            10.0 / 3.0,
        ),
    ] {
        let results: Vec<ExperimentCaseResult> = scores
            .iter()
            .enumerate()
            .map(|(index, score)| {
                case(&format!("case-{index}"), "COMPLETED", Some(*score), None)
            })
            .collect();
        let declared = i32::try_from(results.len()).expect("a small case count");
        omni.put(&put_input(
            &experiment_id,
            run_id,
            Some(run_info(declared, false)),
            results,
        ))
        .await
        .unwrap_or_else(|error| {
            panic!("case {label:?}: expected the report to be accepted, got {error:?}")
        });
        let run = omni
            .get(&experiment_id, run_id)
            .await
            .unwrap_or_else(|error| panic!("case {label:?}: the run reads back, got {error:?}"));
        let metrics = run
            .metrics
            .unwrap_or_else(|| panic!("case {label:?}: a run reports its evaluator metrics"));
        let average = metrics
            .first()
            .and_then(|metric| metric.average)
            .unwrap_or_else(|| panic!("case {label:?}: the evaluator reports an average"));
        assert_eq!(
            average, expected,
            "case {label:?}: expected the mean of {scores:?} to be {expected:?}, got {average:?}"
        );
    }
}

/// One reported case scored by exactly `evaluator_ids`, each having answered the same score —
/// otherwise the case every row of this suite reports.
fn case_scored_by(case_id: &str, evaluator_ids: &[&str]) -> ExperimentCaseResult {
    ExperimentCaseResult {
        evaluators: Some(
            evaluator_ids
                .iter()
                .map(|evaluator_id| CaseEvaluatorResult {
                    evaluator_id: (*evaluator_id).to_string(),
                    score: Some(0.9),
                    label: None,
                    explanation: None,
                    explanation_truncated: None,
                    error: None,
                })
                .collect(),
        ),
        ..case(case_id, "COMPLETED", Some(0.9), None)
    }
}

/// A reported CASE may name only the evaluators the run is scored with — "The rule and every
/// reported case can name only these evaluators" (`ReportedRunInfo$evaluators`), "Each entry
/// refers to one of the run's evaluators" (`ExperimentCaseResult$evaluators`) — so a batch
/// naming any other is refused WHOLE with the modelled `ValidationException`, stating the entry
/// that named it and the id it named, and nothing of the batch is written.
///
/// The rows differ along WHICH item of the batch names the undeclared evaluator (the only one,
/// a later one after an item naming the declared evaluator), WHICH entry of that item names it
/// (the first, a later one after a declared entry), the spelling of the id the entry named, and
/// whether the batch is the one that would CREATE the run or a later report into a run that
/// already holds cases — because the requirement is the same wherever an entry names one.
#[tokio::test]
async fn a_reported_case_may_name_only_the_evaluators_the_run_declares() {
    let omni = Omni::new();
    let experiment_id = omni.experiment(&log_group("case-evaluators")).await;

    // The run the "later report" row reports into: created by a well-formed batch, so its
    // refusal is read against the cases it already holds.
    const HELD: &str = "case-evaluators-held";
    omni.put(&put_input(
        &experiment_id,
        HELD,
        Some(run_info(4, true)),
        vec![case("met", "COMPLETED", Some(0.9), None)],
    ))
    .await
    .expect("a well-formed creating report is accepted");
    let before = omni
        .get(&experiment_id, HELD)
        .await
        .expect("the run reads back");

    for (label, run_id, creating, results, expected) in [
        (
            "the only case of the creating batch",
            "case-ghost-first",
            true,
            vec![case_scored_by("a", &["tone"])],
            "CASE_EVALUATOR_UNKNOWN: results[0].evaluators[0].evaluatorId names evaluator \
             'tone', which is not one of the run's evaluators",
        ),
        (
            "a later case of the creating batch, after one naming the declared evaluator",
            "case-ghost-second",
            true,
            vec![
                case("met", "COMPLETED", Some(0.9), None),
                case_scored_by("b", &["brevity.v2"]),
            ],
            "CASE_EVALUATOR_UNKNOWN: results[1].evaluators[0].evaluatorId names evaluator \
             'brevity.v2', which is not one of the run's evaluators",
        ),
        (
            "a later entry of one case, after a declared entry",
            "case-ghost-entry",
            true,
            vec![case_scored_by("c", &[EVALUATOR, "helpfulness.v9"])],
            "CASE_EVALUATOR_UNKNOWN: results[0].evaluators[1].evaluatorId names evaluator \
             'helpfulness.v9', which is not one of the run's evaluators",
        ),
        (
            "a later report into a run that already holds cases",
            HELD,
            false,
            vec![case_scored_by("ghost", &["tone"])],
            "CASE_EVALUATOR_UNKNOWN: results[0].evaluators[0].evaluatorId names evaluator \
             'tone', which is not one of the run's evaluators",
        ),
    ] {
        let run = creating.then(|| run_info(4, true));
        let result = omni
            .put(&put_input(&experiment_id, run_id, run, results))
            .await;
        let error = expect_modelled_error(label, result, 400, "ValidationException");
        let message = put_message(label, &error);
        assert_eq!(
            message, expected,
            "case {label:?}: expected {expected:?}, got {message:?}"
        );

        // "nothing is written": the run a refused creating batch would have created does not
        // exist, and a run that already held cases holds exactly the ones it held.
        match creating {
            true => {
                let missing = omni.get(&experiment_id, run_id).await;
                let miss = expect_modelled_error(label, missing, 404, "ResourceNotFoundException");
                let message = get_message(label, &miss);
                let expected_miss = format!("Experiment run not found: {run_id}");
                assert_eq!(
                    message, expected_miss,
                    "case {label:?}: expected {expected_miss:?}, got {message:?}"
                );
            }
            false => {
                let after = omni
                    .get(&experiment_id, run_id)
                    .await
                    .unwrap_or_else(|error| {
                        panic!("case {label:?}: the run reads back, got {error:?}")
                    });
                let reported = |run: &ExperimentRunDetails| {
                    (
                        run.case_records_written,
                        run.summary
                            .as_ref()
                            .and_then(|summary| summary.cases_reported),
                        run.status.clone(),
                        run.updated_at.secs(),
                    )
                };
                assert_eq!(
                    reported(&after),
                    reported(&before),
                    "case {label:?}: a refused batch writes nothing, got {after:?}"
                );
            }
        }
    }

    // A batch naming only the run's own evaluators is accepted, so the refusal is about the
    // entry and not about reporting a scored case at all.
    let accepted = omni
        .put(&put_input(
            &experiment_id,
            HELD,
            None,
            vec![case_scored_by("declared", &[EVALUATOR])],
        ))
        .await
        .expect("a case naming only the run's evaluators is accepted");
    assert_eq!(
        accepted
            .case_writes
            .iter()
            .map(|write| write.case_id.as_str())
            .collect::<Vec<&str>>(),
        vec!["declared"],
        "the accepted batch answers one write per submitted result, got {accepted:?}"
    );
}
