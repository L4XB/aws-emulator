// SPDX-License-Identifier: CC0-1.0

//! What a dataset EXPORT job does: the records it writes out of a dataset, the CSV it
//! renders them as, where in object storage it puts them, and the record
//! `DescribeDatasetExportJob` reports.
//!
//! # What is real here
//!
//! Amazon Personalize "exports data from your dataset to an Amazon S3 bucket"
//! (`CreateDatasetExportJob` doc), and which half of the dataset it exports is the
//! request's `ingestionMode`: `BULK` for "data that you imported using a dataset import
//! job", `PUT` for "data that you imported incrementally (using the console, PutEvents,
//! PutUsers and PutItems operations)", or `ALL` for both. This module does the same
//! thing against the emulator's own Amazon S3, in process through the framework's
//! callback — the same transport an import job reads through
//! ([`crate::state::import::s3_client`]) — so what a client later reads out of its
//! bucket is exactly the records this emulator holds, and a dataset holding none of the
//! requested kind exports nothing at all rather than an empty success.
//!
//! The lifecycle is the one the model documents for every create in this service
//! ("CREATE PENDING > CREATE IN_PROGRESS > ACTIVE -or- CREATE FAILED"), so the status a
//! describe reports is a function of the stored due instant and what the export actually
//! did ([`crate::state::terminal_status`]).
//!
//! The COLUMN names of what is written come from the DATASET and from WHERE the record
//! came from. A dataset "is associated with a dataset type and has a set of required field
//! and keywords" through the schema `CreateDataset` named, so a row a dataset import job
//! read in, and a record the ingestion data plane put into a dataset holding ENTITIES
//! (Items, Users, Actions), are written under the field spelling that schema declares for
//! them; a record the ingestion data plane put into a dataset holding an interaction STREAM
//! keeps the column names that record itself carries ([`export_rows`]). A value whose
//! column the schema declares no field for keeps the name the record carries.

use std::collections::BTreeSet;
use std::time::SystemTime;

use ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state as ingestion;

use crate::ops::types::{DatasetExportJob, DatasetExportJobOutput, S3DataConfig, Tag};
use crate::state::import::{self, Row, S3Location};
use crate::state::{ingested, terminal_status, timestamp_of, DatasetRecord};

// ---------------------------------------------------------------------------
// Ingestion modes
// ---------------------------------------------------------------------------

/// "Only `BULK` data that you imported using a dataset import job"
/// (`CreateDatasetExportJob$ingestionMode`).
pub const BULK_INGESTION_MODE: &str = "BULK";
/// "Only `PUT` data that you imported incrementally (using the console, PutEvents,
/// PutUsers and PutItems operations)" (same source).
pub const PUT_INGESTION_MODE: &str = "PUT";
/// "`ALL` for both types" (same source).
pub const ALL_INGESTION_MODE: &str = "ALL";

/// "The default value is `PUT`" (same source).
pub const DEFAULT_INGESTION_MODE: &str = PUT_INGESTION_MODE;

/// The values `IngestionMode` admits, in the order the model lists them.
pub const INGESTION_MODES: &[&str] = &[BULK_INGESTION_MODE, PUT_INGESTION_MODE, ALL_INGESTION_MODE];

/// Whether `mode` exports the rows a dataset import job read into the dataset.
pub fn exports_bulk(mode: &str) -> bool {
    mode == BULK_INGESTION_MODE || mode == ALL_INGESTION_MODE
}

/// Whether `mode` exports the records the ingestion data plane put into the dataset.
pub fn exports_put(mode: &str) -> bool {
    mode == PUT_INGESTION_MODE || mode == ALL_INGESTION_MODE
}

// ---------------------------------------------------------------------------
// Bounds
// ---------------------------------------------------------------------------

/// The most rows one export job writes.
///
/// The EMULATOR's own bound on the work one request does: a dataset's two halves are each
/// bounded ([`crate::state::import::MAX_DATASET_ROWS`] and the ingestion store's
/// per-collection and per-tracker retention), but a group's trackers are many, so without
/// a ceiling one request could render an unbounded CSV in memory. It is checked while the
/// rows are collected, so at most one row past it is ever held, and an export past it
/// FAILS naming the bound rather than writing a silently truncated file.
pub const MAX_EXPORT_ROWS: usize = 25_000;

/// The same bound for dataset export jobs as every other resource of this service keeps
/// (see [`crate::state::MAX_SCHEMAS`]).
pub const MAX_DATASET_EXPORT_JOBS: usize = 1_000;

// ---------------------------------------------------------------------------
// ARNs, records and output shapes
// ---------------------------------------------------------------------------

/// A dataset export job's ARN:
/// `arn:aws:personalize:<region>:<account>:dataset-export-job/<jobName>`.
///
/// Minted from the job's own name, exactly as every other resource of this service is, so
/// a duplicate create collides on an ARN that is already present.
pub fn dataset_export_job_arn(region: &str, job_name: &str) -> String {
    ::emulator_server::emulator_arn(
        "personalize",
        region,
        &format!("dataset-export-job/{job_name}"),
    )
}

/// What `CreateDatasetExportJob` persists, and what `DescribeDatasetExportJob`
/// reconstructs a [`DatasetExportJob`] from.
#[derive(Debug, Clone)]
pub struct DatasetExportJobRecord {
    pub job_name: String,
    pub dataset_export_job_arn: String,
    pub dataset_arn: String,
    pub ingestion_mode: String,
    pub role_arn: String,
    /// The `jobOutput.s3DataDestination.path` the caller asked for, exactly as supplied.
    pub destination_path: String,
    /// Its `kmsKeyArn`, when the request named one.
    pub kms_key_arn: Option<String>,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The instant the clock owes this job its terminal status.
    pub active_at: SystemTime,
    /// Why the export could not be carried out, for a job that ends `CREATE FAILED`.
    pub failure_reason: Option<String>,
    pub tags: Vec<Tag>,
}

/// The `DatasetExportJob` `DescribeDatasetExportJob` returns for a stored record.
pub fn dataset_export_job_of(record: &DatasetExportJobRecord) -> DatasetExportJob {
    let status = terminal_status(record.active_at, record.failure_reason.as_deref());
    DatasetExportJob {
        job_name: Some(record.job_name.clone()),
        dataset_export_job_arn: Some(record.dataset_export_job_arn.clone()),
        dataset_arn: Some(record.dataset_arn.clone()),
        ingestion_mode: Some(record.ingestion_mode.clone()),
        role_arn: Some(record.role_arn.clone()),
        status: Some(status.to_string()),
        job_output: Some(DatasetExportJobOutput {
            s3_data_destination: S3DataConfig {
                path: record.destination_path.clone(),
                kms_key_arn: record.kms_key_arn.clone(),
            },
        }),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        // "If a dataset export job fails, provides the reason why" — reported only once
        // the clock has made the failure due, so a job still in progress carries none.
        failure_reason: record
            .failure_reason
            .clone()
            .filter(|_| status == crate::state::STATUS_CREATE_FAILED),
    }
}

/// The `DatasetExportJobSummary` `ListDatasetExportJobs` returns for a stored record.
///
/// "Provides a summary of the properties of a dataset export job. For a complete listing,
/// call the DescribeDatasetExportJob API" (`smithy_query(query="shape",
/// shape="DatasetExportJobSummary")`), so each member it carries reports exactly what the
/// full [`dataset_export_job_of`] reports for the same record — the summary is a
/// projection of the job, never a second account of it.
pub fn dataset_export_job_summary_of(
    record: &DatasetExportJobRecord,
) -> crate::ops::types::DatasetExportJobSummary {
    let job = dataset_export_job_of(record);
    crate::ops::types::DatasetExportJobSummary {
        dataset_export_job_arn: job.dataset_export_job_arn,
        job_name: job.job_name,
        status: job.status,
        creation_date_time: job.creation_date_time,
        last_updated_date_time: job.last_updated_date_time,
        failure_reason: job.failure_reason,
    }
}

// ---------------------------------------------------------------------------
// Refusal and failure wording
// ---------------------------------------------------------------------------

/// What a create answers when the dataset holds none of the data the requested
/// `ingestionMode` names: the fixed text Amazon Personalize words it with — which names
/// the mode and then tells the caller what an import that has not landed yet looks like —
/// whose one variable part is the mode the request asked for.
pub fn no_data_found_message(ingestion_mode: &str) -> String {
    format!(
        "No data found in datasets for ingestionMode: {ingestion_mode}. If you have recently \
         imported the data, please wait up to 15 minutes before trying to Export"
    )
}

/// What a create answers for a `jobOutput` path naming no storage this emulator writes
/// to. `S3DataConfig$path`'s modelled pattern admits `http` and `https` too, and neither
/// names a bucket an export can be written into.
///
/// EMULATOR-AUTHORED wording: neither the model nor a recording carries Amazon
/// Personalize's own sentence for a `jobOutput` path outside Amazon S3, so this states the
/// fault in the class the model does declare for it (`InvalidInputException`, "provide a
/// valid value for the field or parameter") and names the member at fault. Replace it with
/// the service's text once a recording shows it.
pub fn invalid_destination_message(path: &str) -> String {
    format!(
        "The job output path {path} names no Amazon S3 bucket; Amazon Personalize exports \
         data to Amazon S3."
    )
}

/// Why an export of more rows than this emulator writes in one job failed.
pub fn too_many_rows_message(dataset_arn: &str) -> String {
    format!(
        "Dataset {dataset_arn} holds more than the {MAX_EXPORT_ROWS} records this emulator \
         exports in one job."
    )
}

// ---------------------------------------------------------------------------
// The export itself
// ---------------------------------------------------------------------------

/// The field names `dataset`'s own schema declares, in the order it declares them — the
/// columns of the BULK half of the exported file, and the order every column it names is
/// written in.
///
/// A dataset "is associated with a dataset type and has a set of required field and
/// keywords" through the schema `CreateDataset` named, and that schema is where a BULK
/// row's column spelling comes from: those rows are the ones a dataset import job read out
/// of a file whose header names the schema's fields, so a caller reading them back
/// addresses them by the name it wrote in the schema rather than by the canonical name
/// this crate matches a field with internally ([`crate::state::names_same_field`]).
///
/// Empty for a dataset whose schema this store no longer holds; the records' own column
/// names stand then.
pub fn schema_fields(
    store: &crate::state::ComAmazonawsPersonalizeAmazonpersonalizeState,
    dataset: &DatasetRecord,
) -> Vec<String> {
    store
        .schemas
        .get(&dataset.schema_arn)
        .map(|schema| crate::state::declared_schema_fields(&schema.schema))
        .unwrap_or_default()
}

/// The name a column is exported under: the schema's own spelling of the field it names,
/// matched the way every field name in this crate is matched
/// ([`crate::state::names_same_field`] — case and word separators folded, so a property put
/// under the camel-case spelling the service documents is exported under the field the
/// schema declares), or the column's own name for one the schema does not declare.
fn exported_column(schema_fields: &[String], column: &str) -> String {
    schema_fields
        .iter()
        .find(|field| crate::state::names_same_field(column, field))
        .cloned()
        .unwrap_or_else(|| column.to_string())
}

/// One row with each of its columns named as the dataset's schema spells it.
fn schema_named_row(schema_fields: &[String], row: &Row) -> Row {
    row.iter()
        .map(|(column, value)| (exported_column(schema_fields, column), value.clone()))
        .collect()
}

/// The rows `ingestion_mode` exports out of `dataset`: the bulk rows an import job read
/// into it, the records the ingestion data plane put into it, or both.
///
/// A row's column names are chosen by WHERE the row came from and WHAT the dataset holds.
/// The rows a dataset import job read in came out of a file whose header named the
/// schema's fields, and a record put into a dataset holding ENTITIES is one record of that
/// entity however it arrived, so both are exported under the column names the DATASET's
/// schema declares ([`schema_fields`]). A record the ingestion data plane streamed into a
/// dataset holding INTERACTIONS ([`ingested::holds_event_stream`]) is exported under the
/// column names the record itself carries: a real-time event is a record of the stream
/// rather than of the dataset's declared fields, and it carries members — the visit it
/// belongs to, a property no field names — the schema declares nothing for at all. A column
/// the schema declares no field for keeps the name the record carries in either case.
///
/// So an `ALL` export of an entity dataset carries its two halves under one set of columns,
/// while an `ALL` export of an interaction dataset carries each half under the names that
/// half is written with.
///
/// `Err` is the reason the export could not be carried out, ready for the job's failure
/// state. A pure read of both stores.
pub fn export_rows(
    store: &crate::state::ComAmazonawsPersonalizeAmazonpersonalizeState,
    ingested_store: Option<&ingestion::ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState>,
    dataset: &DatasetRecord,
    ingestion_mode: &str,
) -> Result<Vec<Row>, String> {
    // One more than the ceiling is collected, and only ever one more: the length is what
    // says the store holds more rows than one job writes.
    let budget = MAX_EXPORT_ROWS.saturating_add(1);
    let schema_fields = schema_fields(store, dataset);
    let mut rows: Vec<Row> = Vec::new();
    if exports_bulk(ingestion_mode) {
        rows.extend(
            dataset
                .imported
                .iter()
                .take(budget)
                .map(|row| schema_named_row(&schema_fields, row)),
        );
    }
    if exports_put(ingestion_mode) && rows.len() < budget {
        let put = ingested::put_rows(ingested_store, dataset, budget - rows.len());
        if ingested::holds_event_stream(dataset) {
            rows.extend(put);
        } else {
            rows.extend(put.iter().map(|row| schema_named_row(&schema_fields, row)));
        }
    }
    if rows.len() > MAX_EXPORT_ROWS {
        return Err(too_many_rows_message(&dataset.dataset_arn));
    }
    Ok(rows)
}

/// The columns of the exported file, in the order its header row lists them.
///
/// Every column any exported row carries is emitted and nothing else: the dataset's schema
/// fields come first, in the order the schema declares them, and a column no field names
/// follows in a stable alphabetical order — so one dataset's export reads the same
/// whichever order its rows were stored in. A schema field no record carries a value for
/// is not a column of this export.
fn export_columns(schema_fields: &[String], rows: &[Row]) -> Vec<String> {
    let present: BTreeSet<&str> = rows
        .iter()
        .flat_map(|row| row.keys())
        .map(String::as_str)
        .collect();
    let mut columns: Vec<String> = present.into_iter().map(str::to_string).collect();
    // A stable sort by that rank keeps the alphabetical order the set already has within
    // each rank, so the ordering is total.
    columns.sort_by_key(|column| {
        schema_fields
            .iter()
            .position(|field| field == column)
            .unwrap_or(schema_fields.len())
    });
    columns
}

/// `rows` as the comma-delimited CSV Amazon Personalize exports, with a header row naming
/// the columns — the same format a dataset import job reads
/// ([`crate::state::import::read_rows`]), so an export can be imported back.
///
/// Rendered by the `csv` crate, so a value holding a comma, a quote or a newline is
/// quoted as RFC 4180 requires rather than corrupting the file.
pub fn render_csv(schema_fields: &[String], rows: &[Row]) -> Result<String, String> {
    let columns = export_columns(schema_fields, rows);
    let mut writer = ::csv::WriterBuilder::new()
        .has_headers(false)
        .from_writer(Vec::new());
    writer
        .write_record(&columns)
        .map_err(|error| format!("The export's header row could not be written: {error}"))?;
    for row in rows {
        writer
            .write_record(
                columns
                    .iter()
                    .map(|column| row.get(column).map(String::as_str).unwrap_or_default()),
            )
            .map_err(|error| format!("A record of the export could not be written: {error}"))?;
    }
    let bytes = writer
        .into_inner()
        .map_err(|error| format!("The export could not be rendered: {error}"))?;
    String::from_utf8(bytes)
        .map_err(|_| "The records being exported are not UTF-8 text.".to_string())
}

/// The destination's path with exactly one trailing delimiter, which is what every key an
/// export writes stands below.
///
/// The path is a FOLDER — "The path to the Amazon S3 bucket where the job's output is
/// stored. For example: `s3://bucket-name/folder-name/`"
/// (`DatasetExportJob$jobOutput` doc) — and the same folder is written with or without that
/// delimiter, so the delimiter is supplied where the value left it out. A path naming the
/// bucket alone is the bucket root, below which a key stands with no prefix at all.
///
/// Every job of this service that is pointed at an output path composes its keys below the
/// same prefix ([`crate::state::batch_segments::output_object_key`]), so the composition is
/// stated here once.
pub fn destination_prefix(location: &S3Location) -> String {
    let prefix = location.key.trim_start_matches('/');
    if prefix.is_empty() || prefix.ends_with(KEY_DELIMITER) {
        return prefix.to_string();
    }
    format!("{prefix}{KEY_DELIMITER}")
}

/// What separates one Amazon S3 key component from the next.
const KEY_DELIMITER: &str = "/";

/// The segment Amazon Personalize puts its own output under, below the path a dataset
/// export job's destination names.
///
/// RECORDED behaviour: the model states only that an output destination exists
/// (`CreateDatasetExportJob$jobOutput` -> `DatasetExportJobOutput$s3DataDestination`,
/// required), while what a job actually leaves in that destination stands under this
/// segment, then the dataset group and the dataset the records came from, then the job, then
/// the day it ran ([`export_output_folder`]).
pub const EXPORT_PATH_SEGMENT: &str = "AMZN_Personalize";

/// How the day a job ran is written in that layout: the calendar date in UTC.
const EXPORT_DAY_FORMAT: &str = "%Y-%m-%d";

/// The folder one dataset export job's output files stand in, below the `path` the request
/// named: [`EXPORT_PATH_SEGMENT`], the ARN of the dataset group and of the dataset the
/// records came from, the job's own name, and the day the job ran — carrying the trailing
/// delimiter, so the files themselves are named directly under it.
///
/// Every part of it identifies the RUN that produced what stands there, which is what lets a
/// client listing a shared destination attribute an object to the dataset, the dataset group
/// and the date it came out of; two jobs writing to one destination therefore never write
/// into one folder.
pub fn export_output_folder(
    location: &S3Location,
    dataset_group_arn: &str,
    dataset_arn: &str,
    job_name: &str,
    at: SystemTime,
) -> String {
    let day = ::chrono::DateTime::<::chrono::Utc>::from(at).format(EXPORT_DAY_FORMAT);
    format!(
        "{}{EXPORT_PATH_SEGMENT}/{dataset_group_arn}/{dataset_arn}/{job_name}/{day}/",
        destination_prefix(location)
    )
}

/// The name one output file of an export carries inside that folder: the part it is,
/// a field unique to the run, and the column-set marker, all before the `.csv` suffix.
///
/// RECORDED behaviour, as for the folder: a job's output is written as the parts of one
/// distributed write, numbered from zero, so a client reading the folder reassembles them in
/// name order.
pub fn export_part_file_name(part: usize, unique: &str) -> String {
    format!("part-{part:05}-{unique}-c000.csv")
}

/// The field that tells one run's output file from another's.
///
/// Drawn fresh from the maintained `uuid` crate, exactly as this service's other
/// service-minted identifiers are ([`crate::state::mint_tracking_id`]): it identifies the RUN
/// and is never derived from the request or from the records.
pub fn export_file_unique() -> String {
    ::uuid::Uuid::new_v4().hyphenated().to_string()
}

/// The key the one file this export writes is stored under: [`export_part_file_name`] for
/// the first (and here only) part, inside [`export_output_folder`].
pub fn export_object_key(
    location: &S3Location,
    dataset_group_arn: &str,
    dataset_arn: &str,
    job_name: &str,
    at: SystemTime,
    unique: &str,
) -> String {
    format!(
        "{}{}",
        export_output_folder(location, dataset_group_arn, dataset_arn, job_name, at),
        export_part_file_name(0, unique)
    )
}

/// The name of the object a dataset export job stores directly under the destination path
/// to establish that it can write there.
///
/// "To allow Amazon Personalize to export the training data, you must specify an
/// service-linked IAM role that gives Amazon Personalize `PutObject` permissions for your
/// Amazon S3 bucket" (`CreateDatasetExportJob`'s own documentation), and Amazon Personalize
/// does not take a submission's word for that: it performs the write itself, with an empty
/// body, under this one name. The object it leaves behind is an ordinary object of the
/// destination bucket — enumerated by a listing of it and deleted like any other — which is
/// how an account sees that the export reached the location at all, and what makes a client
/// that empties the destination by listing it remove this object with the export's own file.
pub const OUTPUT_WRITE_CHECK_OBJECT: &str = "_CHECK";

/// Perform the write that establishes `location` can be stored into: one zero-byte check
/// object ([`OUTPUT_WRITE_CHECK_OBJECT`]) directly under the path the destination names.
///
/// Both halves are the workspace's own — where a check object stands under a destination's
/// path, and the write itself with what a store that would not take it answers
/// ([`::service_common::s3_access_check`]) — made over the same in-process hop this service
/// reads its import data through ([`import::s3_client`]), so nothing here opens a socket or
/// resolves a name. What this service states is the object's NAME.
///
/// The write names NO checksum algorithm: Amazon Personalize stores an ordinary object here
/// and asks for no integrity scheme of its own, so the object store applies its own default
/// to a write that named none — "if it was uploaded without a checksum … Amazon S3 added the
/// default checksum, `CRC64NVME`, to the uploaded object"
/// (`PutObjectOutput$ChecksumCRC64NVME` on the Amazon S3 model) — and that is the algorithm
/// every later read of the check object reports for it.
///
/// What the write established is REPORTED, never acted on here: whether a destination this
/// emulator's object store would not take refuses the submission is the caller's question,
/// and a store that answered nothing about the location establishes nothing about it.
///
/// Call it with NO store guard held — it awaits.
pub async fn write_output_access_check(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &S3Location,
) -> ::service_common::s3_access_check::CheckedLocation {
    let client = import::s3_client(ctx, region);
    ::service_common::s3_access_check::store_check_object(
        &client,
        &location.bucket,
        &check_object_key(location),
        None,
    )
    .await
}

/// The key the check object of `location` stands at: [`OUTPUT_WRITE_CHECK_OBJECT`] directly
/// under the path the destination names, composed the way every such write of this workspace
/// composes it ([`::service_common::s3_access_check::check_object_key`]), with the leading
/// delimiter an `s3://` path may carry trimmed the way [`export_object_key`] trims it.
fn check_object_key(location: &S3Location) -> String {
    ::service_common::s3_access_check::check_object_key(
        location.key.trim_start_matches('/'),
        OUTPUT_WRITE_CHECK_OBJECT,
    )
}

/// The content type the exported object is stored with: it is CSV text.
const EXPORT_CONTENT_TYPE: &str = "text/csv";

/// Write `body` to `location`'s bucket under `key`, and report the `s3://` path it
/// landed at.
///
/// `Err` is the reason the export could not be written, for the job's failure state: a
/// write that did not happen is never reported as an export that did.
pub async fn write_export(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &S3Location,
    key: &str,
    body: String,
) -> Result<String, String> {
    let client = import::s3_client(ctx, region);
    client
        .put_object()
        .bucket(&location.bucket)
        .key(key)
        .content_type(EXPORT_CONTENT_TYPE)
        .body(::aws_sdk_s3::primitives::ByteStream::from(
            body.into_bytes(),
        ))
        .send()
        .await
        .map_err(|error| {
            format!(
                "Could not write the export to s3://{}/{key}: {}",
                location.bucket,
                ::aws_smithy_types::error::display::DisplayErrorContext(&error),
            )
        })?;
    Ok(format!("s3://{}/{key}", location.bucket))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dataset group and a dataset ARN of this service's own form, which the layout
    /// carries verbatim as two of its components.
    const GROUP_ARN: &str = "arn:aws:personalize:us-west-2:000000000000:dataset-group/group";
    const DATASET_ARN: &str = "arn:aws:personalize:us-west-2:000000000000:dataset/group/USERS";

    /// A fixed stand-in for the field one run's output file is told apart by: that field is
    /// per-run ([`export_file_unique`]), so what a layout assertion is about is where it
    /// stands, never its value.
    const UNIQUE: &str = "11111111-2222-4333-8444-555555555555";

    /// RULE: every object one dataset export job leaves in its destination — the check
    /// object that establishes the destination can be written, and the file the export
    /// writes — stands under the PATH the request named, so a client that lists that path
    /// enumerates all of them and a client that deletes what it listed leaves nothing
    /// behind; and the file itself stands in the service-defined layout
    /// `AMZN_Personalize/<datasetGroupArn>/<datasetArn>/<jobName>/<yyyy-MM-dd>/` below that
    /// path, named for the part it is.
    ///
    /// The rows span the forms `DatasetExportJobOutput$s3DataDestination` admits for a
    /// place ("The path to the Amazon S3 bucket where the job's output is stored. For
    /// example: `s3://bucket-name/folder-name/`"): a folder written with the delimiter and
    /// one written without it, a deep folder either way, a last component spelled like a
    /// file name, a path carrying a leading delimiter, and the bucket root. The keys are
    /// composed the way the writes compose them, so the names are this service's and the
    /// join is the workspace's.
    #[test]
    fn every_object_an_export_leaves_stands_under_the_path_the_request_named() {
        // The instant each case's job ran, which the layout carries the UTC date of.
        let at = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000);
        for (path, job_name, expected_check, expected_folder) in [
            (
                "s3://exports/folder-name/",
                "nightly",
                "folder-name/_CHECK",
                "folder-name/AMZN_Personalize",
            ),
            (
                "s3://exports/folder-name",
                "nightly",
                "folder-name/_CHECK",
                "folder-name/AMZN_Personalize",
            ),
            (
                "s3://exports/deep/path/under/it/",
                "nightly",
                "deep/path/under/it/_CHECK",
                "deep/path/under/it/AMZN_Personalize",
            ),
            (
                "s3://exports/deep/path/under/it",
                "nightly",
                "deep/path/under/it/_CHECK",
                "deep/path/under/it/AMZN_Personalize",
            ),
            (
                "s3://exports/out.d",
                "weekly-run",
                "out.d/_CHECK",
                "out.d/AMZN_Personalize",
            ),
            (
                "s3://exports//leading/",
                "weekly-run",
                "leading/_CHECK",
                "leading/AMZN_Personalize",
            ),
            ("s3://exports/", "weekly-run", "_CHECK", "AMZN_Personalize"),
            ("s3://exports", "weekly-run", "_CHECK", "AMZN_Personalize"),
        ] {
            let location = import::parse_data_location(path)
                .unwrap_or_else(|| panic!("case {path:?}: the path names an Amazon S3 bucket"));
            let check = check_object_key(&location);
            assert_eq!(
                check, expected_check,
                "case {path:?}: expected the check object at {expected_check:?}, got {check:?}"
            );
            let file = export_object_key(&location, GROUP_ARN, DATASET_ARN, job_name, at, UNIQUE);
            // 1_700_000_000 seconds after the epoch is 2023-11-14T22:13:20Z, so the day the
            // run began is 2023-11-14.
            let expected_file = format!(
                "{expected_folder}/{GROUP_ARN}/{DATASET_ARN}/{job_name}/2023-11-14/\
                 part-00000-{UNIQUE}-c000.csv"
            );
            assert_eq!(
                file, expected_file,
                "case {path:?}: expected the exported file at {expected_file:?}, got {file:?}"
            );
            // Both stand under the one place the request named, which is what makes a
            // listing of that place the way a client finds — and removes — them.
            let place = location.key.trim_start_matches('/').trim_end_matches('/');
            for key in [&check, &file] {
                assert!(
                    key.starts_with(place),
                    "case {path:?}: {key:?} must stand under {place:?}"
                );
            }
            // And they are two different objects: the check object never displaces the
            // file the export wrote.
            assert_ne!(
                check, file,
                "case {path:?}: the check object and the exported file are two objects"
            );
            // The layout places the export's own file BEFORE the check object in the
            // ascending binary key order a listing reports, because `A` precedes `_`.
            assert!(
                file < check,
                "case {path:?}: expected {file:?} to sort before {check:?}"
            );
        }
    }

    /// RULE: the day component of the layout is the calendar date, in UTC, of the instant
    /// the job ran — so a run either side of midnight UTC writes into two folders.
    ///
    /// The rows are instants whose UTC date is published: the epoch itself, the last second
    /// of that first day and the first of the next (the boundary the rule turns on), and two
    /// later instants.
    #[test]
    fn the_layout_carries_the_utc_date_of_the_run() {
        let location = import::parse_data_location("s3://exports/export/")
            .expect("the path names an Amazon S3 bucket");
        for (seconds, expected) in [
            (0_u64, "1970-01-01"),
            (86_399, "1970-01-01"),
            (86_400, "1970-01-02"),
            (1_000_000_000, "2001-09-09"),
            (1_700_000_000, "2023-11-14"),
        ] {
            let at = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(seconds);
            let folder = export_output_folder(&location, GROUP_ARN, DATASET_ARN, "nightly", at);
            let expected_folder = format!(
                "export/AMZN_Personalize/{GROUP_ARN}/{DATASET_ARN}/nightly/{expected}/"
            );
            assert_eq!(
                folder, expected_folder,
                "case {seconds}: expected the output folder {expected_folder:?}, got {folder:?}"
            );
        }
    }

    /// RULE: an output file is named for the PART it is, numbered from zero and zero-padded
    /// to five digits, with the field that tells one run from another between that number
    /// and the column-set marker.
    ///
    /// The rows span the first part, a part past the first, and one past the width the
    /// padding reserves, so the number is padded rather than truncated.
    #[test]
    fn an_output_file_is_named_for_the_part_it_is() {
        for (part, expected) in [
            (0_usize, format!("part-00000-{UNIQUE}-c000.csv")),
            (1, format!("part-00001-{UNIQUE}-c000.csv")),
            (42, format!("part-00042-{UNIQUE}-c000.csv")),
            (100_000, format!("part-100000-{UNIQUE}-c000.csv")),
        ] {
            let name = export_part_file_name(part, UNIQUE);
            assert_eq!(
                name, expected,
                "case {part}: expected the part file {expected:?}, got {name:?}"
            );
        }
    }

    /// RULE: the field one run's output file is told apart by is drawn fresh per run and is
    /// never derived from anything the request carries, so two runs never collide on it.
    #[test]
    fn the_field_that_tells_two_runs_apart_is_drawn_fresh() {
        let first = export_file_unique();
        let second = export_file_unique();
        assert_ne!(
            first, second,
            "expected two runs to draw different fields, got {first:?} twice"
        );
        for drawn in [&first, &second] {
            assert_eq!(
                drawn.len(),
                36,
                "expected a hyphenated UUID, got {drawn:?} ({} characters)",
                drawn.len()
            );
            assert!(
                drawn
                    .chars()
                    .all(|character| character.is_ascii_hexdigit() || character == '-'),
                "expected a hyphenated UUID, got {drawn:?}"
            );
        }
    }
}
