// SPDX-License-Identifier: CC0-1.0

//! The campaign asset export tasks this service records, the ZIP archive each one
//! packages, and the address that archive is served from.
//!
//! `StartCampaignAssetExportTask` "packages a campaign's assets into a single
//! downloadable ZIP archive", and "every campaign is exportable, including one never
//! activated, because renderable assets are composed on demand at export time rather than
//! requiring finished, launched deliverables". So the archive is ASSEMBLED HERE, out of
//! the records this service holds for the campaign the task names: the campaign itself
//! and the asset blueprints of the template it was created from, with each blueprint
//! field that shows a `CampaignSetting` composed from the value the campaign carries for
//! that setting. Nothing is read from outside this store.
//!
//! An asset blueprint whose fields draw on a campaign setting the campaign has not set
//! cannot be composed, so it is EXCLUDED from the archive and the manifest records why —
//! "all resolution, exclusion, and failure are determined by the execution and surfaced
//! only by GetCampaignAssetExportTask". The settings an asset can be blocked on are the
//! ones the activation issues are derived from, read through
//! [`setting_blocks_assets`], so a campaign that is missing a setting cannot be told one
//! thing by a read of the campaign and another by an export of it.
//!
//! The archive is assembled by the call that records the task, which is what makes it a
//! SNAPSHOT: a later change to the campaign does not reach a task already started.
//!
//! ## The address it is served from
//!
//! `GetCampaignAssetExportTask` reports `DownloadUrl`, a "presigned GET URL for the ZIP
//! archive", "freshly minted on each call and short-lived (<=15 minutes)". A URL this
//! emulator hands out has to be one a caller can follow, and no production AWS host
//! resolves to it, so the address is PRESIGNED against the base URL this emulator is
//! reached on ([`export_archive_url`]) and the archive's own object path travels in it
//! ([`export_archive_path`]), a path space no modelled operation binds.
//! `crate::service`'s archive route reads that path back through
//! [`export_archive_task_id`] and answers it with these bytes, so the URL this service
//! mints and the request it serves cannot disagree about which archive is named.
//!
//! ## What it costs
//!
//! A campaign keeps at most [`MAX_EXPORT_TASKS_PER_CAMPAIGN`] tasks — the oldest is
//! dropped when another is started — and one archive is capped at
//! [`MAX_EXPORT_ARCHIVE_BYTES`], charged as each file is composed, so neither a loop of
//! exports nor one large campaign can grow the emulator's heap without bound.

use std::io::Write;
use std::time::{Duration, SystemTime};

use ::serde_json::{json, Map, Value};

use super::*;
use crate::ops::types::CampaignAssetExportFailureReason;

/// `CampaignAssetExportTaskStatus` of a task that is still packaging — a member of
/// [`crate::ops::types::CAMPAIGN_ASSET_EXPORT_TASK_STATUS_VALUES`].
pub const EXPORT_TASK_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// `CampaignAssetExportTaskStatus` of a task whose archive is ready to download.
pub const EXPORT_TASK_STATUS_COMPLETED: &str = "COMPLETED";

/// `CampaignAssetExportTaskStatus` of a task that did not finish successfully.
pub const EXPORT_TASK_STATUS_FAILED: &str = "FAILED";

/// `CampaignAssetExportFailureCode` for an archive that could not be assembled, as that
/// enum documents it ("The archive could not be assembled or uploaded").
const EXPORT_FAILURE_PACKAGING_ERROR: &str = "PACKAGING_ERROR";

/// `CampaignAssetExportFailureCode` for content past the maximum export size ("The
/// resolvable content exceeded the maximum export size").
const EXPORT_FAILURE_EXPORT_TOO_LARGE: &str = "EXPORT_TOO_LARGE";

/// The id prefix of a campaign asset export task (`etsk-` + 13 characters of
/// `[A-Za-z0-9]`, from `CampaignAssetExportTaskId`'s `@pattern`).
const EXPORT_TASK_ID_PREFIX: &str = "etsk";

/// How many characters follow that prefix, from the same `@pattern`.
const EXPORT_TASK_ID_SUFFIX_CHARS: usize = 13;

/// The `ResourceType` an error about an export task reports — the resource's own name in
/// this service's model.
pub const CAMPAIGN_ASSET_EXPORT_TASK_RESOURCE_TYPE: &str = "CampaignAssetExportTask";

/// How long after the call that started it an export task's packaging is done.
///
/// `StartCampaignAssetExportTask` is "fire-and-return": the task is returned
/// `IN_PROGRESS` and a caller "polls GetCampaignAssetExportTask (roughly every 2-5
/// seconds) until the task reaches a terminal state", so the span is never zero and a
/// caller that polls straight away still sees the transient state. Nothing sleeps for
/// it: the due instant is stored and the status is derived from the clock.
pub const EXPORT_TASK_PACKAGING_SPAN: Duration = Duration::from_secs(3);

/// How long the address a completed task reports stays valid, as
/// `GetCampaignAssetExportTask` documents it: "The download URL is minted on each call
/// and is valid for at most 15 minutes".
pub const DOWNLOAD_URL_VALIDITY: Duration = Duration::from_secs(15 * 60);

/// The media type the archive is served as — the ZIP archive `DownloadUrl` addresses.
pub const EXPORT_ARCHIVE_MEDIA_TYPE: &str = "application/zip";

/// The first path segment every archive address carries, which is what makes a request
/// one the archive route serves rather than one of this model's own operations: no
/// operation of this service binds a URI under it (`smithy_query(query="digest")` lists
/// every bound route — this service's are all `/service/…/operation/…`).
pub const EXPORT_ARCHIVE_PATH_SEGMENT: &str = "partnercentral-campaign-asset-exports";

/// The suffix an archive object's path ends in — the ZIP archive it addresses.
const EXPORT_ARCHIVE_PATH_SUFFIX: &str = ".zip";

/// The most export tasks this emulator keeps for one campaign.
///
/// A ceiling, not a claim about AWS's published quota: it exists so a loop of exports
/// cannot grow the emulator's heap without bound. The oldest task is dropped when
/// another is started, so an address for a dropped task reaches no archive, exactly as
/// one for a task AWS no longer retains.
pub const MAX_EXPORT_TASKS_PER_CAMPAIGN: usize = 20;

/// The most bytes of composed content one archive may hold, charged as each file is
/// composed. Past it the task fails with `EXPORT_TOO_LARGE`, which is the modelled
/// failure for "the resolvable content exceeded the maximum export size".
pub const MAX_EXPORT_ARCHIVE_BYTES: usize = 4 * 1024 * 1024;

/// The file the campaign's own definition is written to, at the root of the archive.
const CAMPAIGN_MANIFEST_FILE: &str = "campaign.json";

/// The directory one composed asset's definition is written under.
const ASSETS_DIRECTORY: &str = "assets";

/// A stored campaign asset export task: what a read of one reports, and the archive its
/// execution packaged.
#[derive(Debug, Clone)]
pub struct CampaignAssetExportTaskRecord {
    /// The minted `CampaignAssetExportTaskId`.
    pub id: String,
    /// The catalog the task was started in; part of its store key's identity, because a
    /// `Catalog` names a different campaign space.
    pub catalog: String,
    /// The campaign whose assets were packaged. A read "authorizes on
    /// campaign/{CampaignId}", so a task reached through another campaign resolves to
    /// not-found.
    pub campaign_id: String,
    /// The `ClientToken` the call that started it carried, so a repeat of that call is
    /// one request and reports this same task.
    pub client_token: Option<String>,
    /// `CreatedAt` — when the task was created.
    pub created_at: SystemTime,
    /// The instant this task's packaging is done, from which its terminal status is
    /// derived ([`export_task_status`]).
    pub packaged_at: SystemTime,
    /// The archive the execution assembled, refcounted so announcing or serving one
    /// costs no copy of it. Empty when the execution failed.
    pub archive: ::bytes::Bytes,
    /// Why the execution failed, or `None` when it assembled the archive.
    pub failure: Option<ExportFailure>,
}

/// Why an export task's execution did not finish successfully: the machine-readable
/// cause and the sentence that explains it, as `CampaignAssetExportFailureReason`
/// carries them.
#[derive(Debug, Clone)]
pub struct ExportFailure {
    pub code: &'static str,
    pub message: String,
}

impl CampaignAssetExportTaskRecord {
    /// Whether this task's archive is ready to download at `now`: its packaging is done
    /// and it assembled one.
    pub fn completed(&self, now: SystemTime) -> bool {
        export_task_status(self, now) == EXPORT_TASK_STATUS_COMPLETED
    }
}

/// The task's `Status`, derived from the clock rather than stored: `IN_PROGRESS` until
/// its packaging is due, then the terminal status its execution reached.
///
/// Derived on every read, so the transition the clock owes is materialised at the instant
/// it was owed whether or not anybody polled for it.
pub fn export_task_status(
    record: &CampaignAssetExportTaskRecord,
    now: SystemTime,
) -> &'static str {
    if now < record.packaged_at {
        return EXPORT_TASK_STATUS_IN_PROGRESS;
    }
    match record.failure {
        Some(_) => EXPORT_TASK_STATUS_FAILED,
        None => EXPORT_TASK_STATUS_COMPLETED,
    }
}

/// The failure as the wire `CampaignAssetExportFailureReason` shape, which a read reports
/// only for a task whose status is `FAILED`.
pub fn export_failure_shape(failure: &ExportFailure) -> CampaignAssetExportFailureReason {
    CampaignAssetExportFailureReason {
        code: failure.code.to_string(),
        message: failure.message.clone(),
    }
}

impl ComAmazonawsPartnercentralmarketingAwspartnerdemandgeneratorState {
    /// Mint a fresh, unused `CampaignAssetExportTaskId`: `etsk-` followed by 13
    /// characters of `[A-Za-z0-9]`, which is what that shape's `@pattern` admits.
    ///
    /// Drawn through the one minting rule this store states for an id, and re-drawn
    /// rather than ever handing back an id a task already carries.
    pub fn mint_export_task_id(&mut self) -> String {
        loop {
            let id = self.draw_id(EXPORT_TASK_ID_PREFIX);
            if !self.export_tasks.contains_key(&id) {
                return id;
            }
        }
    }

    /// The stored export task `task_id` names in `catalog`, or `None` when this store
    /// holds none: one it never recorded, one recorded in the other catalog, and one it
    /// no longer keeps.
    pub fn export_task(
        &self,
        catalog: &str,
        task_id: &str,
    ) -> Option<&CampaignAssetExportTaskRecord> {
        self.export_tasks
            .get(task_id)
            .filter(|record| record.catalog == catalog)
    }

    /// The export task a previous call carrying `client_token` started for this campaign,
    /// or `None` when no live task of it carries that token.
    pub fn export_task_for_token(
        &self,
        catalog: &str,
        campaign_id: &str,
        client_token: &str,
    ) -> Option<&CampaignAssetExportTaskRecord> {
        self.campaign_export_tasks(catalog, campaign_id)
            .into_iter()
            .find(|record| record.client_token.as_deref() == Some(client_token))
    }

    /// Record `task`, dropping the oldest task of its campaign first when that campaign
    /// already holds [`MAX_EXPORT_TASKS_PER_CAMPAIGN`] of them.
    pub fn insert_export_task(&mut self, task: CampaignAssetExportTaskRecord) {
        while self
            .campaign_export_tasks(&task.catalog, &task.campaign_id)
            .len()
            >= MAX_EXPORT_TASKS_PER_CAMPAIGN
        {
            let Some(oldest) = self
                .campaign_export_tasks(&task.catalog, &task.campaign_id)
                .into_iter()
                .min_by_key(|record| (record.created_at, record.id.clone()))
                .map(|record| record.id.clone())
            else {
                break;
            };
            self.export_tasks.remove(&oldest);
        }
        self.export_tasks.insert(task.id.clone(), task);
    }

    /// Every export task recorded for one campaign, oldest first.
    fn campaign_export_tasks(
        &self,
        catalog: &str,
        campaign_id: &str,
    ) -> Vec<&CampaignAssetExportTaskRecord> {
        self.export_tasks
            .values()
            .filter(|record| record.catalog == catalog && record.campaign_id == campaign_id)
            .collect()
    }

    /// Drop every export task recorded for one campaign.
    pub(super) fn forget_export_tasks_for(&mut self, catalog: &str, campaign_id: &str) {
        self.export_tasks
            .retain(|_, record| !(record.catalog == catalog && record.campaign_id == campaign_id));
    }
}

/// `ResourceNotFoundException` for a `CampaignAssetExportTaskIdentifier` that names no
/// stored task of the campaign the request named — one of the other catalog, one of
/// another campaign, one this store no longer keeps, and one that was never started.
///
/// The identifier is echoed from the request, which is all that varies.
pub fn export_task_not_found(identifier: &str) -> crate::ops::types::ResourceNotFoundException {
    crate::ops::types::ResourceNotFoundException {
        message: format!("Campaign asset export task {identifier} does not exist."),
        resource_id: Some(identifier.to_string()),
        resource_type: Some(CAMPAIGN_ASSET_EXPORT_TASK_RESOURCE_TYPE.to_string()),
    }
}

/// The path an archive object is addressed at: the published segment, the account whose
/// exports this store holds, and the task's own id.
///
/// ONE place states the form, so the address [`export_archive_url`] signs and the request
/// `crate::service` claims back cannot disagree about it (see
/// [`export_archive_task_id`]).
#[must_use]
pub fn export_archive_path(task_id: &str) -> String {
    format!(
        "/{EXPORT_ARCHIVE_PATH_SEGMENT}/{account}/{task_id}{EXPORT_ARCHIVE_PATH_SUFFIX}",
        account = ::engine::EMULATOR_ACCOUNT_ID,
    )
}

/// The export task whose archive `path` addresses, or `None` when it addresses none.
///
/// Read from the SAME parts [`export_archive_path`] lays out: the published segment, this
/// emulator's account, and an id of the modelled `CampaignAssetExportTaskId` form.
/// Whether a task is HELD under that id is not decided here but where the tasks are, so an
/// address for a task this store has dropped is answered exactly as one naming a task that
/// never existed.
#[must_use]
pub fn export_archive_task_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix(&format!("/{EXPORT_ARCHIVE_PATH_SEGMENT}/"))?;
    let (account, object) = rest.split_once('/')?;
    if account != ::engine::EMULATOR_ACCOUNT_ID {
        return None;
    }
    let task_id = object.strip_suffix(EXPORT_ARCHIVE_PATH_SUFFIX)?;
    is_export_task_id(task_id).then(|| task_id.to_string())
}

/// Whether `value` has the form of a `CampaignAssetExportTaskId`: the prefix this service
/// mints one under, then 13 characters of `[A-Za-z0-9]`.
fn is_export_task_id(value: &str) -> bool {
    let Some(suffix) = value
        .strip_prefix(EXPORT_TASK_ID_PREFIX)
        .and_then(|rest| rest.strip_prefix('-'))
    else {
        return false;
    };
    suffix.len() == EXPORT_TASK_ID_SUFFIX_CHARS
        && suffix.chars().all(|character| character.is_ascii_alphanumeric())
}

/// Whether `path` addresses an export archive at all — the published segment it opens
/// with.
///
/// The SEGMENT is what makes a request the archive route's rather than a modelled
/// operation's. The id is no part of that reading, so an address for a task this store
/// never held is still answered by this plane rather than as a request naming no
/// operation.
#[must_use]
pub fn addresses_export_archive(path: &str) -> bool {
    path.trim_start_matches('/')
        .split('/')
        .next()
        .is_some_and(|segment| segment == EXPORT_ARCHIVE_PATH_SEGMENT)
}

/// The address a read reports for one task's archive, pre-signed against the base URL
/// this emulator is reached on, with the instant it stops verifying; `None` for a request
/// that cannot be signed.
///
/// Signed through the framework's own URL signer, which is what makes the address both a
/// presigned URL and one this emulator ANSWERS: it signs for this service's signing name
/// and for the emulator's current base URL, so the announced host is the host the caller
/// reached this service on rather than a host only AWS serves. Minted on each call, as
/// `DownloadUrl` documents.
#[must_use]
pub fn export_archive_url(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    task_id: &str,
) -> Option<(String, SystemTime)> {
    let path = export_archive_path(task_id);
    let request = smithy_server_runtime::SignedUrlRequest::new(
        smithy_server_runtime::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    match ctx.url_signer().sign(request, DOWNLOAD_URL_VALIDITY) {
        Ok(signed) => Some((signed.as_str().to_string(), signed.expires_at())),
        Err(error) => {
            ::tracing::warn!(%error, "a campaign asset export archive URL could not be signed");
            None
        }
    }
}

/// One file of an archive: where it sits in the tree, and the definition it carries.
struct ArchiveFile {
    path: String,
    document: String,
}

/// The files of one archive as they are composed, with the byte cap charged against them.
struct ArchiveFiles {
    files: Vec<ArchiveFile>,
    /// How many more bytes of definitions may join ([`MAX_EXPORT_ARCHIVE_BYTES`]).
    bytes_left: usize,
}

impl ArchiveFiles {
    fn empty() -> Self {
        Self {
            files: Vec::new(),
            bytes_left: MAX_EXPORT_ARCHIVE_BYTES,
        }
    }

    /// Render `document` and add it at `path`, or fail the export once the cap is spent.
    ///
    /// The cap is spent BEFORE the file joins, so what this holds is never more than one
    /// document past it: the bound dominates the growth rather than following it.
    fn add(&mut self, path: String, document: &Value) -> Result<(), ExportFailure> {
        let rendered = ::serde_json::to_string_pretty(document).map_err(|error| ExportFailure {
            code: EXPORT_FAILURE_PACKAGING_ERROR,
            message: format!("The definition of {path} could not be written: {error}."),
        })?;
        self.bytes_left = self
            .bytes_left
            .checked_sub(rendered.len())
            .ok_or_else(|| ExportFailure {
                code: EXPORT_FAILURE_EXPORT_TOO_LARGE,
                message: format!(
                    "The campaign's resolvable content exceeds the maximum export size of \
                     {MAX_EXPORT_ARCHIVE_BYTES} bytes."
                ),
            })?;
        self.files.push(ArchiveFile {
            path,
            document: rendered,
        });
        Ok(())
    }
}

/// The ZIP archive one export of `record` packages, or why its execution failed.
///
/// What goes in is stated in this module's header: the campaign's own definition, and one
/// composed asset per blueprint of its template that every campaign setting it draws on is
/// set for. The manifest names both what was packaged and what was left out, so a caller
/// that downloads it can see why an asset is missing.
pub fn export_archive_bytes(record: &CampaignRecord) -> Result<::bytes::Bytes, ExportFailure> {
    let blueprints = template_blueprints(record);
    let mut files = ArchiveFiles::empty();
    let mut packaged: Vec<Value> = Vec::new();
    let mut excluded: Vec<Value> = Vec::new();
    for blueprint in blueprints {
        match blocking_settings(record, blueprint) {
            missing if missing.is_empty() => {
                let path = format!("{ASSETS_DIRECTORY}/{}.json", blueprint.id);
                files.add(path.clone(), &composed_asset(record, blueprint))?;
                packaged.push(json!({ "Id": blueprint.id, "Path": path }));
            }
            missing => excluded.push(json!({
                "Id": blueprint.id,
                "UnsetCampaignSettings": missing,
            })),
        }
    }
    files.add(
        CAMPAIGN_MANIFEST_FILE.to_string(),
        &campaign_manifest(record, packaged, excluded),
    )?;
    archive_of(&files.files)
}

/// The asset blueprints the campaign's template carries, in the template's own display
/// order, or none when the catalog no longer carries that template.
fn template_blueprints(record: &CampaignRecord) -> &'static [AssetTemplateSeed] {
    catalog()
        .iter()
        .find(|template| template.id == record.template_id)
        .map_or(&[], |template| template.asset_templates)
}

/// The campaign settings `blueprint`'s fields draw on that this campaign has not set —
/// the reason an asset cannot be composed, and empty for one that can.
fn blocking_settings(record: &CampaignRecord, blueprint: &AssetTemplateSeed) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    for setting in blueprint.fields.iter().filter_map(|field| field.campaign_setting) {
        if setting_blocks_assets(record, setting) && !missing.iter().any(|named| named == setting) {
            missing.push(setting.to_string());
        }
    }
    missing
}

/// One composed asset: the blueprint it was composed from, and each of its fields with the
/// value the campaign carries for the campaign setting that field shows.
fn composed_asset(record: &CampaignRecord, blueprint: &AssetTemplateSeed) -> Value {
    let fields: Vec<Value> = blueprint
        .fields
        .iter()
        .map(|field| {
            let mut composed = Map::new();
            composed.insert("FieldId".to_string(), json!(field.field_id));
            composed.insert("Label".to_string(), json!(field.label));
            composed.insert("Section".to_string(), json!(field.section));
            composed.insert("Required".to_string(), json!(field.required));
            if let Some(setting) = field.campaign_setting {
                composed.insert("CampaignSetting".to_string(), json!(setting));
                // The value the campaign carries for that setting, which is the whole of
                // what this slice holds for a field: the partner's own copy for a field
                // that shows none is held with the campaign's assets.
                if let Some(value) = campaign_setting_value(record, setting) {
                    composed.insert("Value".to_string(), json!(value));
                }
            }
            Value::Object(composed)
        })
        .collect();
    json!({
        "Id": blueprint.id,
        "Type": blueprint.asset_type,
        "Label": blueprint.label,
        "DisplayOrder": blueprint.display_order,
        "Language": record.language,
        "Fields": fields,
    })
}

/// The campaign's own definition, as the archive's manifest states it: who it is, what it
/// was composed from, and which assets the execution packaged and left out.
fn campaign_manifest(
    record: &CampaignRecord,
    packaged: Vec<Value>,
    excluded: Vec<Value>,
) -> Value {
    json!({
        "Catalog": record.catalog,
        "CampaignId": record.id,
        "Arn": record.arn,
        "Name": record.name,
        "CampaignTemplateId": record.template_id,
        "Language": record.language,
        "StartOn": record.start_on,
        "EndOn": record.end_on,
        "Assets": packaged,
        "ExcludedAssets": excluded,
    })
}

/// The ZIP archive holding each composed file at its own path, or why it could not be
/// written.
///
/// Every entry's timestamp is fixed rather than read off the clock, so one task's archive
/// is the same bytes however often it is downloaded, and two exports of an unchanged
/// campaign are the same archive.
fn archive_of(files: &[ArchiveFile]) -> Result<::bytes::Bytes, ExportFailure> {
    let unwritable = |error: ::zip::result::ZipError| ExportFailure {
        code: EXPORT_FAILURE_PACKAGING_ERROR,
        message: format!("The export archive could not be assembled: {error}."),
    };
    let mut archive = ::zip::ZipWriter::new(::std::io::Cursor::new(Vec::new()));
    let options =
        ::zip::write::SimpleFileOptions::default().last_modified_time(::zip::DateTime::default());
    for file in files {
        archive
            .start_file(&file.path, options)
            .map_err(unwritable)?;
        archive
            .write_all(file.document.as_bytes())
            .map_err(|error| ExportFailure {
                code: EXPORT_FAILURE_PACKAGING_ERROR,
                message: format!("The export archive could not be assembled: {error}."),
            })?;
    }
    archive
        .finish()
        .map(|written| ::bytes::Bytes::from(written.into_inner()))
        .map_err(unwritable)
}
