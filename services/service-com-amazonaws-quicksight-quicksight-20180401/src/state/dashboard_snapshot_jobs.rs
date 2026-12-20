// SPDX-License-Identifier: CC0-1.0

//! Dashboard snapshot jobs: what `StartDashboardSnapshotJob` records, and where the files
//! it rendered land.
//!
//! A job is identified by `(AwsAccountId, DashboardId, SnapshotJobId)` — the account, the
//! dashboard the snapshot is of, and the id the caller chose for the job. The model
//! documents that id as "unique to the dashboard while the job is running. You can reuse
//! this ID for another job 24 hours after the current job is completed", so a job of that
//! id still inside that window is what a second start conflicts with, and one past it is
//! replaced rather than refused.
//!
//! The job's work is done where it is recorded: every file the request asks for is RENDERED
//! out of the dashboard record this store holds, as the request's own sheet selections
//! choose ([`super::snapshot_documents`]), at the instant the job is recorded — so the
//! snapshot is a snapshot, and a later change to the dashboard does not reach a job already
//! started.
//!
//! ## Where the files land
//!
//! A job whose `SnapshotConfiguration` names an S3 destination has its rendered files stored
//! in THAT bucket, through the one in-process Amazon S3 client this tree keeps
//! (`service_common::s3_client`), and `DescribeDashboardSnapshotJobResult` reports the
//! `s3://` URI of each one. The delivery is owed from the instant the job's completion falls
//! due, whether or not anybody polls, and is made by the job's own readers before they
//! report ([`deliver_due_snapshot_files`]) — so a read that reports the job terminal reports
//! files the object store really holds. A job that names no destination has nowhere to land
//! and reports its file groups with no S3 result.

use std::time::Instant;

use super::*;
use crate::ops::types::{
    AnonymousUserSnapshotJobResult, SnapshotAnonymousUserRedacted, SnapshotConfiguration,
    SnapshotDestinationConfiguration, SnapshotFile, SnapshotJobErrorInfo, SnapshotJobResult,
    SnapshotJobResultErrorInfo, SnapshotJobResultFileGroup, SnapshotJobS3Result,
    SnapshotS3DestinationConfiguration, SnapshotUserConfiguration,
    SnapshotUserConfigurationRedacted,
};

/// `SnapshotJobStatus` of a job that has been accepted and has not started yet (model enum
/// `com.amazonaws.quicksight#SnapshotJobStatus`).
pub const SNAPSHOT_JOB_STATUS_QUEUED: &str = "QUEUED";

/// `SnapshotJobStatus` of a job that is running (same model enum).
pub const SNAPSHOT_JOB_STATUS_RUNNING: &str = "RUNNING";

/// `SnapshotJobStatus` of a job that finished successfully (same model enum).
pub const SNAPSHOT_JOB_STATUS_COMPLETED: &str = "COMPLETED";

/// `SnapshotJobStatus` of a job that finished without its files (same model enum).
pub const SNAPSHOT_JOB_STATUS_FAILED: &str = "FAILED";

/// `SnapshotFileFormatType` naming a Portable Document Format file (model enum
/// `com.amazonaws.quicksight#SnapshotFileFormatType`).
pub const SNAPSHOT_FILE_FORMAT_PDF: &str = "PDF";

/// `SnapshotFileFormatType` naming a comma-separated values file (same model enum).
pub const SNAPSHOT_FILE_FORMAT_CSV: &str = "CSV";

/// `SnapshotFileFormatType` naming an Excel workbook (same model enum).
pub const SNAPSHOT_FILE_FORMAT_EXCEL: &str = "EXCEL";

/// `SnapshotFileSheetSelectionScope` naming a selection of every visual on the sheet (model
/// enum `com.amazonaws.quicksight#SnapshotFileSheetSelectionScope`).
pub const SHEET_SELECTION_SCOPE_ALL_VISUALS: &str = "ALL_VISUALS";

/// How long a snapshot job stays `QUEUED` before the clock owes it the run. Chosen
/// (QuickSight publishes no duration), and a third of the whole span, so a caller polling
/// straight after the start still observes the status the start reported.
pub const DASHBOARD_SNAPSHOT_JOB_QUEUE_SPAN: Duration = Duration::from_secs(1);

/// How long a snapshot job runs before the clock owes it its terminal status. Chosen
/// (QuickSight publishes no duration): long enough that a caller polling straight after the
/// start observes the job before it finishes, short enough to be over by the time anything
/// polls twice.
pub const DASHBOARD_SNAPSHOT_JOB_SPAN: Duration = Duration::from_secs(3);

/// How long after a job finishes its `SnapshotJobId` stays taken. The model documents it:
/// "This ID is unique to the dashboard while the job is running. You can reuse this ID for
/// another job 24 hours after the current job is completed."
pub const DASHBOARD_SNAPSHOT_JOB_ID_REUSE_SPAN: Duration = Duration::from_secs(24 * 60 * 60);

/// How many snapshot jobs one account may have running at once. The model documents the
/// allowance: "By default, 12 jobs can run simlutaneously in one Amazon Web Services
/// account… When a new StartDashboardSnapshotJob is created and there are already 12 jobs
/// with the RUNNING status, the new job request fails and returns a LimitExceededException
/// error."
pub const MAX_CONCURRENT_DASHBOARD_SNAPSHOT_JOBS: usize = 12;

/// The TOTAL number of snapshot jobs this emulator holds, across every account — the process
/// bound, for the same reason as [`MAX_ASSET_BUNDLE_EXPORT_JOBS`]: every part of the store
/// key comes from the request, so a per-account ceiling alone would be reset by varying the
/// account.
pub const MAX_DASHBOARD_SNAPSHOT_JOBS: usize = 10_000;

/// How long a delivery claimed by one caller stays claimed before another may take it over.
/// Chosen: generous beside the in-process write it covers, so a caller that was interrupted
/// mid-write does not leave the files owed for good.
const SNAPSHOT_DELIVERY_CLAIM_SPAN: Duration = Duration::from_secs(30);

/// A stored dashboard snapshot job: what `StartDashboardSnapshotJob` recorded, which is what
/// every later read of that job reports.
///
/// The rendered files travel on the record rather than beside it, so a read of the job and
/// the objects its delivery stores cannot disagree about what was snapshotted.
#[derive(Debug, Clone)]
pub struct DashboardSnapshotJobRecord {
    pub arn: String,
    pub snapshot_job_id: String,
    pub aws_account_id: String,
    pub dashboard_id: String,
    pub created_time: DateTime,
    /// When the job's status last changed — the instant the start recorded it until its
    /// delivery settles, and the instant of that settlement from then on.
    pub last_updated_time: DateTime,
    /// The configuration the request submitted, held as given: it is what a read reports
    /// back and what names the files the job rendered.
    pub snapshot_configuration: SnapshotConfiguration,
    /// The user configuration the request submitted. Reported REDACTED
    /// ([`Self::redacted_user_configuration`]): the read's own shape carries the row-level
    /// permission tag KEYS alone, never the values the start was given.
    pub user_configuration: Option<SnapshotUserConfiguration>,
    /// The files the job rendered, in the order the request's file groups name them.
    pub files: Vec<RenderedSnapshotFile>,
    /// When the clock owes this job its move out of [`SNAPSHOT_JOB_STATUS_QUEUED`]. Stored
    /// rather than waited on.
    pub starts_at: SystemTime,
    /// When the clock owes this job its terminal status, the same way.
    pub completes_at: SystemTime,
    /// How the files reach the destination the job was configured with.
    pub delivery: SnapshotDelivery,
}

/// One file a job rendered: the request's own description of it, the document itself, and
/// where that document is stored under the destination's prefix.
#[derive(Debug, Clone)]
pub struct RenderedSnapshotFile {
    /// The index of the file group this file belongs to, so the result reports one group per
    /// group the request named.
    pub file_group_index: usize,
    /// The file as the request described it — the sheets it selects and the format it is in
    /// — which is what a result reports back.
    pub file: SnapshotFile,
    /// The object key this file is stored under, relative to the destination bucket.
    pub key: String,
    /// The media type the object is stored with.
    pub media_type: &'static str,
    /// The rendered document. Refcounted, so storing or reporting it costs no copy.
    pub document: ::bytes::Bytes,
}

/// How a job's rendered files reach the bucket the request named.
#[derive(Debug, Clone)]
pub enum SnapshotDelivery {
    /// The job named no S3 destination, so its files land nowhere.
    NoDestination,
    /// The destination the job named, with the files still owed to it.
    Owed(SnapshotS3DestinationConfiguration),
    /// A caller holds the write to that destination, since the instant recorded.
    InFlight(SnapshotS3DestinationConfiguration, Instant),
    /// The object store TOOK every file of the job.
    Stored(SnapshotS3DestinationConfiguration),
    /// The object store ANSWERED a refusal of the write, so the job has no files where it
    /// was configured to put them.
    Refused(SnapshotS3DestinationConfiguration),
}

impl SnapshotDelivery {
    /// The destination this delivery writes to, for a job that named one.
    pub fn destination(&self) -> Option<&SnapshotS3DestinationConfiguration> {
        match self {
            Self::NoDestination => None,
            Self::Owed(destination)
            | Self::InFlight(destination, _)
            | Self::Stored(destination)
            | Self::Refused(destination) => Some(destination),
        }
    }
}

impl DashboardSnapshotJobRecord {
    /// This job's `SnapshotJobStatus` as of `now`: queued until the run falls due, running
    /// until its completion does, and from then on the outcome of the delivery it owed —
    /// failed only where the object store answered that it would not take the files.
    pub fn job_status_at(&self, now: SystemTime) -> &'static str {
        if now < self.starts_at {
            SNAPSHOT_JOB_STATUS_QUEUED
        } else if now < self.completes_at {
            SNAPSHOT_JOB_STATUS_RUNNING
        } else if matches!(self.delivery, SnapshotDelivery::Refused(_)) {
            SNAPSHOT_JOB_STATUS_FAILED
        } else {
            SNAPSHOT_JOB_STATUS_COMPLETED
        }
    }

    /// Whether this job has reached a terminal status as of `now` — what makes its result
    /// readable at all.
    pub fn is_terminal_at(&self, now: SystemTime) -> bool {
        now >= self.completes_at
    }

    /// Whether another job may take this one's `SnapshotJobId` as of `now`: the id is the
    /// job's while it runs and for [`DASHBOARD_SNAPSHOT_JOB_ID_REUSE_SPAN`] after it
    /// finished.
    pub fn id_is_reusable_at(&self, now: SystemTime) -> bool {
        now >= self.completes_at + DASHBOARD_SNAPSHOT_JOB_ID_REUSE_SPAN
    }

    /// The user configuration a read of this job reports: the row-level permission tag KEYS
    /// of each anonymous user the start was given, and never the values it carried.
    pub fn redacted_user_configuration(&self) -> Option<SnapshotUserConfigurationRedacted> {
        let anonymous_users = self.user_configuration.as_ref()?.anonymous_users.as_ref()?;
        Some(SnapshotUserConfigurationRedacted {
            anonymous_users: Some(
                anonymous_users
                    .iter()
                    .map(|user| SnapshotAnonymousUserRedacted {
                        row_level_permission_tag_keys: user.row_level_permission_tags.as_ref().map(
                            |tags| tags.iter().map(|tag| tag.key.clone()).collect::<Vec<_>>(),
                        ),
                    })
                    .collect(),
            ),
        })
    }

    /// The `SnapshotJobResult` a read of this job's result reports: one file group per group
    /// the request named, each carrying the files it asked for and — for a job configured
    /// with a destination — the S3 result of landing them there.
    ///
    /// The files are reported under the ANONYMOUS user the job was started for: this
    /// emulator's snapshot jobs are started for anonymous users, which is the only user kind
    /// `StartDashboardSnapshotJob` takes a configuration for.
    pub fn result(&self) -> SnapshotJobResult {
        SnapshotJobResult {
            anonymous_users: Some(vec![AnonymousUserSnapshotJobResult {
                file_groups: Some(self.result_file_groups()),
            }]),
            // A job started for anonymous users has no registered user's result; the member
            // reports the result of a job one started, and nothing here starts one.
            registered_users: None,
        }
    }

    /// The file groups [`Self::result`] reports, in the order the request named them.
    fn result_file_groups(&self) -> Vec<SnapshotJobResultFileGroup> {
        let group_count = self
            .files
            .iter()
            .map(|rendered| rendered.file_group_index + 1)
            .max()
            .unwrap_or_default();
        (0..group_count)
            .map(|index| {
                let group: Vec<&RenderedSnapshotFile> = self
                    .files
                    .iter()
                    .filter(|rendered| rendered.file_group_index == index)
                    .collect();
                SnapshotJobResultFileGroup {
                    files: Some(group.iter().map(|rendered| rendered.file.clone()).collect()),
                    s3_results: self.s3_results(&group),
                }
            })
            .collect()
    }

    /// The S3 results of one file group: one per file the group holds, reporting the URI the
    /// object was stored at, or what the object store answered about it.
    ///
    /// `None` for a job that named no destination: there is no S3 result to report about a
    /// delivery nothing was configured for.
    fn s3_results(&self, group: &[&RenderedSnapshotFile]) -> Option<Vec<SnapshotJobS3Result>> {
        let destination = self.delivery.destination()?;
        Some(
            group
                .iter()
                .map(|rendered| SnapshotJobS3Result {
                    s3_destination_configuration: Some(destination.clone()),
                    s3_uri: matches!(self.delivery, SnapshotDelivery::Stored(_)).then(|| {
                        snapshot_s3_uri(
                            &destination.bucket_configuration.bucket_name,
                            &rendered.key,
                        )
                    }),
                    error_info: match self.delivery {
                        SnapshotDelivery::Refused(_) => Some(vec![SnapshotJobResultErrorInfo {
                            error_message: Some(snapshot_delivery_refused_message(
                                &destination.bucket_configuration.bucket_name,
                                &rendered.key,
                            )),
                            // `SnapshotJobResultErrorInfo$ErrorType` is the specific type of
                            // the error, and the types the model documents are about the
                            // user's access to the dashboard and its data rather than about
                            // a destination the job could not write to, so this refusal
                            // reports none rather than an unmodelled value.
                            error_type: None,
                        }]),
                        _ => None,
                    },
                })
                .collect(),
        )
    }

    /// The error a read of a FAILED job reports: a job whose files the object store would
    /// not take could not be completed, and the error says so.
    pub fn error_info_at(&self, now: SystemTime) -> Option<SnapshotJobErrorInfo> {
        if self.job_status_at(now) != SNAPSHOT_JOB_STATUS_FAILED {
            return None;
        }
        let destination = self.delivery.destination()?;
        Some(SnapshotJobErrorInfo {
            error_message: Some(snapshot_delivery_refused_message(
                &destination.bucket_configuration.bucket_name,
                self.files.first().map(|file| file.key.as_str())?,
            )),
            // Same standing as the per-file error type above: the documented values are
            // about the user's access, not about the destination.
            error_type: None,
        })
    }
}

impl ComAmazonawsQuicksightQuicksight20180401State {
    /// The snapshot job a call addressing `(aws_account_id, dashboard_id, snapshot_job_id)`
    /// reaches, if the account holds one under that id for that dashboard.
    pub fn dashboard_snapshot_job(
        &self,
        aws_account_id: &str,
        dashboard_id: &str,
        snapshot_job_id: &str,
    ) -> Option<&DashboardSnapshotJobRecord> {
        self.dashboard_snapshot_jobs.get(&(
            aws_account_id.to_string(),
            dashboard_id.to_string(),
            snapshot_job_id.to_string(),
        ))
    }

    /// How many of `aws_account_id`'s snapshot jobs are running as of `now` — what
    /// [`MAX_CONCURRENT_DASHBOARD_SNAPSHOT_JOBS`] is checked against.
    pub fn running_dashboard_snapshot_jobs(&self, aws_account_id: &str, now: SystemTime) -> usize {
        self.dashboard_snapshot_jobs
            .values()
            .filter(|record| {
                record.aws_account_id == aws_account_id
                    && record.job_status_at(now) == SNAPSHOT_JOB_STATUS_RUNNING
            })
            .count()
    }
}

/// The ARN of a dashboard snapshot job:
/// `.../dashboard/<DashboardId>/snapshot-job/<SnapshotJobId>` — the job's id is unique
/// inside the dashboard it snapshots, so the dashboard it belongs to is part of its ARN.
pub fn dashboard_snapshot_job_arn(
    region: &str,
    aws_account_id: &str,
    dashboard_id: &str,
    snapshot_job_id: &str,
) -> String {
    quicksight_arn(
        region,
        aws_account_id,
        &format!("dashboard/{dashboard_id}/snapshot-job/{snapshot_job_id}"),
    )
}

/// The object key one rendered file of a job is stored under, below the destination's own
/// `BucketPrefix`: the dashboard the snapshot is of, the job that made it, and the file's
/// position among the job's files with the extension its format gives it.
///
/// ONE place states the form, so the key a delivery writes and the URI a result reports
/// cannot disagree about it.
pub fn snapshot_object_key(
    bucket_prefix: &str,
    dashboard_id: &str,
    snapshot_job_id: &str,
    ordinal: usize,
    extension: &str,
) -> String {
    let prefix = bucket_prefix.trim_end_matches('/');
    format!("{prefix}/{dashboard_id}/{snapshot_job_id}/{ordinal}.{extension}")
}

/// The `s3://` URI of one stored file — the form every S3 location of this emulator is
/// written in (`service_common::s3_uri`).
pub fn snapshot_s3_uri(bucket: &str, key: &str) -> String {
    format!("s3://{bucket}/{key}")
}

/// The resource kind a refusal about a snapshot job names, as this service names the job
/// elsewhere — the kind [`arn_not_found_message`] and [`arn_exists_message`] render.
pub const DASHBOARD_SNAPSHOT_JOB: &str = "DashboardSnapshotJob";

/// The `SnapshotConfiguration` a job is recorded with, out of the one its start was given —
/// which is what every later read of the job reports.
///
/// RECORDED behaviour: QuickSight reports the DESTINATION configuration whether or not the
/// request carried one, so a job started with no S3 destination reports an empty
/// `S3Destinations` list rather than no destination configuration at all. Everything else is
/// the configuration as submitted.
pub fn recorded_snapshot_configuration(
    configuration: SnapshotConfiguration,
) -> SnapshotConfiguration {
    let s3_destinations = configuration
        .destination_configuration
        .as_ref()
        .and_then(|destination| destination.s3_destinations.clone())
        .unwrap_or_default();
    SnapshotConfiguration {
        destination_configuration: Some(SnapshotDestinationConfiguration {
            s3_destinations: Some(s3_destinations),
        }),
        ..configuration
    }
}

/// What a read of a snapshot job the dashboard holds none of is refused with.
///
/// RECORDED behaviour: QuickSight states this one as a fixed sentence about the requested
/// job, naming neither the id the request carried nor the job's ARN.
pub fn snapshot_job_not_found_message() -> String {
    "Requested dashboard snapshot job could not be found.".to_string()
}

/// What a start refuses with when the `SnapshotJobId` it names is still taken by a job of
/// that dashboard.
///
/// RECORDED behaviour: QuickSight states this one as a fixed sentence about the job, naming
/// neither the id the request carried nor the job holding it.
pub fn snapshot_job_exists_message() -> String {
    "Snapshot Job already exist".to_string()
}

/// What a start refuses with when a sheet selection names a sheet the dashboard's version
/// does not present: the snapshot is of THAT dashboard's sheets, so a selection outside them
/// names a sheet that is not there — a MISSING RESOURCE, not a malformed parameter.
///
/// RECORDED behaviour: QuickSight names only the sheet id the request carried; the dashboard
/// the request addressed is not interpolated into the sentence.
pub fn snapshot_sheet_not_found_message(sheet_id: &str) -> String {
    format!("Sheet {sheet_id} was not found in dashboard")
}

/// What a start refuses with when the request names no anonymous user to generate the
/// snapshot for. The model documents the configuration as describing "the users that the
/// dashboard snapshot is generated for", and a snapshot generated for nobody has no user to
/// resolve the dashboard's row-level security against.
///
/// RECORDED behaviour: QuickSight states this one as a fixed sentence, naming nothing the
/// request or the store carries.
pub fn snapshot_user_configuration_message() -> String {
    "No anonymous user objects were defined. At least one should even if it is empty".to_string()
}

/// What a start refuses with when the account already has as many jobs running as it may.
pub fn snapshot_job_limit_message(aws_account_id: &str, allowance: usize) -> String {
    format!(
        "Account {aws_account_id} already has {allowance} dashboard snapshot jobs running, which \
         is the maximum that can run simultaneously"
    )
}

/// What a read of the RESULT of a job that has not finished is answered with. The model
/// documents it: a job that "has not finished running" is answered with "a message that says
/// Dashboard Snapshot Job with id has not reached a terminal state."
pub fn snapshot_job_not_terminal_message(snapshot_job_id: &str) -> String {
    format!("Dashboard Snapshot Job with id {snapshot_job_id} has not reached a terminal state.")
}

/// What a result states about a file the object store would not take.
pub fn snapshot_delivery_refused_message(bucket: &str, key: &str) -> String {
    format!("The snapshot file could not be written to s3://{bucket}/{key}")
}

/// Make the delivery the job named owes, when the clock has completed it and nobody else
/// holds the work.
///
/// Called by the job's own readers before they report: the delivery was owed from the
/// instant the job's completion fell due, whether or not anybody polled, and making it here
/// is what keeps the files in place by the time a read reports the job terminal. A job that
/// owes no delivery, has had it made, or whose delivery is held by another caller is left
/// exactly as it was found — and a write NOTHING answered (no object store is mounted in
/// this assembly) leaves the delivery owed rather than recording a refusal nobody reported.
///
/// Call it with NO state guard held — it awaits.
pub async fn deliver_due_snapshot_files<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    aws_account_id: &str,
    dashboard_id: &str,
    snapshot_job_id: &str,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let key = (
        aws_account_id.to_string(),
        dashboard_id.to_string(),
        snapshot_job_id.to_string(),
    );
    let now = SystemTime::now();
    // The guard is released before anything is written, so this service's store is never
    // held across a call into another service's.
    let claimed = {
        let mut store = state.lock();
        claim_delivery(&mut store, &key, now)
    };
    let Some(claim) = claimed else {
        return;
    };
    let stored = write_snapshot_files(callback, &claim).await;
    let mut store = state.lock();
    let Some(record) = store.dashboard_snapshot_jobs.get_mut(&key) else {
        return;
    };
    let SnapshotDelivery::InFlight(destination, _) = record.delivery.clone() else {
        return;
    };
    record.delivery = match stored {
        Some(true) => SnapshotDelivery::Stored(destination),
        Some(false) => SnapshotDelivery::Refused(destination),
        // Nothing answered the write, so nothing is established: the files stay owed and the
        // next read tries again.
        None => SnapshotDelivery::Owed(destination),
    };
    if stored.is_some() {
        record.last_updated_time = now_timestamp(SystemTime::now());
    }
}

/// One claimed delivery: where the files go and what they carry.
struct ClaimedSnapshotDelivery {
    region: String,
    bucket: String,
    /// The objects this delivery writes, in order: each one's key, media type and document.
    objects: Vec<(String, &'static str, ::bytes::Bytes)>,
}

/// Claim the delivery of the job named, or `None` when it owes none, when it has been made,
/// or when another caller holds a claim on it that is not stale.
///
/// The claim is the write that makes a delivery exactly once: it moves the job's delivery to
/// [`SnapshotDelivery::InFlight`] under the state lock, so only one caller is ever handed the
/// work and a poll in flight is not duplicated by the next one.
fn claim_delivery(
    store: &mut ComAmazonawsQuicksightQuicksight20180401State,
    key: &(String, String, String),
    now: SystemTime,
) -> Option<ClaimedSnapshotDelivery> {
    let record = store.dashboard_snapshot_jobs.get_mut(key)?;
    if !record.is_terminal_at(now) {
        return None;
    }
    let destination = match &record.delivery {
        SnapshotDelivery::Owed(destination) => destination.clone(),
        SnapshotDelivery::InFlight(destination, since)
            if since.elapsed() >= SNAPSHOT_DELIVERY_CLAIM_SPAN =>
        {
            destination.clone()
        }
        _ => return None,
    };
    let objects = record
        .files
        .iter()
        .map(|rendered| {
            (
                rendered.key.clone(),
                rendered.media_type,
                rendered.document.clone(),
            )
        })
        .collect();
    let bucket_configuration = destination.bucket_configuration.clone();
    record.delivery = SnapshotDelivery::InFlight(destination, Instant::now());
    Some(ClaimedSnapshotDelivery {
        region: bucket_configuration.bucket_region.clone(),
        bucket: bucket_configuration.bucket_name.clone(),
        objects,
    })
}

/// Write the objects of one claimed delivery, and report what the object store answered.
///
/// `Some(true)` when it took every object, `Some(false)` when it ANSWERED a refusal of one —
/// the bucket is not there, or the write is not permitted — which is a job that could not
/// store its files. `None` when nothing answered the write at all, so nothing is established.
async fn write_snapshot_files(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    claim: &ClaimedSnapshotDelivery,
) -> Option<bool> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata as _;

    // The Region reaches the endpoint URL's authority, so a value that is not a Region LABEL
    // is no address to write to and nothing is asked of any store for it.
    let region = ::service_common::arn::region_label(&claim.region)?;
    let client = ::service_common::s3_client::s3_client(callback, region);
    for (key, media_type, document) in &claim.objects {
        let written = client
            .put_object()
            .bucket(&claim.bucket)
            .key(key)
            .content_type(*media_type)
            .body(::aws_sdk_s3::primitives::ByteStream::from(document.clone()))
            .send()
            .await;
        match written {
            Ok(_) => {}
            Err(error) => match error.code() {
                // The store ANSWERED: this job's files cannot be stored where the request
                // configured them to go.
                Some(code) => {
                    ::tracing::warn!(
                        bucket = %claim.bucket,
                        code = %code,
                        "a dashboard snapshot file was refused by the emulator's Amazon S3"
                    );
                    return Some(false);
                }
                // Nothing answered the write — the same reading
                // `service_common::s3_object_read` gives a read nothing answered.
                None => {
                    ::tracing::warn!(
                        bucket = %claim.bucket,
                        "nothing answered a dashboard snapshot file write: this emulator has no \
                         Amazon S3 to store it in"
                    );
                    return None;
                }
            },
        }
    }
    Some(true)
}
