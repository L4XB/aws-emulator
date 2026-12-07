// SPDX-License-Identifier: CC0-1.0

//! A job RETRY is a FURTHER ATTEMPT of the work on the same device, driven end to end.
//!
//! The rule these rows pin: when an execution of a job finishes in a failure the job's
//! `jobExecutionsRetryConfig` covers (`RetryCriteria.failureType`, a `RetryableFailureType`
//! — `FAILED`, `TIMED_OUT` or `ALL` — within that criterion's `numberOfRetries`), the
//! device is handed the work AGAIN as an ADDITIONAL attempt: the attempt that failed keeps
//! its terminal status, its `statusDetails` and its own `executionNumber`, and a new
//! pending attempt appears beside it carrying one more `retryAttempt` ("The number that
//! indicates how many retry attempts have been completed for this job on this device",
//! `JobExecutionSummary$retryAttempt`). So a reader of the device's attempts for that job
//! reports N+1 of them after N covered failures, every finished one still readable. A
//! failure no criterion covers — a REJECTED report among them, which
//! `RetryableFailureType` declares no value for — leaves the device with exactly the one
//! attempt it already had.
//!
//! The suite is cross-service on purpose: the job, its criteria and the attempts a reader
//! lists are the IoT CONTROL plane's (`iot:CreateJob`, `iot:ListJobExecutionsForThing`,
//! `iot:DescribeJobExecution`, `iot:DescribeJob`) while the device's own report is served
//! by the IoT Jobs data plane (`iot-jobs-data:UpdateJobExecution`), so what every
//! assertion reads is the record the two services share.
//!
//! The rows span what the rule generalises over: the failure status the device reported
//! (`FAILED`, `TIMED_OUT`, and the `REJECTED` no criterion covers), the failure type the
//! criterion names against it (its own, another, `ALL`), the number of retries it allows
//! (the floor of `range 0..10`, one, two) and how many times the device reported a failure
//! (one, and enough to spend every retry).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The router and its runtime, and the two signed calls this suite drives, are the ones the
// sibling IoT suites already have.
use crate::iot_command_execution_over_reserved_mqtt_topics::{
    control, jobs_data, ACCOUNT_ID, REGION,
};
use crate::iot_shadow_reserved_topic_push::on_the_emulator;

/// `POST /things/{thingName}` — a job targets DEVICES of the account.
async fn create_thing(router: &MultiServiceRouter, case: &str, thing_name: &str) {
    let (status, _, rendered, _) =
        control(router, "POST", format!("/things/{thing_name}"), "{}".to_string()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateThing({thing_name}) must answer 200, got {status} with {rendered}"
    );
}

/// `PUT /jobs/{jobId}` over `things`, carrying the retry criterion the case configures.
async fn create_job(
    router: &MultiServiceRouter,
    case: &str,
    job_id: &str,
    things: &[&str],
    failure_type: &str,
    retries: i64,
) {
    let targets: Vec<String> = things
        .iter()
        .map(|thing_name| format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/{thing_name}"))
        .collect();
    let body = json!({
        "targets": targets,
        "targetSelection": "SNAPSHOT",
        "document": r#"{"operation":"calibrate"}"#,
        "jobExecutionsRetryConfig": {
            "criteriaList": [{ "failureType": failure_type, "numberOfRetries": retries }],
        },
    });
    let (status, _, rendered, _) =
        control(router, "PUT", format!("/jobs/{job_id}"), body.to_string()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateJob({job_id}) must answer 200, got {status} with {rendered}"
    );
}

/// `POST /things/{thingName}/jobs/{jobId}` on the Jobs data plane — the device's own
/// report, asserted to have been applied.
async fn report(
    router: &MultiServiceRouter,
    case: &str,
    thing_name: &str,
    job_id: &str,
    status: &str,
    details: Option<Value>,
) {
    let mut body = json!({ "status": status });
    if let Some(details) = details {
        body["statusDetails"] = details;
    }
    let (answered, _, rendered, _) = jobs_data(
        router,
        "POST",
        format!("/things/{thing_name}/jobs/{job_id}"),
        body.to_string(),
    )
    .await;
    assert_eq!(
        answered, 200,
        "case {case:?}: the {status} report on {thing_name} must be applied, got {answered} with \
         {rendered}"
    );
}

/// One attempt as `ListJobExecutionsForThing` reports it: the status it is in and the
/// `retryAttempt` its summary carries (absent for an attempt nothing retried).
#[derive(Debug, PartialEq, Eq)]
struct Attempt {
    status: String,
    retry_attempt: Option<i64>,
    execution_number: Option<i64>,
}

/// `GET /things/{thingName}/jobs?jobId=…&maxResults=…` on the control plane: every attempt
/// the device holds for that job, in the order the listing reports them.
async fn attempts(
    router: &MultiServiceRouter,
    case: &str,
    thing_name: &str,
    job_id: &str,
) -> Vec<Attempt> {
    let (status, _, rendered, parsed) = control(
        router,
        "GET",
        format!("/things/{thing_name}/jobs?jobId={job_id}&maxResults=50"),
        String::new(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListJobExecutionsForThing({thing_name}, {job_id}) must answer 200, got \
         {status} with {rendered}"
    );
    parsed
        .get("executionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing must carry executionSummaries, got {rendered}")
        })
        .iter()
        .map(|entry| {
            let summary = &entry["jobExecutionSummary"];
            Attempt {
                status: summary["status"].as_str().unwrap_or_default().to_string(),
                retry_attempt: summary["retryAttempt"].as_i64(),
                execution_number: summary["executionNumber"].as_i64(),
            }
        })
        .collect()
}

/// `GET /things/{thingName}/jobs/{jobId}` on the control plane, naming ONE attempt by its
/// `executionNumber` ("A string … which identifies this particular job execution on this
/// particular device").
async fn describe_attempt(
    router: &MultiServiceRouter,
    case: &str,
    thing_name: &str,
    job_id: &str,
    execution_number: i64,
) -> Value {
    let (status, _, rendered, parsed) = control(
        router,
        "GET",
        format!("/things/{thing_name}/jobs/{job_id}?executionNumber={execution_number}"),
        String::new(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeJobExecution({job_id}, {thing_name}, {execution_number}) must \
         answer 200, got {status} with {rendered}"
    );
    parsed
        .get("execution")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeJobExecution answered none: {rendered}"))
}

/// `GET /jobs/{jobId}` on the control plane: the job as a reader reports it.
async fn describe_job(router: &MultiServiceRouter, case: &str, job_id: &str) -> Value {
    let (status, _, rendered, parsed) =
        control(router, "GET", format!("/jobs/{job_id}"), String::new()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeJob({job_id}) must answer 200, got {status} with {rendered}"
    );
    parsed
        .get("job")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeJob answered no job: {rendered}"))
}

/// One row of the attempt table.
struct Row {
    case: &'static str,
    job_id: &'static str,
    /// The failure type the single retry criterion names.
    failure_type: &'static str,
    /// How many retries it allows.
    retries: i64,
    /// The terminal status the device reports each round.
    reported: &'static str,
    /// How many rounds the device reports it in.
    rounds: usize,
    /// The attempts the device must hold afterwards, in listing order: the status each is
    /// in and the `retryAttempt` its summary carries.
    expected: &'static [(&'static str, Option<i64>)],
}

/// The rows below are the whole class the rule is about; each names the covered failure
/// (or the uncovered one) it reports and the attempts the device must then hold.
const ROWS: &[Row] = &[
    Row {
        case: "a FAILED report under a criterion on FAILED allowing one retry",
        job_id: "attempt-failed-once",
        failure_type: "FAILED",
        retries: 1,
        reported: "FAILED",
        rounds: 1,
        expected: &[("FAILED", None), ("QUEUED", Some(1))],
    },
    Row {
        case: "two FAILED reports under an ALL criterion allowing two retries",
        job_id: "attempt-failed-twice",
        failure_type: "ALL",
        retries: 2,
        reported: "FAILED",
        rounds: 2,
        expected: &[("FAILED", None), ("FAILED", Some(1)), ("QUEUED", Some(2))],
    },
    Row {
        case: "three FAILED reports, which spend the two retries the criterion allows",
        job_id: "attempt-failed-spent",
        failure_type: "ALL",
        retries: 2,
        reported: "FAILED",
        rounds: 3,
        expected: &[("FAILED", None), ("FAILED", Some(1)), ("FAILED", Some(2))],
    },
    Row {
        case: "a TIMED_OUT report under a criterion on TIMED_OUT",
        job_id: "attempt-timed-out",
        failure_type: "TIMED_OUT",
        retries: 1,
        reported: "TIMED_OUT",
        rounds: 1,
        expected: &[("TIMED_OUT", None), ("QUEUED", Some(1))],
    },
    Row {
        case: "a TIMED_OUT report under a criterion naming FAILED",
        job_id: "attempt-timed-out-uncovered",
        failure_type: "FAILED",
        retries: 1,
        reported: "TIMED_OUT",
        rounds: 1,
        expected: &[("TIMED_OUT", None)],
    },
    Row {
        case: "a REJECTED report under an ALL criterion, which covers no rejection",
        job_id: "attempt-rejected",
        failure_type: "ALL",
        retries: 1,
        reported: "REJECTED",
        rounds: 1,
        expected: &[("REJECTED", None)],
    },
    Row {
        case: "a FAILED report under a criterion allowing no retry at all",
        job_id: "attempt-no-retry",
        failure_type: "FAILED",
        retries: 0,
        reported: "FAILED",
        rounds: 1,
        expected: &[("FAILED", None)],
    },
];

/// The `statusDetails` each round of a row's report carries, so each attempt's own map can
/// be read back from the attempt that reported it.
fn round_details(round: usize) -> Value {
    json!({ "cause": format!("round-{round}") })
}

/// A covered failure gives the device a FURTHER attempt and leaves the attempt that failed
/// exactly as it finished; an uncovered one leaves the single attempt terminal.
#[test]
fn a_covered_failure_adds_an_attempt_and_leaves_the_failed_one_readable() {
    on_the_emulator("iot-job-retry-further-attempt", |router, runtime| {
        runtime.block_on(async {
            for row in ROWS {
                let case = row.case;
                let thing_name = format!("{}-device", row.job_id);
                create_thing(&router, case, &thing_name).await;
                create_job(
                    &router,
                    case,
                    row.job_id,
                    &[&thing_name],
                    row.failure_type,
                    row.retries,
                )
                .await;

                for round in 0..row.rounds {
                    // "Only queued jobs can be rejected", so a rejecting device reports
                    // from the queue; every other failure is reported on work it took up.
                    if row.reported != "REJECTED" {
                        report(&router, case, &thing_name, row.job_id, "IN_PROGRESS", None).await;
                    }
                    report(
                        &router,
                        case,
                        &thing_name,
                        row.job_id,
                        row.reported,
                        Some(round_details(round)),
                    )
                    .await;
                }

                let held = attempts(&router, case, &thing_name, row.job_id).await;
                let wanted: Vec<Attempt> = row
                    .expected
                    .iter()
                    .enumerate()
                    .map(|(position, (status, retry_attempt))| Attempt {
                        status: (*status).to_string(),
                        retry_attempt: *retry_attempt,
                        // Each attempt is one more execution of the job on the device, so
                        // the ordinals run from the first.
                        execution_number: Some(position as i64 + 1),
                    })
                    .collect();
                assert_eq!(
                    held, wanted,
                    "case {case:?}: expected the attempts {wanted:?}, got {held:?}"
                );

                // Every FINISHED attempt is still readable on its own, carrying the report
                // THAT attempt made rather than a later one's.
                for (position, (status, _)) in row.expected.iter().enumerate() {
                    if *status == "QUEUED" {
                        continue;
                    }
                    let number = position as i64 + 1;
                    let execution =
                        describe_attempt(&router, case, &thing_name, row.job_id, number).await;
                    assert_eq!(
                        (
                            execution.get("status").and_then(Value::as_str),
                            execution
                                .get("statusDetails")
                                .and_then(|details| details.get("detailsMap"))
                                .and_then(|map| map.get("cause"))
                                .and_then(Value::as_str),
                        ),
                        (Some(*status), Some(format!("round-{position}").as_str())),
                        "case {case:?}: expected attempt {number} to have kept its own report, \
                         got {execution}"
                    );
                }

                // The attempt a retry queued has had nothing reported on it: it is pending,
                // nothing started it and it carries no device-reported detail.
                if let Some(position) = row
                    .expected
                    .iter()
                    .position(|(status, _)| *status == "QUEUED")
                {
                    let number = position as i64 + 1;
                    let execution =
                        describe_attempt(&router, case, &thing_name, row.job_id, number).await;
                    assert_eq!(
                        (
                            execution.get("startedAt").and_then(Value::as_f64),
                            execution
                                .get("statusDetails")
                                .and_then(|details| details.get("detailsMap"))
                                .and_then(|map| map.get("cause"))
                                .and_then(Value::as_str),
                        ),
                        (None, None),
                        "case {case:?}: the queued attempt {number} must carry no start and no \
                         reported detail, got {execution}"
                    );
                }
            }
        });
    });
}

/// The recorded rollout: of two devices one REJECTS the work and the other FAILS it and
/// then SUCCEEDS on the retry, so the completed job's `jobProcessDetails` counts the failed
/// first attempt beside the succeeded retry and the rejection.
#[test]
fn a_completed_jobs_counts_hold_the_failed_attempt_beside_the_succeeded_retry() {
    const CASE: &str = "one device rejecting and one failing then succeeding on its retry";
    const JOB_ID: &str = "retry-then-succeed";

    on_the_emulator("iot-job-retry-completed-counts", |router, runtime| {
        runtime.block_on(async {
            let failing = format!("{JOB_ID}-failing");
            let rejecting = format!("{JOB_ID}-rejecting");
            create_thing(&router, CASE, &failing).await;
            create_thing(&router, CASE, &rejecting).await;
            create_job(
                &router,
                CASE,
                JOB_ID,
                &[&failing, &rejecting],
                "ALL",
                1,
            )
            .await;

            report(&router, CASE, &failing, JOB_ID, "IN_PROGRESS", None).await;
            report(
                &router,
                CASE,
                &failing,
                JOB_ID,
                "FAILED",
                Some(json!({ "cause": "download-interrupted" })),
            )
            .await;
            report(
                &router,
                CASE,
                &rejecting,
                JOB_ID,
                "REJECTED",
                Some(json!({ "cause": "unsupported-hardware" })),
            )
            .await;

            // The failing device holds its FAILED attempt and the retry; the rejecting one
            // keeps exactly the attempt it rejected, with the map it reported.
            let failing_attempts = attempts(&router, CASE, &failing, JOB_ID).await;
            assert_eq!(
                failing_attempts
                    .iter()
                    .map(|attempt| (attempt.status.as_str(), attempt.retry_attempt))
                    .collect::<Vec<_>>(),
                vec![("FAILED", None), ("QUEUED", Some(1))],
                "case {CASE:?}: expected the failed attempt and its retry, got \
                 {failing_attempts:?}"
            );
            let rejected = describe_attempt(&router, CASE, &rejecting, JOB_ID, 1).await;
            assert_eq!(
                (
                    rejected.get("status").and_then(Value::as_str),
                    rejected
                        .get("statusDetails")
                        .and_then(|details| details.get("detailsMap"))
                        .and_then(|map| map.get("cause"))
                        .and_then(Value::as_str),
                ),
                (Some("REJECTED"), Some("unsupported-hardware")),
                "case {CASE:?}: a rejection is covered by no retry criterion and keeps its \
                 reported detail, got {rejected}"
            );
            let rejecting_attempts = attempts(&router, CASE, &rejecting, JOB_ID).await;
            assert_eq!(
                rejecting_attempts.len(),
                1,
                "case {CASE:?}: the rejecting device keeps exactly one attempt, got \
                 {rejecting_attempts:?}"
            );

            // The device takes the retry up through the data plane's own poll and finishes
            // it, which is what completes the job.
            let (status, _, rendered, parsed) = jobs_data(
                &router,
                "PUT",
                format!("/things/{failing}/jobs/$next"),
                json!({ "statusDetails": { "cause": "retrying" } }).to_string(),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {CASE:?}: StartNextPendingJobExecution({failing}) must answer 200, got \
                 {status} with {rendered}"
            );
            assert_eq!(
                (
                    parsed["execution"]["jobId"].as_str(),
                    parsed["execution"]["executionNumber"].as_i64(),
                ),
                (Some(JOB_ID), Some(2)),
                "case {CASE:?}: the device must be handed its RETRY attempt, got {rendered}"
            );
            report(&router, CASE, &failing, JOB_ID, "SUCCEEDED", None).await;

            let job = describe_job(&router, CASE, JOB_ID).await;
            let details = job.get("jobProcessDetails").cloned().unwrap_or(Value::Null);
            let counted = |member: &str| details.get(member).and_then(Value::as_i64);
            assert_eq!(
                (
                    job.get("status").and_then(Value::as_str),
                    counted("numberOfRejectedThings"),
                    counted("numberOfSucceededThings"),
                    counted("numberOfFailedThings"),
                    counted("numberOfQueuedThings"),
                ),
                (Some("COMPLETED"), Some(1), Some(1), Some(1), Some(0)),
                "case {CASE:?}: expected the completed job to count the failed first attempt, \
                 got {job}"
            );

            // The attempt that failed is still exactly as the device reported it, after the
            // retry succeeded.
            let first = describe_attempt(&router, CASE, &failing, JOB_ID, 1).await;
            let second = describe_attempt(&router, CASE, &failing, JOB_ID, 2).await;
            assert_eq!(
                (
                    first.get("status").and_then(Value::as_str),
                    first
                        .get("statusDetails")
                        .and_then(|details| details.get("detailsMap"))
                        .and_then(|map| map.get("cause"))
                        .and_then(Value::as_str),
                    second.get("status").and_then(Value::as_str),
                ),
                (
                    Some("FAILED"),
                    Some("download-interrupted"),
                    Some("SUCCEEDED")
                ),
                "case {CASE:?}: expected the failed attempt kept beside the succeeded retry, got \
                 {first} and {second}"
            );
        });
    });
}
