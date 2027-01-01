// SPDX-License-Identifier: CC0-1.0

//! Where a job run's DRIVER output is delivered, end to end over both services' own front
//! doors.
//!
//! Every call here goes through the production path: this service and CloudWatch Logs are
//! mounted in the real `MultiServiceRouter` on ONE engine by the harness this crate's core
//! suite owns ([`crate::virtual_cluster_job_run_loop`]), the job runs are submitted with
//! restJson1 HTTP requests and the groups, streams and events are created and read with
//! CloudWatch Logs' own `awsJson1_1` API — so what a case asserts is what that service
//! answers for its own records.
//!
//! The rule under test, asserted over a TABLE of submissions rather than one recorded
//! request: a job run whose submission configures
//! `monitoringConfiguration.cloudWatchMonitoringConfiguration` has the output of its
//! driver delivered to the log group that configuration names, in the stream named for the
//! configured prefix, the virtual cluster, the run, its Spark application and the driver
//! container — so a client that reads that group back through `DescribeLogStreams` and
//! `GetLogEvents` finds the driver's output there. A run that configures no such
//! destination delivers nothing, and no run's output reaches another run's group.
//!
//! The driver's normal course goes to the container's `stdout` and what stopped it to its
//! `stderr`, so a run that finished and a run that did not are read back in different
//! streams of the same group.

use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_emrcontainers_awschicagowebservice::state;

use crate::job_run_outcome::poll_until_terminal;
use crate::virtual_cluster_job_run_loop::{field, text, Emr};
use crate::virtual_cluster_scheduler_status::{cancel_run, cluster_id, wait_for_the_clock};

/// The `IAMRoleArn` every submission below runs under.
const ROLE: &str = "arn:aws:iam::000000000000:role/EMRJobRole";

/// How long a case waits for a delivery to appear in CloudWatch Logs: the span the service
/// owes a run's outcome plus generous margin for a loaded machine. The condition is what
/// is waited ON — the loop looks again until the group holds the stream — so the span only
/// bounds how long a missing delivery takes to fail the case.
fn delivery_deadline() -> Instant {
    Instant::now() + state::JOB_OUTCOME_SPAN + Duration::from_secs(30)
}

/// `logs:CreateLogGroup` through CloudWatch Logs' own API: the destination group a
/// submission below points at is one the ACCOUNT creates, exactly as a client does before
/// it configures a job to deliver there.
async fn create_log_group(emr: &Emr, case: &str, group: &str) {
    let created = emr
        .logs("CreateLogGroup", json!({"logGroupName": group}))
        .await;
    created.ok(case);
}

/// Every log stream CloudWatch Logs reports for `group`, by name.
async fn stream_names(emr: &Emr, case: &str, group: &str) -> Vec<String> {
    let answer = emr
        .logs("DescribeLogStreams", json!({"logGroupName": group}))
        .await;
    field(answer.ok(case), "/logStreams", case)
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: logStreams is not a list"))
        .iter()
        .map(|stream| text(stream, "/logStreamName", case))
        .collect()
}

/// The messages `stream` of `group` holds, oldest first, as CloudWatch Logs reads them
/// back.
async fn messages(emr: &Emr, case: &str, group: &str, stream: &str) -> Vec<String> {
    let answer = emr
        .logs(
            "GetLogEvents",
            json!({
                "logGroupName": group,
                "logStreamName": stream,
                "startFromHead": true,
            }),
        )
        .await;
    field(answer.ok(case), "/events", case)
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: events is not a list"))
        .iter()
        .map(|event| text(event, "/message", case))
        .collect()
}

/// The stream of `group` a run's driver writes `container_stream` to, spelled out here
/// rather than taken from the code under test: the configured prefix, the virtual cluster,
/// the run, its Spark application and the driver container, which is the layout Amazon EMR
/// on EKS delivers a container's logs under.
fn expected_stream(
    prefix: Option<&str>,
    cluster: &str,
    run: &str,
    container_stream: &str,
) -> String {
    let path =
        format!("{cluster}/jobs/{run}/containers/spark-{run}/spark-{run}-driver/{container_stream}");
    match prefix {
        Some(prefix) => format!("{prefix}/{path}"),
        None => path,
    }
}

/// Wait until `stream` of `group` holds at least `wanted` messages, and answer them.
///
/// The CONDITION is what is waited on: the loop looks again until the delivery is there or
/// the deadline passes, so a missing one fails the case with what the group actually held.
async fn delivered_messages(
    emr: &Emr,
    case: &str,
    group: &str,
    stream: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = delivery_deadline();
    loop {
        let streams = stream_names(emr, case, group).await;
        if streams.iter().any(|held| held == stream) {
            let held = messages(emr, case, group, stream).await;
            if held.len() >= wanted {
                return held;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected at least {wanted} delivered message(s) in {stream:?}, \
                 got {held:?}"
            );
        } else {
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the group {group:?} holds no stream {stream:?}, only {streams:?}"
            );
        }
        sleep(Duration::from_millis(100));
    }
}

/// One submission: where it sends its logs and what the run's driver ends up doing.
struct Row {
    label: &'static str,
    /// The group its `cloudWatchMonitoringConfiguration` names, and `None` for a
    /// submission that configures no CloudWatch monitoring at all.
    group: Option<&'static str>,
    /// The `logStreamNamePrefix` it configures, where it configures one.
    prefix: Option<&'static str>,
    /// The driver member it submits, so the rule is asserted for both modelled drivers.
    driver: Value,
}

/// `POST /virtualclusters/{cluster}/jobruns` for one row.
async fn submit(emr: &Emr, cluster: &str, row: &Row, token: &str) -> String {
    let mut body = json!({
        "clientToken": token,
        "executionRoleArn": ROLE,
        "releaseLabel": "emr-6.15.0-latest",
        "jobDriver": row.driver.clone(),
    });
    if let Some(group) = row.group {
        let mut cloud_watch = json!({"logGroupName": group});
        if let Some(prefix) = row.prefix {
            cloud_watch["logStreamNamePrefix"] = json!(prefix);
        }
        body["configurationOverrides"] = json!({
            "monitoringConfiguration": {"cloudWatchMonitoringConfiguration": cloud_watch},
        });
    }
    let started = emr.start_job(cluster, body).await;
    text(started.ok(row.label), "/id", row.label)
}

/// RULE: every run that configured a CloudWatch destination has its driver's output in
/// THAT group, under the stream its own prefix and ids name; a run that configured none
/// has none anywhere.
///
/// The rows differ along everything the rule generalises over: which group the submission
/// names, whether it names a stream prefix and what that prefix is, which of the two
/// modelled `JobDriver` members it submits, and whether it configures CloudWatch
/// monitoring at all.
#[tokio::test]
async fn a_run_delivers_its_driver_output_to_the_group_it_configured() {
    // Two groups, so a delivery landing in another run's group fails the rule.
    let own = "/sim2real/emrc-jobs-own";
    let other = "/sim2real/emrc-jobs-other";
    let rows = [
        Row {
            label: "a spark-submit with a plain prefix",
            group: Some(own),
            prefix: Some("sparkpi"),
            driver: json!({"sparkSubmitJobDriver": {
                "entryPoint": "local:///usr/lib/spark/examples/jars/spark-examples.jar",
                "entryPointArguments": ["10"],
                "sparkSubmitParameters": "--class org.apache.spark.examples.SparkPi",
            }}),
        },
        Row {
            label: "a spark-submit into the other group, with a separated prefix",
            group: Some(other),
            // `String256`'s pattern is `\S`, so a prefix may carry separators.
            prefix: Some("jobs/spark.pi_1"),
            driver: json!({"sparkSubmitJobDriver": {"entryPoint": "s3://bucket/jobs/pi.py"}}),
        },
        Row {
            label: "a spark-sql driver with no prefix configured",
            group: Some(own),
            prefix: None,
            driver: json!({"sparkSqlJobDriver": {
                "entryPoint": "s3://bucket/queries/rollup.sql",
                "sparkSqlParameters": "-e select 1",
            }}),
        },
        Row {
            label: "a run that configures no CloudWatch monitoring",
            group: None,
            prefix: None,
            driver: json!({"sparkSubmitJobDriver": {"entryPoint": "s3://bucket/jobs/quiet.py"}}),
        },
    ];

    let emr = Emr::with_cloud_watch_logs();
    create_log_group(&emr, "the destination groups", own).await;
    create_log_group(&emr, "the destination groups", other).await;
    let cluster = cluster_id(
        &emr,
        "the cluster the rows run on",
        "log-delivery",
        "tok-log-delivery",
        None,
    )
    .await;

    // Every row is submitted first, so one span of the clock covers them all.
    let mut submitted = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let run = submit(&emr, &cluster, row, &format!("tok-log-delivery-{index}")).await;
        submitted.push((row, run));
    }

    for (row, run) in &submitted {
        let case = row.label;
        let settled = poll_until_terminal(&emr, case, &cluster, run).await;
        assert_eq!(
            text(&settled, "/state", case),
            state::JOB_COMPLETED,
            "case {case:?}: the cluster was available throughout, so the driver reached its \
             end: {settled}"
        );
        let Some(group) = row.group else {
            // A run that configured no destination delivers nothing: neither group holds a
            // stream naming it.
            for group in [own, other] {
                let held = stream_names(&emr, case, group).await;
                assert!(
                    held.iter().all(|stream| !stream.contains(run.as_str())),
                    "case {case:?}: a run that configured no CloudWatch monitoring delivers \
                     nothing, yet {group:?} holds {held:?}"
                );
            }
            continue;
        };
        let stream = expected_stream(row.prefix, &cluster, run, "stdout");
        let delivered = delivered_messages(&emr, case, group, &stream, 2).await;
        // The driver's own steps: it started when the run was admitted, and it reached the
        // end the run settled in. Each line carries the state the run moved into and the
        // detail the service reports for that state.
        let running = format!(
            "{}: {}",
            state::JOB_RUNNING,
            state::JOB_RUNNING_STATE_DETAILS
        );
        let completed = format!(
            "{}: {}",
            state::JOB_COMPLETED,
            state::JOB_COMPLETED_STATE_DETAILS
        );
        assert_eq!(
            delivered,
            vec![running, completed],
            "case {case:?}: the driver's output in {stream:?} must report the steps the run \
             took, got {delivered:?}"
        );

        // Reading the run again delivers nothing further: the lines belong to the steps the
        // clock made due, not to the reads that observed them.
        let answer = emr.describe_job(&cluster, run).await;
        answer.ok(case);
        let again = messages(&emr, case, group, &stream).await;
        assert_eq!(
            again, delivered,
            "case {case:?}: describing a finished run again must deliver nothing further, got \
             {again:?}"
        );

        // And it reached the group this run configured, and no other.
        let elsewhere = if group == own { other } else { own };
        let held = stream_names(&emr, case, elsewhere).await;
        assert!(
            held.iter().all(|stream| !stream.contains(run.as_str())),
            "case {case:?}: the run's output belongs to {group:?} alone, yet {elsewhere:?} \
             holds {held:?}"
        );
    }
}

/// RULE, the other half: a driver that did NOT get through reports on its standard error,
/// so a run a cancellation ended and a run whose compute went away are read back in the
/// `stderr` stream of the group they configured — with the `failureReason` the run failed
/// with, where it has one.
///
/// The rows differ in what stopped the driver, which is what the rule generalises over:
/// one run is cancelled through the API, and the other outlives the compute it was
/// admitted to. What no REQUEST can stage is the compute going away BEHIND a run nobody
/// cancelled, so that row stages it in the store the handlers themselves read, exactly as
/// [`crate::job_run_completion`] does.
#[tokio::test]
async fn a_driver_that_did_not_get_through_reports_on_its_standard_error() {
    let group = "/sim2real/emrc-jobs-stderr";
    let prefix = "sparkpi";
    let emr = Emr::with_cloud_watch_logs();
    create_log_group(&emr, "the destination group", group).await;

    let row = Row {
        label: "a run whose driver does not get through",
        group: Some(group),
        prefix: Some(prefix),
        driver: json!({"sparkSubmitJobDriver": {"entryPoint": "s3://bucket/jobs/pi.py"}}),
    };

    // One cluster per row, so staging one row's compute leaves the other's alone.
    let cancelled_cluster = cluster_id(
        &emr,
        "the cluster of the cancelled run",
        "log-cancelled",
        "tok-log-cancelled",
        None,
    )
    .await;
    let gone_cluster = cluster_id(
        &emr,
        "the cluster that goes away",
        "log-compute-gone",
        "tok-log-compute-gone",
        None,
    )
    .await;
    let cancelled_run = submit(&emr, &cancelled_cluster, &row, "tok-log-run-cancelled").await;
    let gone_run = submit(&emr, &gone_cluster, &row, "tok-log-run-compute-gone").await;

    // Both runs are admitted before either is stopped, so each has a driver to stop.
    wait_for_the_clock();
    for (case, cluster, run) in [
        ("the cancelled run", &cancelled_cluster, &cancelled_run),
        ("the run whose compute goes away", &gone_cluster, &gone_run),
    ] {
        let answer = emr.describe_job(cluster, run).await;
        let job_run = field(answer.ok(case), "/jobRun", case).clone();
        assert_eq!(
            text(&job_run, "/state", case),
            state::JOB_RUNNING,
            "case {case:?}: the clock owed this run RUNNING before anything stops it: {job_run}"
        );
    }

    cancel_run(&emr, &cancelled_cluster, &cancelled_run)
        .await
        .ok("the cancelled run");
    emr.store()
        .lock()
        .virtual_clusters
        .remove(&gone_cluster)
        .unwrap_or_else(|| panic!("the cluster that goes away is stored"));

    for (case, cluster, run, expected_state, reason) in [
        (
            "the cancelled run",
            &cancelled_cluster,
            &cancelled_run,
            state::JOB_CANCELLED,
            None,
        ),
        (
            "the run whose compute goes away",
            &gone_cluster,
            &gone_run,
            state::JOB_FAILED,
            Some(state::JOB_CLUSTER_UNAVAILABLE_FAILURE_REASON),
        ),
    ] {
        let settled = poll_until_terminal(&emr, case, cluster, run).await;
        assert_eq!(
            text(&settled, "/state", case),
            expected_state,
            "case {case:?}: expected the run to settle in {expected_state:?}, got {settled}"
        );
        let stream = expected_stream(Some(prefix), cluster, run, "stderr");
        let delivered = delivered_messages(&emr, case, group, &stream, 1).await;
        let details = state::job_run_state_details(expected_state)
            .unwrap_or_else(|| panic!("case {case:?}: {expected_state} reports its own detail"));
        let expected = match reason {
            Some(reason) => format!("{expected_state} ({reason}): {details}"),
            None => format!("{expected_state}: {details}"),
        };
        assert_eq!(
            delivered,
            vec![expected.clone()],
            "case {case:?}: the driver's standard error must report what stopped it \
             ({expected:?}), got {delivered:?}"
        );

        // The driver's normal course is the OTHER stream: it started, and nothing more.
        let stdout = expected_stream(Some(prefix), cluster, run, "stdout");
        let started = delivered_messages(&emr, case, group, &stdout, 1).await;
        assert_eq!(
            started,
            vec![format!(
                "{}: {}",
                state::JOB_RUNNING,
                state::JOB_RUNNING_STATE_DETAILS
            )],
            "case {case:?}: the run was admitted, so its standard output reports that step \
             and no end, got {started:?}"
        );
    }
}
