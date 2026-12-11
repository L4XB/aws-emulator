// SPDX-License-Identifier: CC0-1.0

//! The LOGS a run publishes into CloudWatch Logs, and the stream ARNs a run reports for them.
//!
//! A run's logs are not kept in this service's store: HealthOmics publishes them, on the
//! account's behalf, into the log group it owns ([`RUN_LOG_GROUP`]), as the log streams the
//! run's `logLocation` names — the run's own event log, the engine's account of carrying it
//! out, one stream per task, and the run manifest. So a client enumerates them with
//! `DescribeLogStreams`, reads them with `GetLogEvents` and reclaims them with
//! `DeleteLogStream`, through the service that owns them, and the run's own store holds only
//! WHAT HAS BEEN PUBLISHED so far ([`RunLogs`]).
//!
//! The write goes through the one vended-logs path this workspace delivers records on an
//! account's behalf through ([`::service_common::cloudwatch_logs`]), so a published run log
//! and `GetLogEvents` cannot disagree about it, and each record is stamped with the instant
//! it reports rather than with the instant the delivery was made.
//!
//! WHEN it is published is the clock's, exactly as a completed run's output objects are
//! ([`super::run_outputs`]): the group is owed from the moment a run that logs is accepted,
//! the run's own stream from the instant the run started, and the rest from the instant the
//! run stopped — each owed at that instant whether or not anybody called. The run's readers,
//! and the calls that reclaim a run, make the writes the clock already made due before they
//! report or remove the run, so nothing is published for work that has not happened and no
//! stream is reported that CloudWatch Logs does not hold.
//!
//! A run whose `logLevel` is [`RUN_LOG_LEVEL_OFF`] publishes NOTHING: the model's own
//! `RunLogLocation$manifestLogStream` says a run "might end without a value, for example,
//! when its log level is OFF", so a run with logging turned off has no stream to report and
//! none to enumerate.
//!
//! A run BATCH publishes one stream of its OWN in the same group
//! ([`run_batch_log_stream_name`]), carrying what the BATCH did — the submissions it made and
//! the state it came to rest in — as against what any one of its runs did. It is owed by the
//! batch's own steps and published the same way.

use ::smithy_server_runtime::OperationContext;

use super::{Run, RunTask};

/// The log group HealthOmics publishes every run's logs in.
///
/// One group for the whole service, under the `/aws/` prefix CloudWatch Logs reserves for
/// groups an AWS service publishes on an account's behalf.
pub const RUN_LOG_GROUP: &str = "/aws/omics/WorkflowLog";

/// The `RunLogLevel` value that turns a run's logging off, from the modelled enum
/// (`OFF | FATAL | ERROR | ALL`).
///
/// The one value for which no log stream is published at all; see this module's docs.
pub const RUN_LOG_LEVEL_OFF: &str = "OFF";

/// The name of the stream carrying the run's OWN events: the steps the run took.
pub fn run_log_stream_name(run_id: &str) -> String {
    format!("run/{run_id}")
}

/// The name of the stream carrying the ENGINE's account of the run: what performing the
/// run's workflow reported about the work, kept apart from the run's own events.
pub fn engine_log_stream_name(run_id: &str) -> String {
    format!("run/{run_id}/engine")
}

/// The name of the stream carrying the run MANIFEST: what the run and each of its tasks came
/// to, as one record each.
///
/// The manifest stream is named by the run's id AND its UUID, which is how the recorded
/// `logLocation$manifestLogStream` of a stopped run names it.
pub fn manifest_log_stream_name(run_id: &str, run_uuid: &str) -> String {
    format!("manifest/run/{run_id}/{run_uuid}")
}

/// The name of the stream carrying ONE task's own output: what that task's command wrote to
/// its two standard streams.
pub fn task_log_stream_name(run_id: &str, task_id: &str) -> String {
    format!("run/{run_id}/task/{task_id}")
}

/// The name of the stream carrying a run BATCH's own events: what the batch did, as against
/// what any one of its runs did.
pub fn run_batch_log_stream_name(batch_id: &str) -> String {
    format!("runBatch/{batch_id}")
}

/// The ARN of one stream of [`RUN_LOG_GROUP`], as CloudWatch Logs itself names it.
///
/// Built from the same `log-group:<group>:log-stream:<stream>` resource path the service that
/// HOLDS the stream reports for it, so the ARN a run reports and the ARN a describe of that
/// stream answers are one value.
pub fn log_stream_arn(region: &str, stream_name: &str) -> String {
    ::engine::emulator_arn(
        "logs",
        region,
        &format!("log-group:{RUN_LOG_GROUP}:log-stream:{stream_name}"),
    )
}

/// What of a run's — or a run batch's — logs CloudWatch Logs already holds, so nothing is
/// published twice and nothing is reported that was never published.
#[derive(Debug, Clone, Default)]
pub struct RunLogs {
    /// Whether the log group this service publishes into is there.
    pub group_published: bool,
    /// Whether the owner's own stream has been opened with the records of its start.
    pub started: bool,
    /// Whether everything a STOPPED run publishes is there: the rest of its own events, the
    /// engine's account, its tasks' streams and its manifest — and, for a batch, the records
    /// its settled state owes.
    pub settled: bool,
}

/// The `RunLogLocation` this run reports: the ARN of each stream that has been published for
/// it, and `None` for a run that has none.
///
/// Only a published stream is named: a stream CloudWatch Logs does not hold yet is not a
/// location a client could read, so it is omitted rather than predicted.
pub fn run_log_location(run: &Run, region: &str) -> Option<crate::ops::types::RunLogLocation> {
    if !run.logs.started {
        return None;
    }
    Some(crate::ops::types::RunLogLocation {
        run_log_stream: Some(log_stream_arn(region, &run_log_stream_name(&run.id))),
        engine_log_stream: run
            .logs
            .settled
            .then(|| log_stream_arn(region, &engine_log_stream_name(&run.id))),
        manifest_log_stream: run
            .logs
            .settled
            .then(|| log_stream_arn(region, &manifest_log_stream_name(&run.id, &run.uuid))),
    })
}

/// Whether this run publishes logs at all: every log level but [`RUN_LOG_LEVEL_OFF`] does.
fn publishes_logs(run: &Run) -> bool {
    run.log_level.as_deref() != Some(RUN_LOG_LEVEL_OFF)
}

/// Whose publication one owed write is: the run that owes it, or the run BATCH.
enum Owner {
    Run(String),
    Batch(String),
}

/// One owed publication: the records each stream is owed, and which step of its owner's own
/// logging it completes.
struct Owed {
    owner: Owner,
    /// `(stream name, records)` pairs, each record `(instant in epoch millis, text)`. Empty
    /// for an owner that owes only the GROUP.
    streams: Vec<(String, Vec<(i64, String)>)>,
    /// Whether this publication is the one the start owes ([`RunLogs::started`]) or the one
    /// the stop owes ([`RunLogs::settled`]).
    settles: bool,
}

/// Publish every run log the clock has already made due.
///
/// Called by the operations that READ a run or a batch, and by the ones that reclaim them,
/// before they report or remove anything: the records were owed from the instant the run's
/// own step fell due, so making them here is what puts a run's streams in CloudWatch Logs
/// before a client enumerates, reads or deletes them — including after the run's own record
/// is gone, because the streams belong to the service that holds them and a reclaimed run
/// does not take them with it.
///
/// Best effort, as every vended-logs delivery is: a group a client has since deleted, or a
/// write CloudWatch Logs refuses, leaves the publication owed and is not reported to the
/// caller being answered. No state guard is held across the calls into the service that owns
/// the group.
pub async fn deliver_due_run_logs<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let region = super::request_region(ctx.parts());
    let now_ms = super::now_epoch_millis();
    let owed: Vec<Owed> = {
        let mut store = state.lock();
        // The same settle every reader makes: a step that fell due while nobody was looking
        // is what the records below report, so they are planned off the settled records.
        store.settle(now_ms);
        store
            .runs
            .values()
            .filter_map(owed_of_run)
            .chain(store.run_batches.values().filter_map(owed_of_batch))
            .collect()
    };
    for owed in owed {
        let mut published = ::service_common::cloudwatch_logs::provisioned_over(
            ctx.callback(),
            &region,
            RUN_LOG_GROUP,
        )
        .await;
        for (stream, records) in &owed.streams {
            published &= ::service_common::cloudwatch_logs::delivered_stamped_over(
                ctx.callback(),
                &region,
                RUN_LOG_GROUP,
                stream,
                records,
            )
            .await;
        }
        if !published {
            continue;
        }
        let mut store = state.lock();
        let logs = match &owed.owner {
            Owner::Run(run_id) => store.run_mut(run_id).map(|run| &mut run.logs),
            Owner::Batch(batch_id) => store.run_batch_mut(batch_id).map(|batch| &mut batch.logs),
        };
        let Some(logs) = logs else {
            continue;
        };
        logs.group_published = true;
        if !owed.streams.is_empty() {
            logs.started = true;
            logs.settled |= owed.settles;
        }
    }
}

/// What `run` owes now, or `None` when it owes nothing.
///
/// At most one step is taken per call: a run that has already stopped by the time anything
/// looks at it publishes its start and its stop together, because both records carry the
/// instants they report and the stream holds them in that order either way.
fn owed_of_run(run: &Run) -> Option<Owed> {
    if !publishes_logs(run) {
        return None;
    }
    let stopped = run
        .stop_time_ms
        .filter(|_| super::is_terminal_run_status(&run.status));
    if let Some(stopped_at_ms) = stopped.filter(|_| !run.logs.settled) {
        return Some(Owed {
            owner: Owner::Run(run.id.clone()),
            streams: settled_streams(run, stopped_at_ms),
            settles: true,
        });
    }
    if let Some(started_at_ms) = run.start_time_ms.filter(|_| !run.logs.started) {
        return Some(Owed {
            owner: Owner::Run(run.id.clone()),
            streams: vec![(
                run_log_stream_name(&run.id),
                started_records(run, started_at_ms),
            )],
            settles: false,
        });
    }
    (!run.logs.group_published).then(|| Owed {
        owner: Owner::Run(run.id.clone()),
        streams: Vec::new(),
        settles: false,
    })
}

/// What the run BATCH `batch` owes now, or `None` when it owes nothing.
///
/// A batch has one stream of its own ([`run_batch_log_stream_name`]), carrying what the batch
/// did rather than what any one of its runs did: the submissions it made, each under the
/// outcome it got, and the state the batch came to rest in. Its two steps are the batch's
/// own — the instant its runs were submitted, and the instant it settled — and both are owed
/// at those instants whether or not anybody polled.
fn owed_of_batch(batch: &super::RunBatch) -> Option<Owed> {
    let stream = run_batch_log_stream_name(&batch.id);
    if batch.is_terminal() && !batch.logs.settled {
        let mut records = if batch.logs.started {
            Vec::new()
        } else {
            batch_submission_records(batch)
        };
        records.extend(batch_settled_records(batch));
        return Some(Owed {
            owner: Owner::Batch(batch.id.clone()),
            streams: vec![(stream, records)],
            settles: true,
        });
    }
    if batch.submitted_time_ms.is_some() && !batch.logs.started {
        return Some(Owed {
            owner: Owner::Batch(batch.id.clone()),
            streams: vec![(stream, batch_submission_records(batch))],
            settles: false,
        });
    }
    (!batch.logs.group_published).then(|| Owed {
        owner: Owner::Batch(batch.id.clone()),
        streams: Vec::new(),
        settles: false,
    })
}

/// The records a batch's own stream is owed for the SUBMISSIONS it made: one per run setting
/// it acted on, at the instant the submissions fell due.
fn batch_submission_records(batch: &super::RunBatch) -> Vec<(i64, String)> {
    let at_ms = batch.submitted_time_ms.unwrap_or(batch.creation_time_ms);
    let mut records = vec![(
        at_ms,
        format!(
            "Batch {} of workflow {} submitted {} of {} run(s).",
            batch.id,
            batch.workflow_id,
            batch.entries.len(),
            batch.total_runs
        ),
    )];
    for entry in &batch.entries {
        records.push((
            at_ms,
            match entry.run_id.as_deref() {
                Some(run_id) => format!(
                    "Run setting {} started run {} ({}).",
                    entry.run_setting_id, run_id, entry.start_status
                ),
                None => format!(
                    "Run setting {} started no run ({}): {}",
                    entry.run_setting_id,
                    entry.start_status,
                    entry
                        .submission_failure_message
                        .as_deref()
                        .unwrap_or_default()
                ),
            },
        ));
    }
    records
}

/// The records a batch's own stream is owed once the batch has SETTLED: the submission each
/// of its entries last reports, and the state the batch came to rest in.
fn batch_settled_records(batch: &super::RunBatch) -> Vec<(i64, String)> {
    let at_ms = batch
        .processed_time_ms
        .or(batch.failed_time_ms)
        .or(batch.submitted_time_ms)
        .unwrap_or(batch.creation_time_ms);
    let mut records = Vec::new();
    for entry in &batch.entries {
        if let Some(status) = entry.cancel_status.as_deref() {
            records.push((
                at_ms,
                format!(
                    "Run setting {} cancel submission: {status}.",
                    entry.run_setting_id
                ),
            ));
        }
    }
    if let Some(reason) = batch.failure_reason.as_deref() {
        records.push((at_ms, reason.to_string()));
    }
    records.push((
        at_ms,
        format!("Batch {} ended with status {}.", batch.id, batch.status),
    ));
    records
}

/// The records the run's own stream is owed from the instant the run STARTED: that it
/// started, and that each task it performs started with it.
fn started_records(run: &Run, started_at_ms: i64) -> Vec<(i64, String)> {
    let mut records = vec![(
        started_at_ms,
        format!(
            "Run {} of workflow {} entered status {}.",
            run.id, run.workflow_id, super::RUN_STATUS_RUNNING
        ),
    )];
    for task in run.execution.tasks.values() {
        records.push((
            started_at_ms,
            format!("Task {} ({}) started.", task.task_id, task.name),
        ));
    }
    records
}

/// Every stream a STOPPED run publishes, with the records each one carries.
///
/// A stream with no record of its own — a task whose command wrote nothing — is not opened:
/// there is nothing in it to read.
fn settled_streams(run: &Run, stopped_at_ms: i64) -> Vec<(String, Vec<(i64, String)>)> {
    let started_at_ms = run.start_time_ms.unwrap_or(run.creation_time_ms);
    let mut streams = Vec::new();

    // The run's OWN events: the start, when this publication carries it too, and then what
    // each task and the run itself came to.
    let mut events = if run.logs.started {
        Vec::new()
    } else {
        started_records(run, started_at_ms)
    };
    for task in run.execution.tasks.values() {
        events.push((
            stopped_at_ms,
            format!(
                "Task {} ({}) ended with status {}.",
                task.task_id,
                task.name,
                task.reported_status(&run.status)
            ),
        ));
    }
    events.push((
        stopped_at_ms,
        format!("Run {} ended with status {}.", run.id, run.status),
    ));
    if let Some(message) = run.status_message.as_deref() {
        events.push((stopped_at_ms, message.to_string()));
    }
    streams.push((run_log_stream_name(&run.id), events));

    // The ENGINE's account of carrying the run out: what the performance reported about the
    // work, and why it did not succeed when it did not.
    let mut engine = Vec::new();
    if let Some(message) = run.execution.status_message.as_deref() {
        engine.push((stopped_at_ms, message.to_string()));
    }
    if let Some(reason) = run.execution.failure_reason.as_deref() {
        engine.push((stopped_at_ms, reason.to_string()));
    }
    if engine.is_empty() {
        engine.push((
            stopped_at_ms,
            format!("The run ended with status {}.", run.status),
        ));
    }
    streams.push((engine_log_stream_name(&run.id), engine));

    // One stream per TASK, carrying what that task's command wrote to its standard streams.
    for task in run.execution.tasks.values() {
        if task.command_output.is_empty() {
            continue;
        }
        streams.push((
            task_log_stream_name(&run.id, &task.task_id),
            task.command_output
                .iter()
                .map(|line| (started_at_ms, line.clone()))
                .collect(),
        ));
    }

    // The MANIFEST: one record for the run, and one for each task it performed.
    let mut manifest = vec![(stopped_at_ms, run_manifest_record(run))];
    for task in run.execution.tasks.values() {
        manifest.push((stopped_at_ms, task_manifest_record(run, task)));
    }
    streams.push((manifest_log_stream_name(&run.id, &run.uuid), manifest));

    streams
}

/// The manifest record of the run itself: what the run was and what it came to, as the
/// members its own readers report them.
fn run_manifest_record(run: &Run) -> String {
    let mut document = ::serde_json::Map::new();
    document.insert("runId".to_string(), run.id.clone().into());
    document.insert("runArn".to_string(), run.arn.clone().into());
    document.insert("runUuid".to_string(), run.uuid.clone().into());
    document.insert("workflowId".to_string(), run.workflow_id.clone().into());
    document.insert("status".to_string(), run.status.clone().into());
    document.insert("outputUri".to_string(), run.run_output_uri.clone().into());
    document.insert(
        "creationTime".to_string(),
        instant_text(run.creation_time_ms).into(),
    );
    if let Some(name) = run.name.clone() {
        document.insert("name".to_string(), name.into());
    }
    if let Some(started_at_ms) = run.start_time_ms {
        document.insert("startTime".to_string(), instant_text(started_at_ms).into());
    }
    if let Some(stopped_at_ms) = run.stop_time_ms {
        document.insert("stopTime".to_string(), instant_text(stopped_at_ms).into());
    }
    if let Some(reason) = run.failure_reason.clone() {
        document.insert("failureReason".to_string(), reason.into());
    }
    document.insert(
        "taskCount".to_string(),
        ::serde_json::Value::from(run.execution.tasks.len()),
    );
    ::serde_json::Value::Object(document).to_string()
}

/// The manifest record of ONE task: what it was asked for and what it came to, as the task's
/// own readers report them.
fn task_manifest_record(run: &Run, task: &RunTask) -> String {
    let mut document = ::serde_json::Map::new();
    document.insert("runId".to_string(), run.id.clone().into());
    document.insert("taskId".to_string(), task.task_id.clone().into());
    document.insert("taskUuid".to_string(), task.uuid.clone().into());
    document.insert("name".to_string(), task.name.clone().into());
    document.insert(
        "status".to_string(),
        task.reported_status(&run.status).into(),
    );
    if let Some(cpus) = task.cpus {
        document.insert("cpus".to_string(), cpus.into());
    }
    if let Some(memory) = task.memory {
        document.insert("memory".to_string(), memory.into());
    }
    if let Some(gpus) = task.gpus {
        document.insert("gpus".to_string(), gpus.into());
    }
    if let Some(reason) = task.failure_reason.clone() {
        document.insert("failureReason".to_string(), reason.into());
    }
    ::serde_json::Value::Object(document).to_string()
}

/// One instant as a manifest record spells it: the same RFC 3339 text every timestamp member
/// of this API is carried as, so a manifest and a read of the resource agree.
fn instant_text(millis: i64) -> String {
    ::service_common::date_time_json::date_time_text(&super::timestamp(millis))
        .unwrap_or_default()
}
