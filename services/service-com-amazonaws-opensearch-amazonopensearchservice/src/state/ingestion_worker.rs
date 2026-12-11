// SPDX-License-Identifier: CC0-1.0

//! The work an accepted ingestion OWES, carried out where the data really is.
//!
//! `CreateIngestionJob` and `CreateIngestionStream` answer with a record in a non-terminal
//! status while the ingestion itself is still owed, so the ingestion runs in a task of its
//! own ([`start_job`], [`start_stream`]). Nothing a reader of the record does performs the
//! ingestion: a read reports what the task has already accounted for.
//!
//! An ingestion source is Amazon S3's, and a stream's notifications are Amazon SQS's, so
//! neither is this service's to invent. Both are reached the way any emulated service reaches
//! another — the AWS SDK over the emulator's own in-process transport, through the operation
//! callback ([`smithy_server_runtime::OperationContext::callback`]), which opens no socket,
//! resolves no name and reaches nothing outside this process — so the objects a caller staged
//! with `PutObject` are the objects an ingestion lists and reads, and the notifications a
//! caller sent with `SendMessage` are the ones a stream takes in. WHICH objects a source
//! holds, WHAT one of them holds and which objects a notification names are the shared
//! readings every ingesting service of this emulator goes through
//! ([`::service_common::ingestion_source`]).
//!
//! Where the documents go is this service's own: they are written into the index the create
//! NAMED, on the domain the ingestion belongs to, through the ONE data-plane write path of
//! this service ([`super::ingest::index_into`]) — so a document an ingestion reports it took
//! in is a document the domain's own cluster holds and answers for, under that index's own
//! mappings and blocks. The ingestion takes no authorization decision of its own: the IAM
//! decision about the call was taken at the create's front door
//! ([`super::authorization::authorize`]), and what the write is still judged by is the
//! CLUSTER's own verdict on a domain with fine-grained access control switched on
//! ([`super::fgac`]).
//!
//! Every number a record reports is a number this module counted: `ObjectsDiscovered` is the
//! keys the source LISTING answered, `ObjectsIngested` is the OBJECTS whose documents the
//! index really took, and `ObjectsFailed` is the rest — each of them recorded in the failure
//! index the create named. A source read that nothing ANSWERED establishes nothing, so it
//! moves no counter and fails no ingestion.

use ::std::sync::Arc;
use ::std::time::{Duration, SystemTime};

use ::service_common::ingestion_source::{
    bucket_name, failure_record, list_source_keys, notified_objects, source_documents, Source,
    SourceListing, SourceRefusal, INGEST_CHUNK, MAX_NOTIFICATIONS_PER_ROUND,
    MAX_OBJECTS_PER_ROUND, MAX_OBJECT_BYTES,
};
use ::service_common::s3_object_read::{read_object, ObjectRead};
use ::smithy_server_runtime::EmbeddedEmulator;

use super::ingest::{self, DocumentWrite, WriteRefusal};
use super::ingestion::{
    ingestion_issue, IngestionCounts, IngestionJobRecord, IngestionStreamRecord,
    INGESTION_INITIAL_SCAN_ENABLED, INGESTION_ISSUE_DESTINATION_NOT_FOUND,
    INGESTION_ISSUE_SOURCE_ACCESS_DENIED, INGESTION_ISSUE_SOURCE_NOT_FOUND,
    INGESTION_JOB_STATUS_ACTIVE, INGESTION_JOB_STATUS_COMPLETED, INGESTION_JOB_STATUS_CREATING,
    INGESTION_JOB_STATUS_FAILED, INGESTION_STATE_COMPLETE, INGESTION_STATE_IN_PROGRESS,
    INGESTION_STATE_SCANNING, INGESTION_STREAM_STATUS_ACTIVE, INGESTION_STREAM_STATUS_CREATING,
};
use super::{ComAmazonawsOpensearchAmazonopensearchserviceState as ServiceState, Domain};

/// How long an ingestion is reported in the status its create answered with before the task
/// takes it out of it.
///
/// A span this emulator chooses, not a duration the service documents: the create answers
/// with the ingestion still being created, so it holds that status long enough for a client
/// that reads it straight away to observe it, however quickly this process reads the handful
/// of objects a source holds. The same span every other move of this service is owed
/// ([`super::ingestion::INGESTION_STOP`]).
const PROVISIONING_FOR: Duration = Duration::from_secs(3);

/// How long a bulk ingestion job REPORTS `ACTIVE` — running — before it settles at
/// `COMPLETED`.
///
/// The same reasoning as [`PROVISIONING_FOR`]: `ACTIVE` is the status a caller ACTS on — it
/// is the one a cancellation is accepted in — so the job holds it long enough that a client
/// polling it second by second still observes it ingesting.
const INGESTING_FOR: Duration = Duration::from_secs(3);

/// How long a stream waits between two drains of its queue.
///
/// The loop it paces is the only unbounded-in-TIME work this module does — "the stream
/// continues to ingest data until you delete it" — so the pause is what bounds the rate at
/// which one stream drives work, and the loop yields here every round, so the task is
/// stopped by the very call that stops the stream: a `DeleteIngestionStream` takes the
/// stream out of `ACTIVE` and the next round exits.
const STREAM_POLL_PAUSE: Duration = Duration::from_millis(200);

/// How many times the ingestion looks again for the domain it writes into to have a cluster
/// up, and how long one look waits.
///
/// A domain is returned while it is still being provisioned and comes up on its own, so an
/// ingestion created beside one waits for the destination the way a client would — by looking
/// again, never by assuming. Generous for that span while one look is short, so a destination
/// that is ready is seen to be ready at once.
const DESTINATION_ATTEMPTS: usize = 400;
/// See [`DESTINATION_ATTEMPTS`].
const DESTINATION_PAUSE: Duration = Duration::from_millis(25);

/// What the failure index records for an object whose bytes hold no document.
const NO_DOCUMENT: &str = "the object does not hold a JSON document";
/// ... for an object the store answered it does not hold.
const OBJECT_ABSENT: &str = "the object is not there";
/// ... for one it answered may not be read.
const OBJECT_DENIED: &str = "reading the object is not permitted";
/// ... for one it answered something else about, or one past the bytes an ingestion buffers.
const OBJECT_UNREADABLE: &str = "the object cannot be read";

/// Where one ingestion writes, and what its writes are judged as: everything the task needs
/// after it has released the store guard.
#[derive(Debug, Clone)]
struct Plan {
    /// The domain the documents are written to, which is also where the record lives.
    domain_name: String,
    /// That domain's ARN, as the write path names the destination.
    domain_arn: String,
    /// "The name of the index to ingest documents into."
    index_name: String,
    /// "The name of the index where documents that fail to be ingested are recorded", where
    /// the create named one.
    failure_index_name: Option<String>,
    /// The principal the ingestion writes as.
    writer_arn: String,
}

/// Run the bulk ingestion the `CreateIngestionJob` call that returns this accepted.
///
/// Returns at once: the ingestion runs in a task of its own, because the create answers with
/// the job in `CREATING` while the ingestion is still owed. The caller hands over its own
/// clone of the in-process callback, so the source is read exactly where the starting call
/// was made, and REGISTERS the handle this returns
/// ([`ServiceState::register_ingestion_task`]), so the task stays abortable for as long as
/// the record it works on is held.
pub fn start_job<Eng: Send + Sync + 'static>(
    engine: Arc<Eng>,
    callback: EmbeddedEmulator,
    region: String,
    domain_name: String,
    job_id: String,
) -> ::tokio::task::JoinHandle<()> {
    ::tokio::spawn(async move {
        run_job(&engine, &callback, &region, &domain_name, &job_id).await;
    })
}

/// Run the continuous ingestion the `CreateIngestionStream` call that returns this accepted;
/// see [`start_job`] for the handle.
pub fn start_stream<Eng: Send + Sync + 'static>(
    engine: Arc<Eng>,
    callback: EmbeddedEmulator,
    region: String,
    domain_name: String,
    stream_id: String,
) -> ::tokio::task::JoinHandle<()> {
    ::tokio::spawn(async move {
        run_stream(&engine, &callback, &region, &domain_name, &stream_id).await;
    })
}

/// Provision the job, read its source and record what the ingestion accounted for.
async fn run_job<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    region: &str,
    domain_name: &str,
    job_id: &str,
) {
    ::tokio::time::sleep(PROVISIONING_FOR).await;
    let Some(state) = super::service_state(&**engine) else {
        return;
    };

    // The job is provisioned first: `ACTIVE` is the status it runs in and `SCANNING` is the
    // listing below. Taking the status out of `CREATING` under the guard is also what keeps a
    // second run of this task from ingesting the same source twice.
    let Some((plan, source)) = with_job(&state, domain_name, job_id, |job| {
        if job.progress.status != INGESTION_JOB_STATUS_CREATING {
            return None;
        }
        job.progress.reached(
            INGESTION_JOB_STATUS_ACTIVE,
            INGESTION_STATE_SCANNING,
            SystemTime::now(),
        );
        Some((
            Plan {
                domain_name: job.domain_name.clone(),
                domain_arn: job.domain_arn.clone(),
                index_name: job.index_name.clone(),
                failure_index_name: job.failure_index_name.clone(),
                writer_arn: job.writer_arn.clone(),
            },
            Source {
                bucket: job.source.s3.bucket.clone(),
                owner: job.source.s3.bucket_owner_account_id.clone(),
                key_prefix: job.source.s3.key_prefix.clone(),
            },
        ))
    })
    .flatten() else {
        return;
    };

    if !destination_is_ready(&state, domain_name).await {
        let message = format!(
            "The domain {domain_name} this ingestion writes into is not available"
        );
        with_job(&state, domain_name, job_id, |job| {
            if !job.is_stopped() {
                job.progress.failed(
                    INGESTION_JOB_STATUS_FAILED,
                    ingestion_issue(INGESTION_ISSUE_DESTINATION_NOT_FOUND, message),
                    SystemTime::now(),
                );
            }
        });
        return;
    }

    let keys = match list_source_keys(callback, region, &source).await {
        SourceListing::Keys(keys) => keys,
        SourceListing::Refused(refusal) => {
            let message = format!(
                "The Amazon S3 source {} this ingestion reads cannot be read",
                source.bucket
            );
            with_job(&state, domain_name, job_id, |job| {
                if !job.is_stopped() {
                    job.progress.failed(
                        INGESTION_JOB_STATUS_FAILED,
                        ingestion_issue(refusal_code(refusal), message),
                        SystemTime::now(),
                    );
                }
            });
            return;
        }
        // Nothing answered the listing, so nothing is known about the source: the job is
        // neither completed nor failed on it, and it keeps the status it reached.
        SourceListing::Unanswered => return,
    };

    let running = with_job(&state, domain_name, job_id, |job| {
        if job.is_stopped() {
            return false;
        }
        job.progress.reached(
            INGESTION_JOB_STATUS_ACTIVE,
            INGESTION_STATE_IN_PROGRESS,
            SystemTime::now(),
        );
        true
    });
    if running != Some(true) {
        return;
    }

    let counted = ingest_keys(callback, region, &state, &plan, &source.bucket, &keys).await;

    // What the ingestion accounted for is recorded as soon as the objects are handled, so a
    // job stopped from here on still reports the work it really did.
    let recorded = with_job(&state, domain_name, job_id, |job| {
        if job.is_stopped() {
            return false;
        }
        job.progress.statistics.add(counted);
        job.progress.updated_at = SystemTime::now();
        true
    });
    if recorded != Some(true) {
        return;
    }

    // `ACTIVE` -> `COMPLETED` is a move the clock owes, exactly as `CREATING` -> `ACTIVE`
    // above is: the job reports itself running for a span before it settles, so a caller that
    // polls it — or cancels it, the one write that status admits — right after the create
    // still sees the job ingesting. The span is not skipped because this process read a
    // handful of objects quickly.
    ::tokio::time::sleep(INGESTING_FOR).await;

    with_job(&state, domain_name, job_id, |job| {
        if !job.is_stopped() {
            job.progress.reached(
                INGESTION_JOB_STATUS_COMPLETED,
                INGESTION_STATE_COMPLETE,
                SystemTime::now(),
            );
        }
    });
}

/// Provision the stream, run the initial scan each of its buckets asked for, and keep taking
/// in the notifications its queue delivers until the stream is gone.
async fn run_stream<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    region: &str,
    domain_name: &str,
    stream_id: &str,
) {
    ::tokio::time::sleep(PROVISIONING_FOR).await;
    let Some(state) = super::service_state(&**engine) else {
        return;
    };

    // (where it writes, the queue the notifications arrive on, the buckets whose existing
    // objects are scanned once before the stream starts processing notifications).
    let Some((plan, queue_arn, initial)) = with_stream(&state, domain_name, stream_id, |stream| {
        if stream.progress.status != INGESTION_STREAM_STATUS_CREATING {
            return None;
        }
        stream.progress.reached(
            INGESTION_STREAM_STATUS_ACTIVE,
            INGESTION_STATE_IN_PROGRESS,
            SystemTime::now(),
        );
        let initial: Vec<Source> = stream
            .source
            .s3
            .buckets
            .iter()
            .flatten()
            .filter(|bucket| {
                bucket.initial_scan.as_deref() == Some(INGESTION_INITIAL_SCAN_ENABLED)
            })
            .map(|bucket| Source {
                bucket: bucket.bucket.clone(),
                owner: bucket.bucket_owner_account_id.clone(),
                key_prefix: None,
            })
            .collect();
        Some((
            Plan {
                domain_name: stream.domain_name.clone(),
                domain_arn: stream.domain_arn.clone(),
                index_name: stream.index_name.clone(),
                failure_index_name: stream.failure_index_name.clone(),
                writer_arn: stream.role_arn.clone(),
            },
            stream.source.s3.sqs_arn.clone(),
            initial,
        ))
    })
    .flatten() else {
        return;
    };

    if !destination_is_ready(&state, domain_name).await {
        let message =
            format!("The domain {domain_name} this ingestion writes into is not available");
        with_stream(&state, domain_name, stream_id, |stream| {
            stream.progress.active_alerts =
                vec![ingestion_issue(INGESTION_ISSUE_DESTINATION_NOT_FOUND, message)];
            stream.progress.updated_at = SystemTime::now();
        });
        return;
    }

    // The one-time scan of the objects each bucket ALREADY holds, which that bucket's
    // `InitialScan` turns on for it.
    for source in &initial {
        let keys = match list_source_keys(callback, region, source).await {
            SourceListing::Keys(keys) => keys,
            // A bucket the object store ANSWERED about is an operational issue with the
            // stream's source rather than the end of the stream: it goes on taking in
            // notifications, and the issue stands as an alert until the scan of another round
            // clears it ("alerts are cleared when the issue is resolved").
            SourceListing::Refused(refusal) => {
                let message = format!(
                    "The Amazon S3 source {} this ingestion reads cannot be read",
                    source.bucket
                );
                with_stream(&state, domain_name, stream_id, |stream| {
                    stream.progress.active_alerts =
                        vec![ingestion_issue(refusal_code(refusal), message)];
                    stream.progress.updated_at = SystemTime::now();
                });
                continue;
            }
            SourceListing::Unanswered => continue,
        };
        let counted = ingest_keys(callback, region, &state, &plan, &source.bucket, &keys).await;
        if !record_stream_round(&state, domain_name, stream_id, counted) {
            return;
        }
    }

    // ... and then the notifications, for as long as the stream is there to take them: "the
    // stream continues to ingest data until you delete it".
    loop {
        if !stream_is_running(&state, domain_name, stream_id) {
            return;
        }
        match drain_notifications(
            callback,
            region,
            &queue_arn,
            &state,
            &plan,
            domain_name,
            stream_id,
        )
        .await
        {
            Some(counted) => {
                if !record_stream_round(&state, domain_name, stream_id, counted) {
                    return;
                }
            }
            // Nothing answered the queue read, so there is no queue of this emulator to take
            // notifications from: the stream keeps the status it reached and this task stops
            // rather than spinning on a read nothing serves.
            None => return,
        }
        ::tokio::time::sleep(STREAM_POLL_PAUSE).await;
    }
}

/// The issue code this API reports for a source the object store refused.
fn refusal_code(refusal: SourceRefusal) -> &'static str {
    match refusal {
        SourceRefusal::NotFound => INGESTION_ISSUE_SOURCE_NOT_FOUND,
        SourceRefusal::AccessDenied => INGESTION_ISSUE_SOURCE_ACCESS_DENIED,
    }
}

/// Read and write the job `job_id` of `domain_name` under the store guard, with whatever the
/// clock already owed that domain materialised first; `None` where the domain or the job is
/// no longer held.
fn with_job<R>(
    state: &::engine::ServiceState<ServiceState>,
    domain_name: &str,
    job_id: &str,
    change: impl FnOnce(&mut IngestionJobRecord) -> R,
) -> Option<R> {
    let mut store = state.lock();
    let domain = store.settled_mut(domain_name, SystemTime::now())?;
    Some(change(domain.ingestion_jobs.get_mut(job_id)?))
}

/// [`with_job`] for a stream.
fn with_stream<R>(
    state: &::engine::ServiceState<ServiceState>,
    domain_name: &str,
    stream_id: &str,
    change: impl FnOnce(&mut IngestionStreamRecord) -> R,
) -> Option<R> {
    let mut store = state.lock();
    let domain = store.settled_mut(domain_name, SystemTime::now())?;
    Some(change(domain.ingestion_streams.get_mut(stream_id)?))
}

/// Whether the stream `stream_id` is still one this task ingests for: it is there, and it has
/// not been released.
fn stream_is_running(
    state: &::engine::ServiceState<ServiceState>,
    domain_name: &str,
    stream_id: &str,
) -> bool {
    with_stream(state, domain_name, stream_id, |stream| stream.is_running()) == Some(true)
}

/// Add one ingestion round's outcome to the stream `stream_id`, answering whether the stream
/// is still there to add it to.
fn record_stream_round(
    state: &::engine::ServiceState<ServiceState>,
    domain_name: &str,
    stream_id: &str,
    counted: IngestionCounts,
) -> bool {
    if counted.is_empty() {
        return stream_is_running(state, domain_name, stream_id);
    }
    with_stream(state, domain_name, stream_id, |stream| {
        stream.progress.statistics.add(counted);
        stream.progress.updated_at = SystemTime::now();
        // Everything the stream has received so far is indexed, which is what this state
        // reports; the next notification takes it back to indexing.
        stream.progress.state = super::ingestion::INGESTION_STATE_COMPLETE.to_string();
    })
    .is_some()
}

/// Look again until the domain an ingestion writes into has a cluster up, answering whether
/// it ever had.
///
/// A domain whose nodes are still being provisioned has nothing to write into
/// ([`Domain::cluster_is_up`]); a domain the store no longer holds never will.
async fn destination_is_ready(
    state: &::engine::ServiceState<ServiceState>,
    domain_name: &str,
) -> bool {
    for _ in 0..DESTINATION_ATTEMPTS {
        // Read under the guard and released again before the pause below, so a caller is
        // never held up by this wait.
        let up = {
            let mut store = state.lock();
            store
                .settled_mut(domain_name, SystemTime::now())
                .map(|domain| domain.cluster_is_up())
        };
        match up {
            Some(true) => return true,
            Some(false) => {}
            None => return false,
        }
        ::tokio::time::sleep(DESTINATION_PAUSE).await;
    }
    false
}

/// Read each of `keys` out of `bucket` and index what it holds into the ingestion's
/// destination, answering what that round accounted for.
///
/// BOUNDED on both axes, whoever named the keys: at most [`MAX_OBJECTS_PER_ROUND`] of them
/// are read at all — the listing is clamped to that many by the object store itself, and a
/// caller-written notification body is clamped to it here — and they are read in chunks of
/// [`INGEST_CHUNK`], each chunk written into the index before the next is read, so the memory
/// one call holds is bounded by the chunk and not by the key count.
async fn ingest_keys(
    callback: &EmbeddedEmulator,
    region: &str,
    state: &::engine::ServiceState<ServiceState>,
    plan: &Plan,
    bucket: &str,
    keys: &[String],
) -> IngestionCounts {
    let name = bucket_name(bucket);
    let bound = usize::try_from(MAX_OBJECTS_PER_ROUND).unwrap_or_default();
    let keys = keys.get(..keys.len().min(bound)).unwrap_or_default();
    let mut counted = IngestionCounts::default();
    for chunk in keys.chunks(INGEST_CHUNK) {
        counted.add(ingest_chunk(callback, region, state, plan, &name, chunk).await);
    }
    counted
}

/// [`ingest_keys`] for ONE chunk of keys: the read, the index write and the accounting for at
/// most [`INGEST_CHUNK`] objects.
async fn ingest_chunk(
    callback: &EmbeddedEmulator,
    region: &str,
    state: &::engine::ServiceState<ServiceState>,
    plan: &Plan,
    bucket: &str,
    keys: &[String],
) -> IngestionCounts {
    // One entry per object read: its key and the documents it holds, under the ids they are
    // indexed by.
    let mut offered: Vec<(String, Vec<(String, ::serde_json::Value)>)> = Vec::new();
    let mut failures: Vec<(String, String)> = Vec::new();
    let mut unanswered = 0i64;
    for key in keys {
        match read_object(callback, region, bucket, key, None, MAX_OBJECT_BYTES).await {
            ObjectRead::Served(bytes) => match source_documents(key, &bytes) {
                Some(documents) => offered.push((key.clone(), documents)),
                None => failures.push((key.clone(), NO_DOCUMENT.to_string())),
            },
            ObjectRead::Absent => failures.push((key.clone(), OBJECT_ABSENT.to_string())),
            ObjectRead::Denied => failures.push((key.clone(), OBJECT_DENIED.to_string())),
            ObjectRead::Unreadable => {
                failures.push((key.clone(), OBJECT_UNREADABLE.to_string()));
            }
            // Nothing answered this read, so nothing is known about the object: it is counted
            // neither as ingested nor as failed.
            ObjectRead::Unanswered => unanswered = unanswered.saturating_add(1),
        }
    }

    let now = SystemTime::now();
    let mut store = state.lock();
    // The documents are written into the domain the ingestion belongs to; one the store no
    // longer holds took nothing, so this round accounted for nothing.
    let Some(domain) = store.settled_mut(&plan.domain_name, now) else {
        return IngestionCounts::default();
    };

    // An OBJECT is the unit the statistics count, so one is ingested once the index has taken
    // every document it holds, and not ingested when it has not — whatever reason the index
    // had for not taking one.
    let mut ingested = 0i64;
    let mut refused: Vec<(String, String)> = Vec::new();
    for (key, documents) in &offered {
        let mut reason: Option<String> = None;
        for (id, document) in documents {
            if let Err(refusal) =
                write_document(domain, plan, &plan.index_name, id, document, now)
            {
                reason.get_or_insert(refusal);
            }
        }
        match reason {
            None => ingested = ingested.saturating_add(1),
            Some(reason) => refused.push((key.clone(), reason)),
        }
    }

    // "The name of the index where documents that fail to be ingested are recorded": one
    // record per object this round could not ingest, under the object's own key, so a reader
    // of that index sees which object failed and why. An index that will not take the record
    // either leaves the count as the only report of it.
    if let Some(failure_index) = plan.failure_index_name.as_deref() {
        for (key, reason) in failures.iter().chain(refused.iter()) {
            let record = failure_record(bucket, key, reason);
            if let Err(refusal) = write_document(domain, plan, failure_index, key, &record, now)
            {
                ::tracing::warn!(
                    index = failure_index,
                    key = %key,
                    %refusal,
                    "an ingestion failure could not be recorded in the failure index"
                );
            }
        }
    }

    let discovered = i64::try_from(keys.len())
        .unwrap_or(i64::MAX)
        .saturating_sub(unanswered);
    IngestionCounts {
        discovered,
        ingested,
        failed: i64::try_from(failures.len())
            .unwrap_or(i64::MAX)
            .saturating_add(i64::try_from(refused.len()).unwrap_or(i64::MAX)),
    }
}

/// Write one document into `index_name` of `domain`, answering why the cluster would not take
/// it.
///
/// Through [`ingest::index_into`], the one data-plane write path of this service, so an
/// ingested document lands exactly as the same document written over the domain's own wire
/// would: the index is created if the domain does not hold it, the index's mappings and
/// blocks judge the document, and a domain with fine-grained access control switched on
/// decides on the identity the ingestion writes as.
fn write_document(
    domain: &mut Domain,
    plan: &Plan,
    index_name: &str,
    document_id: &str,
    document: &::serde_json::Value,
    now: SystemTime,
) -> Result<(), String> {
    let body = document.to_string();
    let write = DocumentWrite {
        domain: &plan.domain_arn,
        index_name,
        document_id: Some(document_id),
        document: body.as_bytes(),
        principal_arn: &plan.writer_arn,
        now,
    };
    ingest::index_into(domain, &write)
        .map(|_| ())
        .map_err(|refusal| match refusal {
            WriteRefusal::Unavailable { message } => message,
            WriteRefusal::Rejected {
                error_type,
                message,
            } => format!("{error_type}: {message}"),
        })
}

/// Take in one batch of the notifications the queue `queue_arn` holds, ingesting the objects
/// they name; `None` when nothing answered the queue read.
async fn drain_notifications(
    callback: &EmbeddedEmulator,
    region: &str,
    queue_arn: &str,
    state: &::engine::ServiceState<ServiceState>,
    plan: &Plan,
    domain_name: &str,
    stream_id: &str,
) -> Option<IngestionCounts> {
    let queue_url = ::service_common::sqs_client::queue_url_of_arn(queue_arn)?;
    // The ONE construction of this emulator's in-process Amazon SQS client, in the shared
    // module that owns it: this task holds the transport itself rather than a request's
    // context, which is the callback-taking form.
    let client = ::service_common::sqs_client::sqs_client_over_callback(callback, region);
    let answered = match client
        .receive_message()
        .queue_url(&queue_url)
        .max_number_of_messages(MAX_NOTIFICATIONS_PER_ROUND)
        .send()
        .await
    {
        Ok(answered) => answered,
        Err(error) => {
            ::tracing::debug!(
                error = ?error,
                "an ingestion stream's queue did not answer the notification read"
            );
            return None;
        }
    };

    let mut counted = IngestionCounts::default();
    // The keys ONE drain reads, across every message in the batch: a message body is written
    // by whoever sent it, so the round's own budget — not the record count of any one body —
    // is what bounds the work.
    let mut budget = usize::try_from(MAX_OBJECTS_PER_ROUND).unwrap_or_default();
    for message in answered.messages() {
        // Checked per message rather than per round, so a `DeleteIngestionStream` stops this
        // task in the middle of a batch rather than only between batches.
        if !stream_is_running(state, domain_name, stream_id) {
            return Some(counted);
        }
        for notified in notified_objects(message.body().unwrap_or_default()) {
            let taking = notified.keys.len().min(budget);
            let keys = notified.keys.get(..taking).unwrap_or_default();
            budget -= taking;
            counted.add(
                ingest_keys(callback, region, state, plan, &notified.bucket, keys).await,
            );
            if budget == 0 {
                break;
            }
        }
        // The notification has been taken in, so it is taken OFF the queue — what a consumer
        // of a queue does with a message it has processed.
        if let Some(receipt) = message.receipt_handle() {
            if let Err(error) = client
                .delete_message()
                .queue_url(&queue_url)
                .receipt_handle(receipt)
                .send()
                .await
            {
                ::tracing::debug!(
                    error = ?error,
                    "an ingestion stream could not take a processed notification off its queue"
                );
            }
        }
    }
    Some(counted)
}
