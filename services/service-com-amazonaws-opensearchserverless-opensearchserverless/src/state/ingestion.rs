// SPDX-License-Identifier: CC0-1.0

//! The ingestion resources a collection holds: the one-time bulk **ingestion job** and the
//! continuous **ingestion stream**, plus everything more than one of their handlers needs.
//!
//! Both are children of a collection — every operation that addresses one takes the
//! `collectionId` beside the resource's own id — so both are stored flat by their minted id
//! with the collection they belong to on the record, exactly as a managed VPC endpoint is
//! stored by its id ([`super::VpcEndpointRecord`]). A listing narrows by the collection the
//! request names and pages the remainder in id order, the one order every listing in this
//! service pages in.
//!
//! What a record holds is what a reader REPORTS: the minted id, the ARN derived from the
//! collection and that id, the members the create request named, the lifecycle status and
//! the processing state, and the statistics the ingestion itself accounted for
//! ([`super::ingestion_worker`] is what moves those three). Nothing here is recomputed from
//! a request, and nothing here invents a count: the statistics are the objects the ingestion
//! really listed, read and indexed.

use std::time::Instant;

use crate::ops::types::{
    IngestionAlert, IngestionFailureReason, IngestionJobDetail, IngestionJobSource,
    IngestionJobSummary, IngestionStatistics, IngestionStreamDetail, IngestionStreamSource,
    IngestionStreamSummary, S3Statistics, Tag,
};

use super::{ComAmazonawsOpensearchserverlessOpensearchserverlessState as ServiceState, Paged};

/// `IngestionStreamStatus$CREATING`, the status a stream is created in: "Ingestion stream is
/// being created".
pub const INGESTION_STREAM_CREATING: &str = "CREATING";

/// `IngestionStreamStatus$ACTIVE`: "Ingestion stream is provisioned and ingesting".
pub const INGESTION_STREAM_ACTIVE: &str = "ACTIVE";

/// `IngestionStreamStatus$DELETING`: "Ingestion stream is being deleted".
pub const INGESTION_STREAM_DELETING: &str = "DELETING";

/// `IngestionStreamStatus$DELETED`: "Ingestion stream was deleted" — the TERMINAL status an
/// accepted deletion ends in, which a reader still reports until the record is purged.
pub const INGESTION_STREAM_DELETED: &str = "DELETED";

/// The statuses a stream whose deletion this service has already ACCEPTED stands in: the one
/// it is being deleted in and the one it was deleted in.
pub const INGESTION_STREAM_DELETION_ACCEPTED_STATUSES: [&str; 2] =
    [INGESTION_STREAM_DELETING, INGESTION_STREAM_DELETED];

/// `IngestionStreamStatus$CREATE_FAILED`: "Ingestion stream creation failed".
pub const INGESTION_STREAM_CREATE_FAILED: &str = "CREATE_FAILED";

/// `IngestionStreamStatus$DELETE_FAILED`: "Ingestion stream deletion failed".
pub const INGESTION_STREAM_DELETE_FAILED: &str = "DELETE_FAILED";

/// The statuses a stream's deletion is accepted in.
///
/// `DeleteIngestionStream` declares `ConflictException` for exactly this — "when deleting a
/// resource, thrown when the resource is not in the ACTIVE, FAILED, or UPDATE_FAILED state"
/// — and the statuses `IngestionStreamStatus` declares for a stream that is neither being
/// created nor already on its way out are `ACTIVE` and the two failed ones.
pub const INGESTION_STREAM_DELETABLE_STATUSES: [&str; 3] = [
    INGESTION_STREAM_ACTIVE,
    INGESTION_STREAM_CREATE_FAILED,
    INGESTION_STREAM_DELETE_FAILED,
];

/// `IngestionJobStatus$CREATING`: "Ingestion job is being created".
pub const INGESTION_JOB_CREATING: &str = "CREATING";

/// `IngestionJobStatus$ACTIVE`: "Ingestion job is provisioned and ingesting".
pub const INGESTION_JOB_ACTIVE: &str = "ACTIVE";

/// `IngestionJobStatus$COMPLETED`: "Bulk ingestion finished; job is complete".
pub const INGESTION_JOB_COMPLETED: &str = "COMPLETED";

/// `IngestionJobStatus$CANCELLING`: "Ingestion job is being cancelled".
pub const INGESTION_JOB_CANCELLING: &str = "CANCELLING";

/// `IngestionJobStatus$CANCELLED`: "Ingestion job was cancelled".
pub const INGESTION_JOB_CANCELLED: &str = "CANCELLED";

/// `IngestionJobStatus$FAILED`: "Ingestion job failed terminally (no retry)".
pub const INGESTION_JOB_FAILED: &str = "FAILED";

/// `IngestionJobStatus$CREATE_FAILED`: "Ingestion job creation failed".
pub const INGESTION_JOB_CREATE_FAILED: &str = "CREATE_FAILED";

/// `IngestionJobStatus$CANCEL_FAILED`: "Ingestion job cancellation failed".
pub const INGESTION_JOB_CANCEL_FAILED: &str = "CANCEL_FAILED";

/// The statuses a job's cancellation is accepted in: the one it is provisioned and ingesting
/// in, and the two a previous attempt left it stuck in, which a cancel is what resolves.
/// Every other status `IngestionJobStatus` declares is terminal, still being reached or
/// already a cancellation, so a cancel of one is the conflict `CancelIngestionJob`'s
/// `ConflictException` describes — and the refusal names this very list
/// ([`ingestion_job_not_cancellable_message`]).
pub const INGESTION_JOB_CANCELLABLE_STATUSES: [&str; 3] = [
    INGESTION_JOB_ACTIVE,
    INGESTION_JOB_CREATE_FAILED,
    INGESTION_JOB_CANCEL_FAILED,
];

/// `IngestionState$STARTING`: "Ingestion is initializing".
pub const INGESTION_STATE_STARTING: &str = "STARTING";

/// `IngestionState$SCANNING`: "Bulk source scan in progress".
pub const INGESTION_STATE_SCANNING: &str = "SCANNING";

/// `IngestionState$INGESTION_IN_PROGRESS`: "Documents are being read, chunked and indexed".
pub const INGESTION_STATE_IN_PROGRESS: &str = "INGESTION_IN_PROGRESS";

/// `IngestionState$INGESTION_COMPLETE`: "Bulk ingestion finished".
pub const INGESTION_STATE_COMPLETE: &str = "INGESTION_COMPLETE";

/// `IngestionState$STOPPED`: "Ingestion halted (recoverable)".
pub const INGESTION_STATE_STOPPED: &str = "STOPPED";

/// `IngestionState$FAILED`: "Ingestion runtime failure (terminal)".
pub const INGESTION_STATE_FAILED: &str = "FAILED";

/// `InitialScan$ENABLED`, which turns on the one-time scan of the objects a bucket already
/// holds before the stream begins processing Amazon S3 event notifications.
pub const INITIAL_SCAN_ENABLED: &str = "ENABLED";

/// `IngestionFailureCode$SOURCE_RESOURCE_NOT_FOUND`, reported when the object store ANSWERED
/// that it holds nothing at the source address the request named.
pub const INGESTION_FAILURE_SOURCE_NOT_FOUND: &str = "SOURCE_RESOURCE_NOT_FOUND";

/// `IngestionFailureCode$SOURCE_ACCESS_DENIED`, reported when the object store ANSWERED that
/// the read of the source is not permitted.
pub const INGESTION_FAILURE_SOURCE_ACCESS_DENIED: &str = "SOURCE_ACCESS_DENIED";

/// `IngestionFailureCode$DESTINATION_RESOURCE_NOT_FOUND`, reported when the collection or the
/// index the ingestion writes into is not there to write into.
pub const INGESTION_FAILURE_DESTINATION_NOT_FOUND: &str = "DESTINATION_RESOURCE_NOT_FOUND";

/// The most ingestion streams this emulator holds for one collection.
///
/// EMULATOR RESOURCE GUARD, not a quota AWS publishes: a stream is a caller-named record that
/// lives until it is deleted, and it carries a poller of its own, so this bound is what keeps
/// the store and the work finite. Far past any realistic configuration (a collection ingests
/// from a handful of sources), so a create past it is refused with the modelled
/// `ServiceQuotaExceededException` rather than stored.
pub const MAX_INGESTION_STREAMS_PER_COLLECTION: usize = 20;

/// The most ingestion jobs this emulator holds for one collection, for the same reason and in
/// the same spirit as [`MAX_INGESTION_STREAMS_PER_COLLECTION`]: a job is a one-time bulk
/// ingestion whose record stays readable afterwards, so the records accumulate.
pub const MAX_INGESTION_JOBS_PER_COLLECTION: usize = 50;

/// `arn:aws:aoss:<region>:<account>:collection/<collectionId>/ingestion-stream/<id>`, the
/// form `IngestionStreamResourceArn`'s own `@pattern` states.
pub fn ingestion_stream_arn(region: &str, collection_id: &str, stream_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("collection/{collection_id}/ingestion-stream/{stream_id}"),
    )
}

/// `arn:aws:aoss:<region>:<account>:collection/<collectionId>/ingestion-job/<id>`, the form
/// `IngestionJobResourceArn`'s own `@pattern` states.
pub fn ingestion_job_arn(region: &str, collection_id: &str, job_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("collection/{collection_id}/ingestion-job/{job_id}"),
    )
}

/// How this service words an ingestion stream that is not there, from its id — the wording
/// [`super::collection_not_found_message`] gives a collection, for the resource this
/// operation addresses.
pub fn ingestion_stream_not_found_message(id: &str) -> String {
    format!("Ingestion stream with ID {id} is not found")
}

/// How this service words an ingestion job a request addressed by id and nothing holds:
/// `Ingestion Job ID <id> is not found`, with the id taken verbatim from the request.
///
/// The sentence is the service's own for this resource — every refusal of this service names
/// the resource kind the way the service itself words it, and that wording differs from one
/// kind to the next (`Collection with ID …`, `CollectionGroup with ID '…' cannot be found.`,
/// `Security config with id: … does not exist`), so each kind keeps its own.
pub fn ingestion_job_not_found_message(id: &str) -> String {
    format!("Ingestion Job ID {id} is not found")
}

/// How this service words a create whose ingestion-stream name is already taken in the
/// collection it names — the conflict `ConflictException` describes ("thrown when a resource
/// with the same name already exists or is being created").
///
/// The sentence names the ingestion by the name the request asked for and the account the
/// caller is in, which is the account every resource this emulator mints belongs to
/// (`engine::emulator_account_id`); the name a stream already on its way out still holds is
/// taken just as an `ACTIVE` one's is, since the record is what holds it.
pub fn ingestion_stream_exists_message(name: &str) -> String {
    format!(
        "An ingestion named '{name}' already exists in account '{}'.",
        ::engine::emulator_account_id()
    )
}

/// How this service words a create whose ingestion-job name is already taken.
pub fn ingestion_job_exists_message(name: &str) -> String {
    format!("An ingestion job with name '{name}' already exists.")
}

/// How this service words a stream whose status a delete is not accepted in.
pub fn ingestion_stream_not_deletable_message(id: &str, status: &str) -> String {
    format!(
        "Ingestion stream with ID {id} cannot be deleted because it is in {status} status, not \
         {}",
        super::plain_statuses_phrase(&INGESTION_STREAM_DELETABLE_STATUSES)
    )
}

/// How this service words a job whose status a cancel is not accepted in.
///
/// The sentence names the statuses a cancel IS accepted in and nothing else — neither the id
/// the request addressed nor the status the job stands in — so every refused cancel of this
/// service reads the same, and the statuses are read off the very list the check uses
/// ([`INGESTION_JOB_CANCELLABLE_STATUSES`]), so text and check can never disagree.
pub fn ingestion_job_not_cancellable_message() -> String {
    format!(
        "Ingestion job cannot be cancelled because it is not in {} status.",
        super::plain_statuses_phrase(&INGESTION_JOB_CANCELLABLE_STATUSES)
    )
}

/// What one ingestion accounted for over its Amazon S3 source: the objects it DISCOVERED by
/// listing the source, the ones it indexed and the ones it could not.
///
/// Three counters rather than the modelled structure, so a record carries numbers it can add
/// to as the ingestion proceeds; [`Self::rendered`] is what a reader reports.
#[derive(Debug, Clone, Default)]
pub struct IngestionCounters {
    pub objects_discovered: i64,
    pub objects_ingested: i64,
    pub objects_failed: i64,
}

impl IngestionCounters {
    /// The `IngestionStatistics` body these counters are — the one place this crate renders
    /// that shape, so a job and a stream report their progress the same way.
    pub fn rendered(&self) -> IngestionStatistics {
        IngestionStatistics {
            s3: Some(S3Statistics {
                objects_discovered: Some(self.objects_discovered),
                objects_ingested: Some(self.objects_ingested),
                objects_failed: Some(self.objects_failed),
            }),
        }
    }

    /// Add one ingestion round's outcome to these counters.
    pub fn add(&mut self, discovered: i64, ingested: i64, failed: i64) {
        self.objects_discovered += discovered;
        self.objects_ingested += ingested;
        self.objects_failed += failed;
    }
}

/// The `createdAt` / `updatedAt` a reader reports, from the epoch milliseconds a record
/// stores: `Timestamp` on the wire, so the stored instant is rendered as one rather than as
/// a number.
fn rendered_instant(epoch_millis: i64) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_millis(epoch_millis)
}

/// One stored ingestion stream: the continuous ingestion of an Amazon S3 source into one
/// index of one collection.
#[derive(Debug, Clone)]
pub struct IngestionStreamRecord {
    /// The server-minted `IngestionStreamId`, which is also this record's key.
    pub id: String,
    /// The `CollectionId` of the collection this stream ingests into, which every operation
    /// that addresses the stream names beside its id.
    pub collection_id: String,
    /// That collection's ARN, which is how the ingestion addresses the index it writes into
    /// ([`ServiceState::write_collection_index_documents`]).
    pub collection_arn: String,
    pub arn: String,
    pub name: String,
    pub index_name: String,
    pub failure_index_name: Option<String>,
    /// The `IngestionStreamSource` the create named, stored whole so a read reports the
    /// source the caller configured.
    pub source: IngestionStreamSource,
    pub role_arn: String,
    /// The tags the create request carried.
    pub tags: Vec<Tag>,
    /// The `IngestionStreamStatus` wire value.
    pub status: String,
    /// The `IngestionState` wire value.
    pub state: String,
    pub statistics: IngestionCounters,
    /// `revision`, bumped by every write that moves this record.
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub failure_reasons: Vec<IngestionFailureReason>,
    pub active_alerts: Vec<IngestionAlert>,
    /// When the rest of this stream's accepted deletion is due — the instant from which it
    /// reads the terminal `DELETED` rather than `DELETING`. Held the way every clock-owed
    /// step of this service is ([`super::VpcEndpointRecord::purge_at`]).
    pub settle_at: Option<Instant>,
}

impl IngestionStreamRecord {
    /// The `IngestionStreamDetail` body for this record — the one place this crate renders
    /// that shape, so the create, the read and the listing cannot report a stream
    /// differently.
    pub fn detail(&self) -> IngestionStreamDetail {
        IngestionStreamDetail {
            ingestion_stream_id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            collection_id: Some(self.collection_id.clone()),
            ingestion_stream_name: Some(self.name.clone()),
            index_name: Some(self.index_name.clone()),
            failure_index_name: self.failure_index_name.clone(),
            source: Some(self.source.clone()),
            role_arn: Some(self.role_arn.clone()),
            status: Some(self.status.clone()),
            state: Some(self.state.clone()),
            statistics: Some(self.statistics.rendered()),
            revision: Some(self.revision),
            created_at: Some(rendered_instant(self.created_at)),
            updated_at: Some(rendered_instant(self.updated_at)),
            // Absent rather than empty for a stream carrying neither:
            // `IngestionFailureReasons` and `IngestionAlerts` are lists a stream that
            // reached no failure and carries no open issue has nothing in.
            failure_reasons: (!self.failure_reasons.is_empty())
                .then(|| self.failure_reasons.clone()),
            active_alerts: (!self.active_alerts.is_empty()).then(|| self.active_alerts.clone()),
        }
    }

    /// The `IngestionStreamSummary` body for this record — the row `ListIngestionStreams`
    /// pages over. `IngestionStreamSummary` models the id, the ARN, the name, the index, the
    /// status and the two instants (`smithy_query(query="shape",
    /// shape="IngestionStreamSummary")`), so the members only a detail carries are not in it.
    pub fn summary(&self) -> IngestionStreamSummary {
        IngestionStreamSummary {
            ingestion_stream_id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            ingestion_stream_name: Some(self.name.clone()),
            index_name: Some(self.index_name.clone()),
            status: Some(self.status.clone()),
            created_at: Some(rendered_instant(self.created_at)),
            updated_at: Some(rendered_instant(self.updated_at)),
        }
    }

    /// Accept this stream's deletion: report it `DELETING` from now, and owe the rest of
    /// that deletion from [`super::SETTLE_AFTER`] onwards. The stream stays readable in
    /// `DELETING` until then, so a caller polling the deletion observes it rather than
    /// seeing the resource change in one step.
    pub fn begin_deletion(&mut self, written_at: i64) {
        self.status = INGESTION_STREAM_DELETING.to_string();
        self.state = INGESTION_STATE_STOPPED.to_string();
        self.revision += 1;
        self.updated_at = written_at;
        self.settle_at = Some(Instant::now() + super::SETTLE_AFTER);
    }

    /// Carry a `DELETING` stream to the TERMINAL `DELETED` status its own status enum
    /// declares (`IngestionStreamStatus$DELETED`, "Ingestion stream was deleted"), which is
    /// where its deletion ends.
    ///
    /// A deletion this service accepted ends in a status a reader REPORTS rather than in the
    /// record disappearing: the deleted stream still reads `DELETED`, which is what lets a
    /// delete of it answer the same deletion and keeps the name it holds taken. Nothing is
    /// owed on it afterwards.
    pub fn settle_deletion(&mut self, written_at: i64) {
        self.status = INGESTION_STREAM_DELETED.to_string();
        self.state = INGESTION_STATE_STOPPED.to_string();
        self.revision += 1;
        self.updated_at = written_at;
        self.settle_at = None;
    }

    /// Whether this stream's deletion has already been ACCEPTED: it is on its way out
    /// (`DELETING`) or already out (`DELETED`), so another delete of it asks for nothing
    /// that is not already under way.
    pub fn deletion_accepted(&self) -> bool {
        INGESTION_STREAM_DELETION_ACCEPTED_STATUSES.contains(&self.status.as_str())
    }

    /// Whether the clock has already made the rest of this stream's deletion due at `now`.
    pub fn is_settle_due(&self, now: Instant) -> bool {
        self.settle_at.is_some_and(|due_at| now >= due_at)
    }
}

/// One stored ingestion job: the one-time bulk ingestion of an Amazon S3 source into one
/// index of one collection.
#[derive(Debug, Clone)]
pub struct IngestionJobRecord {
    /// The server-minted `IngestionJobId`, which is also this record's key.
    pub id: String,
    pub collection_id: String,
    pub collection_arn: String,
    pub arn: String,
    pub name: String,
    pub index_name: String,
    pub failure_index_name: Option<String>,
    /// The `IngestionJobSource` the create named, stored whole.
    pub source: IngestionJobSource,
    pub tags: Vec<Tag>,
    pub status: String,
    pub state: String,
    pub statistics: IngestionCounters,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub failure_reasons: Vec<IngestionFailureReason>,
    pub active_alerts: Vec<IngestionAlert>,
    /// When a `CANCELLING` job's move to `CANCELLED` falls due, while one is owed.
    pub cancelled_at: Option<Instant>,
}

impl IngestionJobRecord {
    /// The `IngestionJobDetail` body for this record — the one place this crate renders that
    /// shape.
    pub fn detail(&self) -> IngestionJobDetail {
        IngestionJobDetail {
            ingestion_job_id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            collection_id: Some(self.collection_id.clone()),
            ingestion_job_name: Some(self.name.clone()),
            index_name: Some(self.index_name.clone()),
            failure_index_name: self.failure_index_name.clone(),
            source: Some(self.source.clone()),
            status: Some(self.status.clone()),
            state: Some(self.state.clone()),
            statistics: Some(self.statistics.rendered()),
            revision: Some(self.revision),
            created_at: Some(rendered_instant(self.created_at)),
            updated_at: Some(rendered_instant(self.updated_at)),
            failure_reasons: (!self.failure_reasons.is_empty())
                .then(|| self.failure_reasons.clone()),
            active_alerts: (!self.active_alerts.is_empty()).then(|| self.active_alerts.clone()),
        }
    }

    /// The `IngestionJobSummary` body for this record — the row `ListIngestionJobs` pages
    /// over.
    pub fn summary(&self) -> IngestionJobSummary {
        IngestionJobSummary {
            ingestion_job_id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            ingestion_job_name: Some(self.name.clone()),
            index_name: Some(self.index_name.clone()),
            status: Some(self.status.clone()),
            created_at: Some(rendered_instant(self.created_at)),
            updated_at: Some(rendered_instant(self.updated_at)),
        }
    }

    /// Accept this job's cancellation: report it `CANCELLING` from now, settling to
    /// `CANCELLED` once the clock makes that due. `IngestionJobStatus` models the two beside
    /// each other for exactly this span, and `CancelIngestionJob` answers with the first of
    /// them — the status the job is in when the call returns.
    pub fn begin_cancellation(&mut self, written_at: i64) {
        self.status = INGESTION_JOB_CANCELLING.to_string();
        self.revision += 1;
        self.updated_at = written_at;
        self.cancelled_at = Some(Instant::now() + super::SETTLE_AFTER);
    }

    /// Materialise the cancellation the clock has already made due, if any — the one write a
    /// reporting operation may make; see [`super::CollectionRecord::settle`].
    pub fn settle(&mut self, now: Instant, written_at: i64) {
        if self.cancelled_at.is_some_and(|due_at| now >= due_at) {
            self.cancelled_at = None;
            self.status = INGESTION_JOB_CANCELLED.to_string();
            self.state = INGESTION_STATE_STOPPED.to_string();
            self.revision += 1;
            self.updated_at = written_at;
        }
    }

    /// Whether this job's ingestion has been stopped or has already finished, so the worker
    /// has nothing left to do for it.
    pub fn is_stopped(&self) -> bool {
        matches!(
            self.status.as_str(),
            INGESTION_JOB_CANCELLING
                | INGESTION_JOB_CANCELLED
                | INGESTION_JOB_COMPLETED
                | INGESTION_JOB_FAILED
        )
    }
}

impl Paged for IngestionStreamRecord {
    fn page_cursor(&self) -> &str {
        &self.id
    }
}

impl Paged for IngestionJobRecord {
    fn page_cursor(&self) -> &str {
        &self.id
    }
}

/// The failure reason `code` with `message`, as a record carries one.
pub fn failure_reason(code: &str, message: String) -> IngestionFailureReason {
    IngestionFailureReason {
        code: Some(code.to_string()),
        message: Some(message),
    }
}

impl ServiceState {
    /// Carry every ingestion resource the clock has already made a step due for at `now`:
    /// a stream whose accepted deletion is due to reach the terminal `DELETED` status its
    /// own status enum declares, and every job's own progress.
    ///
    /// The step was owed at `now` whether or not anybody called, so applying it is what a
    /// later caller sees rather than a change a read made — the stance
    /// [`ServiceState::settle_due_transitions`] takes for every other resource of this
    /// service, which is where this is called from.
    pub fn settle_due_ingestion_resources(&mut self, now: Instant, written_at: i64) {
        let due: Vec<String> = self
            .ingestion_streams
            .values()
            .filter(|record| record.is_settle_due(now))
            .map(|record| record.id.clone())
            .collect();
        for id in due {
            if let Some(record) = self.ingestion_streams.get_mut(&id) {
                record.settle_deletion(written_at);
            }
            // Nothing is left for its task to ingest into, so the task is stopped rather
            // than left to notice on its next round.
            self.abort_ingestion_task(&id);
        }
        for record in self.ingestion_jobs.values_mut() {
            record.settle(now, written_at);
        }
    }

    /// The ingestion stream `id` names, when it belongs to the collection `collection_id`.
    ///
    /// Scoped to the collection the request named, because every operation that addresses a
    /// stream names both: a stream id paired with another collection addresses no stream.
    pub fn ingestion_stream_of(
        &self,
        collection_id: &str,
        id: &str,
    ) -> Option<&IngestionStreamRecord> {
        self.ingestion_streams
            .get(id)
            .filter(|record| record.collection_id == collection_id)
    }

    /// [`Self::ingestion_stream_of`], mutably.
    pub fn ingestion_stream_of_mut(
        &mut self,
        collection_id: &str,
        id: &str,
    ) -> Option<&mut IngestionStreamRecord> {
        self.ingestion_streams
            .get_mut(id)
            .filter(|record| record.collection_id == collection_id)
    }

    /// The ingestion job `id` names, when it belongs to the collection `collection_id`.
    pub fn ingestion_job_of(&self, collection_id: &str, id: &str) -> Option<&IngestionJobRecord> {
        self.ingestion_jobs
            .get(id)
            .filter(|record| record.collection_id == collection_id)
    }

    /// [`Self::ingestion_job_of`], mutably.
    pub fn ingestion_job_of_mut(
        &mut self,
        collection_id: &str,
        id: &str,
    ) -> Option<&mut IngestionJobRecord> {
        self.ingestion_jobs
            .get_mut(id)
            .filter(|record| record.collection_id == collection_id)
    }

    /// The streams of the collection `collection_id`, in the id order every listing of this
    /// service pages in.
    pub fn ingestion_streams_of(&self, collection_id: &str) -> Vec<&IngestionStreamRecord> {
        self.ingestion_streams
            .values()
            .filter(|record| record.collection_id == collection_id)
            .collect()
    }

    /// The jobs of the collection `collection_id`, in that same order.
    pub fn ingestion_jobs_of(&self, collection_id: &str) -> Vec<&IngestionJobRecord> {
        self.ingestion_jobs
            .values()
            .filter(|record| record.collection_id == collection_id)
            .collect()
    }

    /// Whether the collection `collection_id` already holds a stream named `name`: an
    /// ingestion stream's name "must be unique within the collection"
    /// (`CreateIngestionStreamRequest$ingestionStreamName`).
    pub fn holds_ingestion_stream_named(&self, collection_id: &str, name: &str) -> bool {
        self.ingestion_streams
            .values()
            .any(|record| record.collection_id == collection_id && record.name == name)
    }

    /// Whether the collection `collection_id` already holds a job named `name`.
    pub fn holds_ingestion_job_named(&self, collection_id: &str, name: &str) -> bool {
        self.ingestion_jobs
            .values()
            .any(|record| record.collection_id == collection_id && record.name == name)
    }

    /// Store `record` under its id.
    pub fn insert_ingestion_stream(&mut self, record: IngestionStreamRecord) {
        self.ingestion_streams.insert(record.id.clone(), record);
    }

    /// Hold the task that performs the ingestion the resource `id` owes, so it stays
    /// ABORTABLE for as long as that resource is held: a task whose handle is dropped can
    /// only be asked to stop, and this is what lets a purge or a cancellation stop it
    /// outright ([`Self::abort_ingestion_task`]).
    ///
    /// Held beside the records rather than on one, because a live task handle is neither
    /// `Clone` nor part of what a reader reports — the same reason
    /// [`ServiceState::collection_planes`] holds a collection's listener beside its record.
    pub fn register_ingestion_task(&mut self, id: &str, task: ::tokio::task::JoinHandle<()>) {
        if let Some(replaced) = self.ingestion_tasks.insert(id.to_string(), task) {
            replaced.abort();
        }
    }

    /// Stop the task the resource `id` owed its ingestion to, if one is still held.
    pub fn abort_ingestion_task(&mut self, id: &str) {
        if let Some(task) = self.ingestion_tasks.remove(id) {
            task.abort();
        }
    }

    /// Store `record` under its id.
    pub fn insert_ingestion_job(&mut self, record: IngestionJobRecord) {
        self.ingestion_jobs.insert(record.id.clone(), record);
    }

    /// Remove the ingestion stream `id` names, dropping every idempotency token that named it
    /// with it — so a replayed `clientToken` cannot resurrect it. Mirrors
    /// [`ServiceState::remove_vpc_endpoint`].
    pub fn remove_ingestion_stream(&mut self, id: &str) -> Option<IngestionStreamRecord> {
        let record = self.ingestion_streams.remove(id)?;
        // Nothing is left for its task to ingest INTO, so the task is stopped rather than
        // left to notice on its next round.
        self.abort_ingestion_task(id);
        self.forget_tokens_for(id);
        Some(record)
    }

    /// The ingestion stream a replayed `clientToken` on `operation` already created, if any;
    /// see [`ServiceState::replayed_collection`] for why a stale token answers `None`.
    pub fn replayed_ingestion_stream(
        &self,
        operation: &str,
        token: &str,
    ) -> Option<&IngestionStreamRecord> {
        let id = self
            .idempotency_tokens
            .get(&super::idempotency_key(operation, token))?;
        self.ingestion_streams.get(id)
    }

    /// The ingestion job a replayed `clientToken` on `operation` already created, if any.
    pub fn replayed_ingestion_job(
        &self,
        operation: &str,
        token: &str,
    ) -> Option<&IngestionJobRecord> {
        let id = self
            .idempotency_tokens
            .get(&super::idempotency_key(operation, token))?;
        self.ingestion_jobs.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream record in `status`, carrying nothing else a case reads.
    fn stream(status: &str) -> IngestionStreamRecord {
        IngestionStreamRecord {
            id: "abcdefghijklmnopqrst".to_string(),
            collection_id: "abcdefghijk".to_string(),
            collection_arn: String::new(),
            arn: String::new(),
            name: "a-stream".to_string(),
            index_name: "orders".to_string(),
            failure_index_name: None,
            source: IngestionStreamSource::default(),
            role_arn: String::new(),
            tags: Vec::new(),
            status: status.to_string(),
            state: INGESTION_STATE_STARTING.to_string(),
            statistics: IngestionCounters::default(),
            revision: 1,
            created_at: 0,
            updated_at: 0,
            failure_reasons: Vec::new(),
            active_alerts: Vec::new(),
            settle_at: None,
        }
    }

    /// RULE: an accepted deletion of an ingestion stream runs through the statuses its own
    /// status enum declares — `DELETING` while it is under way and the terminal `DELETED`
    /// afterwards — and a stream in either of them has its deletion already accepted, so
    /// another delete of it asks for nothing new. Every other status it can stand in has
    /// not.
    #[test]
    fn an_accepted_deletion_runs_from_deleting_to_deleted() {
        let mut record = stream(INGESTION_STREAM_ACTIVE);
        assert!(
            !record.deletion_accepted(),
            "case ACTIVE: expected no accepted deletion, got {:?}",
            record.status
        );

        record.begin_deletion(7);
        assert_eq!(
            (record.status.as_str(), record.deletion_accepted()),
            (INGESTION_STREAM_DELETING, true),
            "case the accepted delete: expected DELETING and an accepted deletion, got {:?}",
            record.status
        );
        let under_way = record.revision;

        record.settle_deletion(8);
        assert_eq!(
            (record.status.as_str(), record.deletion_accepted()),
            (INGESTION_STREAM_DELETED, true),
            "case the settled delete: expected DELETED and an accepted deletion, got {:?}",
            record.status
        );
        assert!(
            record.revision > under_way,
            "case the settled delete: expected the write that settled it to bump the revision, \
             got {}",
            record.revision
        );

        // Every other status a stream stands in is one whose deletion has NOT been
        // accepted, so a delete of it is still decided by the status precondition.
        for status in [
            INGESTION_STREAM_CREATING,
            INGESTION_STREAM_ACTIVE,
            INGESTION_STREAM_CREATE_FAILED,
            INGESTION_STREAM_DELETE_FAILED,
        ] {
            assert!(
                !stream(status).deletion_accepted(),
                "case {status}: expected no accepted deletion"
            );
        }
    }
}
