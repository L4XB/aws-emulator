// SPDX-License-Identifier: CC0-1.0

//! Where a job run's DRIVER output goes: the CloudWatch Logs log group the submission's
//! `monitoringConfiguration.cloudWatchMonitoringConfiguration` names.
//!
//! A submission that carries one asks this service to send what its job writes to
//! CloudWatch Logs — "A configuration for CloudWatch monitoring. You can configure your
//! jobs to send log information to CloudWatch Logs", into the group `logGroupName` names
//! ("The name of the log group for log publishing") under the stream prefix
//! `logStreamNamePrefix` names ("The specified name prefix for log streams")
//! (`smithy_query(query="shape", shape="CloudWatchMonitoringConfiguration")`). So a client
//! that configures a group and then asks CloudWatch Logs for it (`DescribeLogStreams`,
//! `GetLogEvents`, `FilterLogEvents`) has to FIND the run's driver output there, in the
//! stream that run's driver container writes to, rather than in a group that received
//! nothing.
//!
//! # The stream one container writes to
//!
//! Amazon EMR on EKS delivers each container of a job run to its own stream, named for the
//! virtual cluster, the job run, the Spark application and the container inside it:
//! `<logStreamNamePrefix>/<virtual cluster id>/jobs/<job run id>/containers/<spark
//! application id>/<container>/<stdout|stderr>`. Every part of it is read off the stored
//! run ([`driver_log_stream`]), so the stream a reader is pointed at is the one the events
//! are in.
//!
//! # What is delivered
//!
//! What this emulator's own orchestration PRODUCED and the store holds: the driver
//! starting when the run is admitted to its virtual cluster, and the end that driver
//! reached, each carrying the state the run moved into and that state's own
//! `stateDetails`. Nothing else is written: the Spark application's own output is the work
//! of a driver this emulator does not run, so no line is invented for it.
//!
//! A line about work that ran goes to the container's `stdout` and one about work that did
//! not — a run that failed, or one a cancellation ended — to its `stderr`, which is where a
//! program reports what stopped it ([`driver_container_stream`]).
//!
//! # How it travels
//!
//! A line is QUEUED on the store at the instant the transition that produced it is
//! materialised ([`crate::state::ComAmazonawsEmrcontainersAwschicagowebserviceState::settle`])
//! and DELIVERED by the job-run calls — `DescribeJobRun`, `ListJobRuns` and
//! `CancelJobRun`, each of which settles the store first and then delivers once it has
//! released it ([`publish`]) — so no call holds two stores at once. A line queued by a
//! call that delivers nothing itself stays queued until the next of those takes it, so it
//! is delivered rather than lost; the queue is bounded
//! ([`MAX_PENDING_DRIVER_LOG_LINES`]), which holds what waits to a fixed size.
//!
//! The write is the one vended-logs write of this workspace
//! (`service_common::cloudwatch_logs`), so it goes in through CloudWatch Logs' own ingest
//! path and a delivered line and that service's own readers cannot disagree. It travels
//! over the in-process transport into the CloudWatch Logs THIS emulator mounts: no socket
//! is opened and no address is dialled, because what a submission names is a log group of
//! this emulator's own CloudWatch Logs rather than a destination anywhere else. The log
//! group is the CALLER's — the configuration names a group of the account's — so the
//! delivery writes into the group CloudWatch Logs already holds under that name and
//! creates none: a configuration naming a group nobody created loses the lines rather than
//! bringing a group into existence that the account never asked for.

use ::std::collections::BTreeMap;

use crate::ops::types::ConfigurationOverrides;

/// The container stream a driver's normal output is written to.
pub const CONTAINER_STDOUT: &str = "stdout";

/// The container stream a driver's diagnostics are written to.
pub const CONTAINER_STDERR: &str = "stderr";

/// How many driver log lines the store keeps waiting for a call to deliver them.
///
/// The emulator's own ceiling, not a published quota: a line is queued by the call that
/// materialises the transition it reports and delivered by a call of the job-run API, so
/// it waits in between. One run's whole lifecycle produces at most the two lines below —
/// its driver starting and the end that driver reached — so this holds every line every
/// retained run can owe ([`crate::state::MAX_JOB_RUNS`]) and nothing is ever dropped for
/// want of room.
pub const MAX_PENDING_DRIVER_LOG_LINES: usize = 2 * crate::state::MAX_JOB_RUNS;

/// ONE line a job run owes the log group its monitoring configuration named: the stream it
/// belongs in, the instant it describes and the text of it.
#[derive(Debug, Clone)]
pub struct DriverLogLine {
    /// The Region the run was submitted in, which is the Region the destination group is
    /// held at.
    pub region: String,
    /// The log group `cloudWatchMonitoringConfiguration.logGroupName` named.
    pub log_group: String,
    /// The stream inside that group ([`driver_log_stream`]).
    pub log_stream: String,
    /// The instant the line describes: the DUE instant of the transition that produced it,
    /// never the instant it was delivered, so two readers of one transition deliver the
    /// same event.
    pub at_millis: i64,
    /// The text of the line.
    pub message: String,
}

/// The CloudWatch Logs destination `overrides` configures, as the `(log group, stream name
/// prefix)` it names.
///
/// `None` when the submission configures no CloudWatch monitoring at all — a run that
/// configures none sends nothing there, and a run that configures S3 monitoring instead
/// names no log group either. `logGroupName` is `@required` inside the structure, so a
/// configuration that is there always names the group; the prefix is optional, and a
/// configuration without one names no prefix segment for the streams.
#[must_use]
pub fn cloud_watch_destination(
    overrides: Option<&ConfigurationOverrides>,
) -> Option<(&str, Option<&str>)> {
    let cloud_watch = overrides?
        .monitoring_configuration
        .as_ref()?
        .cloud_watch_monitoring_configuration
        .as_ref()?;
    Some((
        cloud_watch.log_group_name.as_str(),
        cloud_watch.log_stream_name_prefix.as_deref(),
    ))
}

/// The Spark application id a job run's containers are named after: the application the
/// run submits, which Amazon EMR on EKS names for the run itself.
#[must_use]
pub fn spark_application_id(job_run_id: &str) -> String {
    format!("spark-{job_run_id}")
}

/// The container a run's DRIVER runs in: the driver of the run's Spark application.
#[must_use]
pub fn driver_container(job_run_id: &str) -> String {
    format!("{}-driver", spark_application_id(job_run_id))
}

/// The stream of the configured log group the driver's `container_stream` is delivered to:
/// the prefix the configuration named, the virtual cluster, the job run, the Spark
/// application and the driver container, in the layout Amazon EMR on EKS delivers a
/// container's logs under (see this module's docs).
///
/// A configuration that named no prefix contributes no prefix segment, so the name starts
/// at the virtual cluster the run was submitted to.
#[must_use]
pub fn driver_log_stream(
    prefix: Option<&str>,
    virtual_cluster_id: &str,
    job_run_id: &str,
    container_stream: &str,
) -> String {
    let application = spark_application_id(job_run_id);
    let container = driver_container(job_run_id);
    let path = format!(
        "{virtual_cluster_id}/jobs/{job_run_id}/containers/{application}/{container}/\
         {container_stream}"
    );
    held_to_stream_name_length(match prefix {
        Some(prefix) => format!("{prefix}/{path}"),
        None => path,
    })
}
/// The container stream a line about a run that reached `state` belongs in: `stdout` for a
/// driver that ran to its end, `stderr` for one that did not.
///
/// A program reports what it did on its standard output and what stopped it on its
/// standard error, so the end a run reached is what decides which of the driver's two
/// streams carries the line: a run admitted and a run that finished are the driver's
/// normal course, while a run that failed and a run a cancellation ended are what the
/// driver did not get through.
#[must_use]
pub fn driver_container_stream(state: &str) -> &'static str {
    if state == crate::state::JOB_FAILED || state == crate::state::JOB_CANCELLED {
        CONTAINER_STDERR
    } else {
        CONTAINER_STDOUT
    }
}

/// The text of the line a run moving into `state` writes: the state itself, the
/// `FailureReason` that state carries when it carries one, and the `stateDetails` the
/// service reports for it — which is "additional details of the job run state", so the
/// line says exactly what this service says about the step it is reporting.
#[must_use]
pub fn driver_log_message(state: &str, failure_reason: Option<&str>) -> String {
    let details = crate::state::job_run_state_details(state).unwrap_or_default();
    match failure_reason {
        Some(reason) => format!("{state} ({reason}): {details}"),
        None => format!("{state}: {details}"),
    }
}

/// `name` held to the number of characters CloudWatch Logs has room for in a stream name,
/// through the one helper this workspace states that rule in
/// ([`::service_common::cloudwatch_logs::log_stream_name_within_length`]).
///
/// The prefix a submission configures is a `String256` and the ids are
/// `ResourceIdString`s, so a composed name can pass that ceiling — a name CloudWatch Logs
/// holds no stream under, which would lose that run's lines while the submission still
/// reads back as configured.
fn held_to_stream_name_length(name: String) -> String {
    ::service_common::cloudwatch_logs::log_stream_name_within_length(name)
}

/// One stream a batch of lines is delivered to: the Region the destination group is held
/// at, the group, and the stream inside it.
type DeliveryStream<'line> = (&'line str, &'line str, &'line str);

/// The lines one delivery writes to one stream: `(instant in epoch milliseconds, message)`
/// pairs, in the order they were produced.
type DeliveredLines = Vec<(i64, String)>;

/// Deliver `lines` into the CloudWatch Logs groups they name — the store
/// `DescribeLogStreams`, `GetLogEvents` and `FilterLogEvents` answer from.
///
/// Call it with NO store of this service locked: the write goes over the in-process
/// transport into CloudWatch Logs, which takes that service's own guard.
///
/// One write per destination stream, each carrying the lines of that stream at the
/// instants they describe. Delivery is BEST EFFORT, as it is for every vended-logs
/// destination: a group the account does not hold, or a write CloudWatch Logs refuses,
/// loses those lines and is reported in tracing rather than failing the request the caller
/// has already been answered.
pub async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    lines: &[DriverLogLine],
) {
    // One batch per destination stream, in a deterministic order, so the transport is
    // driven once per stream rather than once per line.
    let mut batches: BTreeMap<DeliveryStream<'_>, DeliveredLines> = BTreeMap::new();
    for line in lines {
        batches
            .entry((
                line.region.as_str(),
                line.log_group.as_str(),
                line.log_stream.as_str(),
            ))
            .or_default()
            .push((line.at_millis, line.message.clone()));
    }
    for ((region, log_group, log_stream), events) in batches {
        ::service_common::cloudwatch_logs::delivered_stamped_into_held_group_over(
            callback, region, log_group, log_stream, &events,
        )
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a driver stream is named for the configured prefix, the virtual cluster, the
    /// run, its Spark application and the driver container, and a composed name past what
    /// CloudWatch Logs can hold is cut to fit while still naming one stream uniquely.
    #[test]
    fn a_driver_stream_is_named_for_the_run_and_fits_the_name_cloud_watch_logs_holds() {
        // (case, prefix, the published longest `ResourceIdString` is 64 characters)
        let rows: [(&str, Option<&str>); 4] = [
            ("no prefix configured", None),
            ("a plain prefix", Some("sparkpi")),
            ("a prefix with the separators the member admits", Some("jobs/spark.pi_1")),
            // `String256`'s published maximum, the longest prefix a submission can carry.
            ("the longest prefix the member admits", Some(&"p".repeat(256))),
        ];
        let virtual_cluster = "0".repeat(64);
        let job_run = "1".repeat(64);
        let mut seen: Vec<String> = Vec::new();
        for (case, prefix) in rows {
            for container_stream in [CONTAINER_STDOUT, CONTAINER_STDERR] {
                let name = driver_log_stream(prefix, &virtual_cluster, &job_run, container_stream);
                let length = name.chars().count();
                assert!(
                    (1..=::service_common::cloudwatch_logs::MAX_LOG_STREAM_NAME_CHARS)
                        .contains(&length),
                    "case {case:?}: expected a name of 1..={} characters, got {length} in \
                     {name:?}",
                    ::service_common::cloudwatch_logs::MAX_LOG_STREAM_NAME_CHARS
                );
                assert!(
                    !seen.contains(&name),
                    "case {case:?}: expected a name no other case produced, got {name:?}"
                );
                seen.push(name);
            }
        }
    }

    /// RULE: the destination is the one the submission configured, and a submission that
    /// configures no CloudWatch monitoring names none.
    #[test]
    fn the_destination_is_the_configured_one() {
        use crate::ops::types::{
            CloudWatchMonitoringConfiguration, MonitoringConfiguration, S3MonitoringConfiguration,
        };

        let cloud_watch = |log_group_name: &str, prefix: Option<&str>| ConfigurationOverrides {
            monitoring_configuration: Some(MonitoringConfiguration {
                cloud_watch_monitoring_configuration: Some(CloudWatchMonitoringConfiguration {
                    log_group_name: log_group_name.to_string(),
                    log_stream_name_prefix: prefix.map(str::to_string),
                }),
                ..MonitoringConfiguration::default()
            }),
            ..ConfigurationOverrides::default()
        };

        assert_eq!(
            cloud_watch_destination(None),
            None,
            "a run with no configurationOverrides configures no destination"
        );
        let s3_only = ConfigurationOverrides {
            monitoring_configuration: Some(MonitoringConfiguration {
                s3_monitoring_configuration: Some(S3MonitoringConfiguration {
                    log_uri: "s3://bucket/logs".to_string(),
                    ..S3MonitoringConfiguration::default()
                }),
                ..MonitoringConfiguration::default()
            }),
            ..ConfigurationOverrides::default()
        };
        assert_eq!(
            cloud_watch_destination(Some(&s3_only)),
            None,
            "a run monitoring to Amazon S3 names no CloudWatch Logs group"
        );
        let with_prefix = cloud_watch("/aws/emr-containers/jobs", Some("sparkpi"));
        assert_eq!(
            cloud_watch_destination(Some(&with_prefix)),
            Some(("/aws/emr-containers/jobs", Some("sparkpi"))),
            "the configured group and prefix are the destination"
        );
        let without_prefix = cloud_watch("/aws/emr-containers/jobs", None);
        assert_eq!(
            cloud_watch_destination(Some(&without_prefix)),
            Some(("/aws/emr-containers/jobs", None)),
            "a configuration without a prefix names the group alone"
        );
    }
}
