// SPDX-License-Identifier: CC0-1.0

//! The INGESTION a domain performs from Amazon S3: the one-time bulk ingestion an ingestion
//! JOB carries out, the continuously running ingestion STREAM, and the records both of them
//! are reported from.
//!
//! This module holds the RECORDS and the rules every one of the ingestion handlers reads
//! them by — the ids and ARNs they are addressed by, the statuses they rest in, the refusals
//! they are answered with, the bounds the store is kept within, and the one projection each
//! read path reports. The WORK is [`super::ingestion_worker`]'s: the objects an ingestion
//! lists and reads in Amazon S3, and the documents it writes into the domain's own index.
//! Nothing here recomputes a count from a request — the statistics a record reports are the
//! objects that worker really handled.
//!
//! What a reader of one of these records sees is therefore only ever what has already
//! happened: `CreateIngestionJob` and `CreateIngestionStream` answer with the record in a
//! non-terminal status while the ingestion is still owed, the task moves it as it provisions
//! and ingests, and the CLOCK owes it the one move a stop starts ([`IngestionPhase`]) — a
//! cancelled job coming to rest and a released stream reaching the status a deleted stream
//! rests in.
//!
//! A record that has reached a status it never leaves stays addressable — a completed job is
//! read back for its outcome, and no operation of this API releases one — so what bounds the
//! store is a COUNT ([`INGESTION_HISTORY`]), released oldest first by the next create,
//! exactly as a deleted cross-cluster connection's record is.

use super::*;

use crate::ops::types::{
    IngestionIssue, IngestionJobDetail, IngestionJobSource, IngestionJobSummary,
    IngestionS3Statistics, IngestionStatistics, IngestionStreamDetail, IngestionStreamSource,
    IngestionStreamSummary,
};

/// `IngestionStreamStatus`'s `CREATING`: the ingestion stream is being created.
pub const INGESTION_STREAM_STATUS_CREATING: &str = "CREATING";
/// `IngestionStreamStatus`'s `ACTIVE`: the ingestion stream is running.
pub const INGESTION_STREAM_STATUS_ACTIVE: &str = "ACTIVE";
/// `IngestionStreamStatus`'s `DELETING`: the ingestion stream is being deleted.
pub const INGESTION_STREAM_STATUS_DELETING: &str = "DELETING";
/// `IngestionStreamStatus`'s `DELETED`: the ingestion stream was deleted.
pub const INGESTION_STREAM_STATUS_DELETED: &str = "DELETED";
/// `IngestionStreamStatus`'s `CREATE_FAILED`: the stream could not be created.
pub const INGESTION_STREAM_STATUS_CREATE_FAILED: &str = "CREATE_FAILED";
/// `IngestionStreamStatus`'s `DELETE_FAILED`: the stream could not be deleted.
pub const INGESTION_STREAM_STATUS_DELETE_FAILED: &str = "DELETE_FAILED";

/// `IngestionJobStatus`'s `CREATING`: the ingestion job is being created.
pub const INGESTION_JOB_STATUS_CREATING: &str = "CREATING";
/// `IngestionJobStatus`'s `ACTIVE`: the ingestion job is running.
pub const INGESTION_JOB_STATUS_ACTIVE: &str = "ACTIVE";
/// `IngestionJobStatus`'s `COMPLETED`: the job finished processing the source.
pub const INGESTION_JOB_STATUS_COMPLETED: &str = "COMPLETED";
/// `IngestionJobStatus`'s `CANCELLING`: the job is being cancelled.
pub const INGESTION_JOB_STATUS_CANCELLING: &str = "CANCELLING";
/// `IngestionJobStatus`'s `CANCELLED`: the job was cancelled.
pub const INGESTION_JOB_STATUS_CANCELLED: &str = "CANCELLED";
/// `IngestionJobStatus`'s `FAILED`: the job stopped because of an error.
pub const INGESTION_JOB_STATUS_FAILED: &str = "FAILED";
/// `IngestionJobStatus`'s `CREATE_FAILED`: the job could not be created.
pub const INGESTION_JOB_STATUS_CREATE_FAILED: &str = "CREATE_FAILED";
/// `IngestionJobStatus`'s `CANCEL_FAILED`: the job could not be cancelled.
pub const INGESTION_JOB_STATUS_CANCEL_FAILED: &str = "CANCEL_FAILED";

/// `IngestionState`'s `STARTING`: the ingestion is preparing to process the source.
pub const INGESTION_STATE_STARTING: &str = "STARTING";
/// `IngestionState`'s `SCANNING`: the ingestion is listing the objects of its source.
pub const INGESTION_STATE_SCANNING: &str = "SCANNING";
/// `IngestionState`'s `INGESTION_IN_PROGRESS`: the ingestion is indexing documents.
pub const INGESTION_STATE_IN_PROGRESS: &str = "INGESTION_IN_PROGRESS";
/// `IngestionState`'s `INGESTION_COMPLETE`: everything received so far is indexed.
pub const INGESTION_STATE_COMPLETE: &str = "INGESTION_COMPLETE";
/// `IngestionState`'s `STOPPED`: processing stopped, the ingestion having been cancelled or
/// deleted.
pub const INGESTION_STATE_STOPPED: &str = "STOPPED";
/// `IngestionState`'s `FAILED`: processing stopped because of an error.
pub const INGESTION_STATE_FAILED: &str = "FAILED";

/// `IngestionIssueCode`'s `SOURCE_RESOURCE_NOT_FOUND`: the Amazon S3 source the ingestion
/// was to read does not exist.
pub const INGESTION_ISSUE_SOURCE_NOT_FOUND: &str = "SOURCE_RESOURCE_NOT_FOUND";
/// `IngestionIssueCode`'s `SOURCE_ACCESS_DENIED`: reading that source is not permitted.
pub const INGESTION_ISSUE_SOURCE_ACCESS_DENIED: &str = "SOURCE_ACCESS_DENIED";
/// `IngestionIssueCode`'s `DESTINATION_RESOURCE_NOT_FOUND`: the domain the ingestion writes
/// into is not there to write into.
pub const INGESTION_ISSUE_DESTINATION_NOT_FOUND: &str = "DESTINATION_RESOURCE_NOT_FOUND";

/// `IngestionInitialScan`'s `ENABLED`: the stream scans the objects a bucket ALREADY holds
/// before it processes event notifications. A bucket configuration naming anything else —
/// `DISABLED`, or no value at all — asks for no scan, since what the member turns on is that
/// one-time scan ("specifies whether to perform a one-time scan of the objects that already
/// exist in the bucket").
pub const INGESTION_INITIAL_SCAN_ENABLED: &str = "ENABLED";

/// The statuses an ingestion JOB comes to rest in and never leaves.
///
/// What makes a record HISTORY rather than work in flight: a cancel is refused on one of
/// these, a create counts none of them against the live quota, and the oldest of them is
/// what a create releases to make room ([`INGESTION_HISTORY`]).
pub const TERMINAL_JOB_STATUSES: [&str; 5] = [
    INGESTION_JOB_STATUS_COMPLETED,
    INGESTION_JOB_STATUS_CANCELLED,
    INGESTION_JOB_STATUS_FAILED,
    INGESTION_JOB_STATUS_CREATE_FAILED,
    INGESTION_JOB_STATUS_CANCEL_FAILED,
];

/// The statuses an ingestion STREAM comes to rest in and never leaves.
///
/// `ACTIVE` is not one of them: a stream runs until it is deleted, so it counts as work in
/// flight for as long as it is there. See [`TERMINAL_JOB_STATUSES`].
pub const TERMINAL_STREAM_STATUSES: [&str; 3] = [
    INGESTION_STREAM_STATUS_DELETED,
    INGESTION_STREAM_STATUS_CREATE_FAILED,
    INGESTION_STREAM_STATUS_DELETE_FAILED,
];

/// How long the move a STOP starts takes to fall due: a cancelled job coming to rest, and a
/// released stream reaching the status a deleted stream rests in.
///
/// The same reasoning as every other span this emulator chooses ([`VPC_ENDPOINT_CHANGE`]):
/// AWS takes as long as the work takes, the emulator picks a span, and it is deliberately
/// NOT zero, so a caller that reads the ingestion straight after the call that stopped it
/// still observes the transient status. The due instant is stored on the record and
/// materialised by whichever later call reads it — nothing sleeps.
pub const INGESTION_STOP: Duration = Duration::from_secs(3);

/// How many ingestions ONE domain holds that have not come to rest — streams it is running
/// and jobs still in flight — before a create is refused with the modelled
/// `LimitExceededException`.
///
/// Like [`DATA_SOURCE_QUOTA`] this is the emulator's OWN bound on the store rather than a
/// Service Quotas value, and it is what stops a caller looping with fresh names from growing
/// the state (and a listing's answer) without end.
pub const INGESTION_IN_FLIGHT_QUOTA: usize = 10;

/// How many of one domain's ingestion records that HAVE come to rest are kept, oldest
/// released first.
///
/// A finished job and a deleted stream stay addressable rather than being taken out on a
/// timer — a caller reads a completed job back for its outcome, and there is no operation
/// that releases a job at all — so what bounds the store is a COUNT, applied by the next
/// create ([`Domain::trim_ingestion_history`]). The same rule a deleted cross-cluster
/// connection's record is bounded by ([`CONNECTION_HISTORY`]).
pub const INGESTION_HISTORY: usize = 10;

/// The number of characters an ingestion's identifier carries.
///
/// `IngestionStreamId` and `IngestionJobId` are both `@length(min: 20, max: 64)` with
/// pattern `^[a-z0-9]+$` — an opaque lowercase token — so the whole id is a DRAWN token
/// ([`super::store::drawn_id`]) at the shortest width that satisfies the minimum: it is
/// drawn FOR the ingestion rather than rendered from how many the domain has minted, so the
/// first ingestion of a fresh domain is not addressed by a constant and the ARN built over
/// it addresses that one ingestion alone.
pub const INGESTION_ID_LEN: u32 = 20;

/// The largest page either ingestion listing answers with.
///
/// `MaxResults` is "the maximum number of results to return. Valid values are 1 to 100. If
/// you don't specify a value, the default is 100", so this is both the ceiling and what a
/// request that names no page size gets.
pub const INGESTION_PAGE_MAX: usize = 100;

/// Processing statistics for an ingestion, as the worker COUNTS them while it does the work.
///
/// Held as the three counts rather than as the modelled container, so the one place that
/// performs an ingestion is the one place that produces them, and [`Self::to_statistics`] is
/// the single projection both read paths report them through.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IngestionCounts {
    /// `IngestionS3Statistics$ObjectsDiscovered`: how many objects the source held.
    pub discovered: i64,
    /// `IngestionS3Statistics$ObjectsIngested`: how many of them the index took.
    pub ingested: i64,
    /// `IngestionS3Statistics$ObjectsFailed`: how many of them it refused.
    pub failed: i64,
}

impl IngestionCounts {
    /// Add one ingestion round's outcome to these counts: a stream ingests round after
    /// round, so what it reports is the sum of the work it has done.
    pub fn add(&mut self, round: IngestionCounts) {
        self.discovered = self.discovered.saturating_add(round.discovered);
        self.ingested = self.ingested.saturating_add(round.ingested);
        self.failed = self.failed.saturating_add(round.failed);
    }

    /// Whether this round accounted for nothing at all, so there is nothing to record.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.discovered == 0 && self.ingested == 0 && self.failed == 0
    }

    /// These counts as the modelled `IngestionStatistics` both read paths report.
    #[must_use]
    pub fn to_statistics(self) -> IngestionStatistics {
        IngestionStatistics {
            s3: Some(IngestionS3Statistics {
                objects_discovered: Some(self.discovered),
                objects_ingested: Some(self.ingested),
                objects_failed: Some(self.failed),
            }),
        }
    }
}

/// The move the clock owes an ingestion a STOP was asked of: where the record comes to rest,
/// and when.
///
/// The ingestion mirror of [`OwedStatus`], carrying the second half of an ingestion's
/// position — its `IngestionState`. Only a stop is owed this way: every other move of an
/// ingestion is one the work itself makes ([`super::ingestion_worker`]).
#[derive(Debug, Clone)]
pub struct IngestionPhase {
    /// The `IngestionStreamStatus`/`IngestionJobStatus` value the record moves to.
    pub status: String,
    /// The `IngestionState` value it moves to.
    pub state: String,
    /// The instant the move falls due.
    pub due: SystemTime,
}

/// Where an ingestion stands: its lifecycle status, its processing state, what it has
/// processed so far, and the one move a stop still owes it.
///
/// Shared by both kinds, because both are reported with exactly these members: the two
/// records differ in what they ingest FROM, not in how their progress is reported, so one
/// settling rule serves them and a stream and a job cannot drift apart over what a stop
/// does.
#[derive(Debug, Clone)]
pub struct IngestionProgress {
    /// The current lifecycle status.
    pub status: String,
    /// The current processing state.
    pub state: String,
    /// What the ingestion has accounted for so far.
    pub statistics: IngestionCounts,
    /// Why the ingestion reached a terminal failure state, where it has.
    pub failure_reasons: Vec<IngestionIssue>,
    /// Operational issues that currently affect the ingestion — "alerts are cleared when the
    /// issue is resolved".
    pub active_alerts: Vec<IngestionIssue>,
    /// The move a stop owes this ingestion, if one is outstanding.
    pub owed: Option<IngestionPhase>,
    /// The instant of the last move or change.
    pub updated_at: SystemTime,
}

impl IngestionProgress {
    /// Where a created ingestion starts: it is being created, preparing to process its
    /// source, and has accounted for nothing yet.
    #[must_use]
    pub fn created(status: &str, now: SystemTime) -> Self {
        Self {
            status: status.to_string(),
            state: INGESTION_STATE_STARTING.to_string(),
            statistics: IngestionCounts::default(),
            failure_reasons: Vec::new(),
            active_alerts: Vec::new(),
            owed: None,
            updated_at: now,
        }
    }

    /// Materialise the move a stop owes this ingestion, if `now` is past its due instant.
    ///
    /// This is the only write a reporting operation makes, and it writes only what was
    /// already owed at the same instant had nobody called — which is why `updated_at` is
    /// stamped with the instant the move fell DUE rather than with the instant of the call
    /// that happened to observe it.
    pub fn settle(&mut self, now: SystemTime) {
        let Some(phase) = self.owed.take_if(|phase| now >= phase.due) else {
            return;
        };
        self.status = phase.status;
        self.state = phase.state;
        self.updated_at = phase.due;
    }

    /// Whether this ingestion has come to rest in one of `terminal` — read AFTER
    /// [`Self::settle`], so a move that has merely fallen due is already in.
    #[must_use]
    pub fn at_rest(&self, terminal: &[&str]) -> bool {
        terminal.contains(&self.status.as_str())
    }

    /// Stop this ingestion: the record takes the status the stop starts and stops
    /// processing, and the clock owes it the status it comes to rest in once the span has
    /// passed.
    pub fn stop(&mut self, stopping: &str, stopped: &str, now: SystemTime) {
        self.status = stopping.to_string();
        self.state = INGESTION_STATE_STOPPED.to_string();
        self.updated_at = now;
        self.owed = Some(IngestionPhase {
            status: stopped.to_string(),
            state: INGESTION_STATE_STOPPED.to_string(),
            due: now + INGESTION_STOP,
        });
    }

    /// Move this ingestion to `status` in `state`, as the work it is doing has reached it.
    pub fn reached(&mut self, status: &str, state: &str, now: SystemTime) {
        self.status = status.to_string();
        self.state = state.to_string();
        self.updated_at = now;
    }

    /// Record a terminal failure: the ingestion stopped because of `issue`.
    pub fn failed(&mut self, status: &str, issue: IngestionIssue, now: SystemTime) {
        self.status = status.to_string();
        self.state = INGESTION_STATE_FAILED.to_string();
        self.failure_reasons = vec![issue];
        self.updated_at = now;
    }
}

/// The issue `code` names, as the record reports it.
#[must_use]
pub fn ingestion_issue(code: &str, message: String) -> IngestionIssue {
    IngestionIssue {
        code: Some(code.to_string()),
        message: Some(message),
    }
}

/// One ingestion stream of a domain, as this emulator persists it.
#[derive(Debug, Clone)]
pub struct IngestionStreamRecord {
    /// `IngestionStreamDetail$IngestionStreamId`: unique per stream, so it IS the key the
    /// domain holds the record under.
    pub ingestion_stream_id: String,
    /// `IngestionStreamDetail$Arn`.
    pub arn: String,
    /// `IngestionStreamDetail$DomainArn`.
    pub domain_arn: String,
    /// `IngestionStreamDetail$DomainName`.
    pub domain_name: String,
    /// `IngestionStreamDetail$IngestionStreamName`: unique within the domain.
    pub ingestion_stream_name: String,
    /// `IngestionStreamDetail$IndexName`.
    pub index_name: String,
    /// `IngestionStreamDetail$FailureIndexName`.
    pub failure_index_name: Option<String>,
    /// `IngestionStreamDetail$Source`, stored as the modelled shape the read paths report
    /// rather than as a second mirror of its members.
    pub source: IngestionStreamSource,
    /// `IngestionStreamDetail$RoleArn`.
    pub role_arn: String,
    /// The resource tags the create attached to the stream.
    pub tags: TagSet,
    /// `IngestionStreamDetail$CreatedAt`.
    pub created_at: SystemTime,
    /// The place in this domain's ingestion history the record took, which is what lets the
    /// history release the oldest record first.
    pub sequence: u64,
    /// Where the stream stands.
    pub progress: IngestionProgress,
}

impl IngestionStreamRecord {
    /// Materialise the move a stop owes this stream. See [`IngestionProgress::settle`].
    pub fn settle(&mut self, now: SystemTime) {
        self.progress.settle(now);
    }

    /// Whether this stream is still work the domain is doing, as against a record of a
    /// stream that has come to rest ([`TERMINAL_STREAM_STATUSES`]).
    #[must_use]
    pub fn live(&self) -> bool {
        !self.progress.at_rest(&TERMINAL_STREAM_STATUSES)
    }

    /// Whether this stream is one the worker still ingests for: only a stream that is
    /// `ACTIVE` or still being created is, so a released one stops the task that serves it.
    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(
            self.progress.status.as_str(),
            INGESTION_STREAM_STATUS_ACTIVE | INGESTION_STREAM_STATUS_CREATING
        )
    }

    /// Release this stream: it stops processing and the clock owes it the status a deleted
    /// stream rests in.
    pub fn begin_delete(&mut self, now: SystemTime) {
        self.progress.stop(
            INGESTION_STREAM_STATUS_DELETING,
            INGESTION_STREAM_STATUS_DELETED,
            now,
        );
    }

    /// This record as `IngestionStreamDetail` — the shape `CreateIngestionStream` answers
    /// with and `GetIngestionStream` reports, so a create's answer and a later read of the
    /// stream cannot disagree.
    #[must_use]
    pub fn to_detail(&self) -> IngestionStreamDetail {
        IngestionStreamDetail {
            ingestion_stream_id: Some(self.ingestion_stream_id.clone()),
            arn: Some(self.arn.clone()),
            domain_arn: Some(self.domain_arn.clone()),
            domain_name: Some(self.domain_name.clone()),
            ingestion_stream_name: Some(self.ingestion_stream_name.clone()),
            index_name: Some(self.index_name.clone()),
            failure_index_name: self.failure_index_name.clone(),
            source: Some(self.source.clone()),
            role_arn: Some(self.role_arn.clone()),
            status: Some(self.progress.status.clone()),
            created_at: Some(datetime(self.created_at)),
            updated_at: Some(datetime(self.progress.updated_at)),
            state: Some(self.progress.state.clone()),
            statistics: Some(self.progress.statistics.to_statistics()),
            failure_reasons: Some(self.progress.failure_reasons.clone()),
            active_alerts: Some(self.progress.active_alerts.clone()),
        }
    }

    /// This record as `IngestionStreamSummary` — the row `ListIngestionStreams` pages
    /// through: the same record as [`Self::to_detail`] without the members the model's
    /// summary declares none for.
    #[must_use]
    pub fn to_summary(&self) -> IngestionStreamSummary {
        IngestionStreamSummary {
            ingestion_stream_id: Some(self.ingestion_stream_id.clone()),
            arn: Some(self.arn.clone()),
            ingestion_stream_name: Some(self.ingestion_stream_name.clone()),
            index_name: Some(self.index_name.clone()),
            status: Some(self.progress.status.clone()),
            created_at: Some(datetime(self.created_at)),
            updated_at: Some(datetime(self.progress.updated_at)),
        }
    }
}

/// One ingestion job of a domain, as this emulator persists it.
#[derive(Debug, Clone)]
pub struct IngestionJobRecord {
    /// `IngestionJobDetail$IngestionJobId`: unique per job, so it IS the key the domain
    /// holds the record under.
    pub ingestion_job_id: String,
    /// `IngestionJobDetail$Arn`.
    pub arn: String,
    /// `IngestionJobDetail$DomainArn`.
    pub domain_arn: String,
    /// `IngestionJobDetail$DomainName`.
    pub domain_name: String,
    /// `IngestionJobDetail$IngestionJobName`: unique within the domain.
    pub ingestion_job_name: String,
    /// `IngestionJobDetail$IndexName`.
    pub index_name: String,
    /// `IngestionJobDetail$FailureIndexName`.
    pub failure_index_name: Option<String>,
    /// `IngestionJobDetail$Source`.
    pub source: IngestionJobSource,
    /// The principal the job's own writes are the cluster's verdict on.
    ///
    /// A job declares no role of its own — the model carries none — so the identity it
    /// writes as is the caller that asked for it, resolved by the create. Held because the
    /// write happens after that call has returned ([`super::ingestion_worker`]) and is
    /// reported by no read path: what it decides is the verdict a domain with fine-grained
    /// access control takes on the write ([`super::fgac`]).
    pub writer_arn: String,
    /// The resource tags the create attached to the job.
    pub tags: TagSet,
    /// `IngestionJobDetail$CreatedAt`.
    pub created_at: SystemTime,
    /// See [`IngestionStreamRecord::sequence`].
    pub sequence: u64,
    /// Where the job stands.
    pub progress: IngestionProgress,
}

impl IngestionJobRecord {
    /// Materialise the move a stop owes this job. See [`IngestionProgress::settle`].
    pub fn settle(&mut self, now: SystemTime) {
        self.progress.settle(now);
    }

    /// Whether this job is still work the domain is doing, as against a record of one that
    /// has come to rest ([`TERMINAL_JOB_STATUSES`]).
    #[must_use]
    pub fn live(&self) -> bool {
        !self.progress.at_rest(&TERMINAL_JOB_STATUSES)
    }

    /// Whether this job's ingestion has been stopped or has already finished, so the worker
    /// writes nothing further on it.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        !self.live()
            || matches!(
                self.progress.status.as_str(),
                INGESTION_JOB_STATUS_CANCELLING
            )
    }

    /// Cancel this job: it stops processing and the clock owes it the cancelled status.
    /// "Documents that were already indexed before the cancellation remain in the index", so
    /// nothing written is taken back and the counts it reported stand.
    pub fn begin_cancel(&mut self, now: SystemTime) {
        self.progress.stop(
            INGESTION_JOB_STATUS_CANCELLING,
            INGESTION_JOB_STATUS_CANCELLED,
            now,
        );
    }

    /// This record as `IngestionJobDetail` — the shape `CreateIngestionJob` answers with and
    /// `GetIngestionJob` reports.
    #[must_use]
    pub fn to_detail(&self) -> IngestionJobDetail {
        IngestionJobDetail {
            ingestion_job_id: Some(self.ingestion_job_id.clone()),
            arn: Some(self.arn.clone()),
            domain_arn: Some(self.domain_arn.clone()),
            domain_name: Some(self.domain_name.clone()),
            ingestion_job_name: Some(self.ingestion_job_name.clone()),
            index_name: Some(self.index_name.clone()),
            failure_index_name: self.failure_index_name.clone(),
            source: Some(self.source.clone()),
            status: Some(self.progress.status.clone()),
            created_at: Some(datetime(self.created_at)),
            updated_at: Some(datetime(self.progress.updated_at)),
            state: Some(self.progress.state.clone()),
            statistics: Some(self.progress.statistics.to_statistics()),
            failure_reasons: Some(self.progress.failure_reasons.clone()),
            active_alerts: Some(self.progress.active_alerts.clone()),
        }
    }

    /// This record as `IngestionJobSummary` — the row `ListIngestionJobs` pages through.
    #[must_use]
    pub fn to_summary(&self) -> IngestionJobSummary {
        IngestionJobSummary {
            ingestion_job_id: Some(self.ingestion_job_id.clone()),
            arn: Some(self.arn.clone()),
            ingestion_job_name: Some(self.ingestion_job_name.clone()),
            index_name: Some(self.index_name.clone()),
            status: Some(self.progress.status.clone()),
            created_at: Some(datetime(self.created_at)),
            updated_at: Some(datetime(self.progress.updated_at)),
        }
    }
}

/// An ingestion stream's ARN:
/// `arn:aws:es:<region>:<account-id>:domain/<domain-name>/ingestion-stream/<id>`.
///
/// Built over the engine's one ARN builder, so only the service token and the resource are
/// stated here — the form `IngestionStreamArn`'s own pattern declares.
#[must_use]
pub fn ingestion_stream_arn(domain_name: &str, id: &str, region: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("domain/{domain_name}/ingestion-stream/{id}"),
    )
}

/// An ingestion job's ARN:
/// `arn:aws:es:<region>:<account-id>:domain/<domain-name>/ingestion-job/<id>`, the form
/// `IngestionJobArn`'s own pattern declares. See [`ingestion_stream_arn`].
#[must_use]
pub fn ingestion_job_arn(domain_name: &str, id: &str, region: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("domain/{domain_name}/ingestion-job/{id}"),
    )
}

/// The `ResourceNotFoundException` payload for an id that addresses no ingestion stream of a
/// domain — one this service never minted, or one the domain's history has since released.
///
/// The id the request carried is what fills the message, so a caller naming several is told
/// which could not be resolved.
pub fn ingestion_stream_not_found(ingestion_stream_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!(
            "Ingestion stream {ingestion_stream_id} does not exist"
        )),
    }
}

/// The `ResourceNotFoundException` payload for an id that addresses no ingestion job of a
/// domain. See [`ingestion_stream_not_found`].
pub fn ingestion_job_not_found(ingestion_job_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("Ingestion job {ingestion_job_id} does not exist")),
    }
}

/// The `ConflictException` payload for a create whose name the domain already holds an
/// ingestion stream under.
///
/// "The name must be unique within the domain", so a second create under one name asks for a
/// second stream the domain could not tell apart: the existing record stays exactly as it is
/// and the call is refused.
pub fn ingestion_stream_name_taken(name: &str, domain_name: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Ingestion stream {name} already exists in domain {domain_name}"
        )),
    }
}

/// The `ConflictException` payload for a create whose name the domain already holds an
/// ingestion job under. See [`ingestion_stream_name_taken`].
pub fn ingestion_job_name_taken(name: &str, domain_name: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Ingestion job {name} already exists in domain {domain_name}"
        )),
    }
}

/// The `ConflictException` payload for a cancel asked of a job that is not running.
///
/// `CancelIngestionJob` "cancels an IN-PROGRESS ingestion job", so a job that has already
/// come to rest — completed, cancelled or failed — offers nothing to cancel: the refusal
/// names the status the job is actually in, so a caller can tell a cancellation already
/// taken from one the job never needed.
pub fn ingestion_job_not_cancellable(ingestion_job_id: &str, status: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Ingestion job {ingestion_job_id} is in {status} status and cannot be cancelled"
        )),
    }
}

/// The `LimitExceededException` payload for a create past what one domain may have running.
pub fn too_many_ingestions(domain_name: &str) -> LimitExceededException {
    LimitExceededException {
        message: Some(format!(
            "Domain {domain_name} already holds the maximum of {INGESTION_IN_FLIGHT_QUOTA} \
             ingestion streams and jobs that have not finished"
        )),
    }
}

/// The refusal an ingestion create answers a domain whose CLUSTER is not up yet with, or
/// `None` for a domain whose cluster is.
///
/// An ingestion INDEXES documents into the domain's own cluster, so a domain whose nodes are
/// still being provisioned ([`Domain::cluster_is_up`]) has nothing that could take the work.
/// That is a failure of the dependency the call is served by rather than a verdict on the
/// request, so it is answered on `DependencyFailureException` with the service's one
/// dependency sentence ([`domain_unavailable`]) — which is also why a caller may retry it.
#[must_use]
pub fn ingestion_cluster_refusal(domain: &Domain) -> Option<DependencyFailureException> {
    (!domain.cluster_is_up()).then(domain_unavailable)
}

/// Where a page of an ingestion listing starts and ends, and the token the answer hands out
/// — or `None` where `next_token` names no place in `ids`.
///
/// BOTH ingestion listings go through this, so they cannot drift over what a page holds or
/// over what a token sent to them means. `ids` is the set in the order the caller reports
/// it, which is what makes a token a PLACE in the set rather than an offset a later create
/// would have shifted. The EMPTY token means the start of the set, exactly as naming no
/// token does; a token naming nothing in the set is left for the caller to word, which is
/// the modelled `ValidationException` both listings answer it with ([`invalid_next_token`]).
///
/// A request that names no `MaxResults` gets the largest page the operation publishes ("if
/// you don't specify a value, the default is 100"), and every value that reaches here is
/// within `1..=100`, the member's own `@range` having refused the rest at the request
/// boundary.
#[must_use]
pub fn ingestion_page(
    ids: &[String],
    next_token: Option<&str>,
    max_results: Option<i32>,
) -> Option<(usize, usize, Option<String>)> {
    let start = match next_token.filter(|token| !token.is_empty()) {
        None => 0,
        Some(token) => ids.iter().position(|id| id == token)?,
    };
    let page = match max_results.and_then(|size| usize::try_from(size).ok()) {
        None | Some(0) => INGESTION_PAGE_MAX,
        Some(size) => size.min(INGESTION_PAGE_MAX),
    };
    let end = start.saturating_add(page).min(ids.len());
    Some((start, end, ids.get(end).cloned()))
}

impl Domain {
    /// Materialise the move a stop owes each of this domain's ingestions, for a caller about
    /// to report on any of them.
    ///
    /// Called from [`Domain::settle`], so every read that resolves a domain reports its
    /// ingestions as they stand at that instant, whichever operation asked.
    pub fn settle_ingestion(&mut self, now: SystemTime) {
        for stream in self.ingestion_streams.values_mut() {
            stream.settle(now);
        }
        for job in self.ingestion_jobs.values_mut() {
            job.settle(now);
        }
    }

    /// Mint the identifier an ingestion of this domain is addressed by, so no two of them
    /// share one — streams and jobs alike, since both are drawn from the one space of opaque
    /// lowercase tokens ([`INGESTION_ID_LEN`]).
    #[must_use]
    pub fn mint_ingestion_id(&self) -> String {
        super::store::drawn_id(INGESTION_ID_LEN, str::to_string, |id| {
            self.ingestion_streams.contains_key(id) || self.ingestion_jobs.contains_key(id)
        })
    }

    /// The place in this domain's ingestion history the next record takes: the order it was
    /// minted in, which is what lets the history release the oldest first.
    pub fn next_ingestion_sequence(&mut self) -> u64 {
        self.ingestion_seq = self.ingestion_seq.wrapping_add(1);
        self.ingestion_seq
    }

    /// How many ingestions of this domain have not come to rest — what
    /// [`INGESTION_IN_FLIGHT_QUOTA`] bounds.
    #[must_use]
    pub fn ingestions_in_flight(&self) -> usize {
        self.ingestion_streams
            .values()
            .filter(|stream| stream.live())
            .count()
            + self.ingestion_jobs.values().filter(|job| job.live()).count()
    }

    /// The ingestion stream of this domain named `name`, or `None` where it holds none —
    /// including where one it HELD under that name has come to rest, which frees the name
    /// for a new stream.
    #[must_use]
    pub fn ingestion_stream_named(&self, name: &str) -> Option<&IngestionStreamRecord> {
        self.ingestion_streams
            .values()
            .find(|stream| stream.ingestion_stream_name == name && stream.live())
    }

    /// The ingestion job of this domain named `name`. See [`Self::ingestion_stream_named`].
    #[must_use]
    pub fn ingestion_job_named(&self, name: &str) -> Option<&IngestionJobRecord> {
        self.ingestion_jobs
            .values()
            .find(|job| job.ingestion_job_name == name && job.live())
    }

    /// This domain's ingestion streams in the order they were created, oldest first — the
    /// order `ListIngestionStreams` reports them in, so the same request reports the same
    /// order twice and a page token names a place in the set.
    #[must_use]
    pub fn ingestion_streams_in_creation_order(&self) -> Vec<&IngestionStreamRecord> {
        let mut ordered: Vec<&IngestionStreamRecord> = self.ingestion_streams.values().collect();
        ordered.sort_by_key(|stream| stream.sequence);
        ordered
    }

    /// This domain's ingestion jobs in the order they were created, oldest first. See
    /// [`Self::ingestion_streams_in_creation_order`].
    #[must_use]
    pub fn ingestion_jobs_in_creation_order(&self) -> Vec<&IngestionJobRecord> {
        let mut ordered: Vec<&IngestionJobRecord> = self.ingestion_jobs.values().collect();
        ordered.sort_by_key(|job| job.sequence);
        ordered
    }

    /// Keep the records of this domain's ingestions that have come to rest within
    /// [`INGESTION_HISTORY`], releasing the oldest first.
    ///
    /// Such a record stays addressable rather than being taken out on a timer, so what
    /// bounds the store is a COUNT: past the cap the oldest of them is released, which is
    /// the only thing that releases one. Called where the store GROWS — a create — so the
    /// cap is applied before another record is added and the set cannot grow with the number
    /// of ingestions a caller starts and finishes.
    pub fn trim_ingestion_history(&mut self) {
        let mut at_rest: Vec<(u64, bool, String)> = self
            .ingestion_streams
            .values()
            .filter(|stream| !stream.live())
            .map(|stream| (stream.sequence, true, stream.ingestion_stream_id.clone()))
            .chain(
                self.ingestion_jobs
                    .values()
                    .filter(|job| !job.live())
                    .map(|job| (job.sequence, false, job.ingestion_job_id.clone())),
            )
            .collect();
        if at_rest.len() <= INGESTION_HISTORY {
            return;
        }
        at_rest.sort_unstable();
        let over = at_rest.len() - INGESTION_HISTORY;
        for (_, is_stream, id) in at_rest.into_iter().take(over) {
            if is_stream {
                self.ingestion_streams.remove(&id);
            } else {
                self.ingestion_jobs.remove(&id);
            }
        }
    }
}

impl ComAmazonawsOpensearchAmazonopensearchserviceState {
    /// Hold the task that performs the ingestion the record `id` owes, so it stays abortable
    /// for as long as that record is held.
    ///
    /// Held BESIDE the records rather than on one, because a [`Domain`] is cloned by every
    /// read and a running task is not a value to copy: a second task registered for one id
    /// replaces the first, and the handle it replaces is aborted rather than left running.
    ///
    /// The handles of ingestions that have FINISHED are let go of here, which is what bounds
    /// this map: a job's task ends once the job completes, so without the sweep the map would
    /// grow with the number of ingestions a caller has ever started rather than with the
    /// number still running.
    pub fn register_ingestion_task(&mut self, id: &str, task: ::tokio::task::JoinHandle<()>) {
        self.ingestion_tasks.retain(|_, held| !held.is_finished());
        if let Some(replaced) = self.ingestion_tasks.insert(id.to_string(), task) {
            replaced.abort();
        }
    }

    /// Stop the task the record `id` owed its ingestion to, if one is still held — what a
    /// cancelled job and a released stream do, so no work goes on for a record that has been
    /// stopped.
    pub fn abort_ingestion_task(&mut self, id: &str) {
        if let Some(task) = self.ingestion_tasks.remove(id) {
            task.abort();
        }
    }
}
