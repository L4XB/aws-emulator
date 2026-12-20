// SPDX-License-Identifier: CC0-1.0

//! What a bulk import job leaves behind in Amazon S3 once it has read the files
//! it named: the ERROR REPORT naming the rows it could not process, and the
//! SOURCE objects a job created with `deleteFilesAfterImport` removes.
//!
//! Both are things the IMPORT does to the object store rather than to this
//! service's own state, and both are made the way every other hop of this
//! emulator into the object store is made — the AWS SDK driven over the
//! emulator's own in-process transport ([`::service_common::s3_client`]), which
//! opens no socket, resolves no name and reaches nothing outside this process. So
//! the objects a job writes and removes are objects of the emulator's OWN Amazon
//! S3, read back by a client through that service's own API, and a bucket a
//! request names is never an address anything dials.
//!
//! What each of them is:
//!
//! * `errorReportLocation` is "the Amazon S3 destination where errors associated
//!   with the job creation request are saved", so a job with rows it could not
//!   process saves THOSE ROWS there, one line each, naming the row as the source
//!   held it ([`super::RejectedRow`]) and why it was not processed
//!   ([`error_report`]). A job that rejected no row saves nothing: an empty report
//!   would be indistinguishable from one listing a row.
//! * `deleteFilesAfterImport` is "if set to true, your data files is deleted from
//!   S3, after ingestion into IoT SiteWise storage", so a job created with it
//!   removes every file it named once those files have been read
//!   ([`delete_imported_files`]) — and a job created without it removes none, so
//!   no job touches a file another job's sources stand beside.
//!
//! Neither reports a success the object store did not give: a write or a delete
//! the store refused is traced at a level a developer sees and answered as the
//! failure it was, because an emulator whose imports cannot reach their buckets
//! is worth noticing.

use super::*;

/// What every line of an error report ends with, after the row itself: the kind
/// of entry the row was taken for and the fixed reason it was not processed.
///
/// Entirely fixed text — the variable part of a line is the ROW, which comes from
/// the file the import read.
const UNPROCESSED_ROW: &str = ",partialEntry,Unable to process row.";

/// How many bytes of error report ONE job writes.
///
/// A memory bound of this emulator, not an AWS quota: a report holds one line per
/// rejected row and a row is as long as the file's line was, so without a ceiling
/// one import could buffer every byte of every file it read again. Whole lines
/// are written up to it and the report stops there, so what it holds is always
/// rows as the source held them.
pub const MAX_ERROR_REPORT_BYTES: usize = 1024 * 1024;

/// The key the error report of the job `job_name`/`job_id` stands at under the
/// location whose `prefix` the request stated.
///
/// "Amazon S3 uses the prefix as a folder name to organize data in the bucket", so
/// the report stands directly under the prefix as the request spelled it, named
/// after the job that wrote it: the `jobName` the create stated, then the `jobId`
/// it was minted with, so two jobs sharing neither name nor id share no report
/// either. Nothing of the ROWS is in the key — a report is found by the job it
/// belongs to.
#[must_use]
pub fn error_report_key(prefix: &str, job_name: &str, job_id: &str) -> String {
    format!("{prefix}{job_name}_{job_id}")
}

/// The report itself: one line per rejected row, each the row as the source held
/// it followed by [`UNPROCESSED_ROW`], in the order the import read them.
///
/// Bounded at [`MAX_ERROR_REPORT_BYTES`], by whole lines.
#[must_use]
pub fn error_report(rejected: &[RejectedRow]) -> String {
    let mut report = String::new();
    for row in rejected {
        let line = format!("{}{UNPROCESSED_ROW}\n", row.source);
        if report.len() + line.len() > MAX_ERROR_REPORT_BYTES {
            break;
        }
        report.push_str(&line);
    }
    report
}

/// Save the report of the rows `rejected` under the job's `errorReportLocation`,
/// answering whether the object store took it.
///
/// `false` for a job that rejected no row — there is no report to save — and for
/// a store that would not take the write.
///
/// Call it with NO state guard held: it awaits.
pub async fn write_error_report(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &ErrorReportLocation,
    job_name: &str,
    job_id: &str,
    rejected: &[RejectedRow],
) -> bool {
    if rejected.is_empty() {
        return false;
    }
    let key = error_report_key(&location.prefix, job_name, job_id);
    let report = error_report(rejected);
    let stored = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .put_object()
        .bucket(&location.bucket)
        .key(&key)
        .body(::aws_sdk_s3::primitives::ByteStream::from(
            report.into_bytes(),
        ))
        .send()
        .await;
    match stored {
        Ok(_) => true,
        Err(error) => {
            // The caller's own values are rendered in their escaped `Debug` form,
            // so a bucket name carrying a newline cannot forge a log line.
            ::tracing::warn!(
                bucket = ?location.bucket,
                key = ?key,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "this emulator's Amazon S3 did not take a bulk import job's error report"
            );
            false
        }
    }
}

/// Remove every file of `files` from the object store, answering how many the
/// store really removed.
///
/// What a job created with `deleteFilesAfterImport` does once its files have been
/// read. A file is removed at exactly the address the job named it by, the
/// `versionId` it stated included — "the version ID to identify a specific version
/// of the Amazon S3 object that contains your data" — so the object the import
/// read is the object that goes. An address that names no object at all names
/// none to remove either.
///
/// Bounded by the files one job may name ([`MAX_FILES_PER_BULK_IMPORT_JOB`]),
/// which the create enforced before the job existed.
///
/// Call it with NO state guard held: it awaits.
pub async fn delete_imported_files(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    files: &[File],
) -> usize {
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    let mut removed = 0usize;
    for file in files.iter().take(MAX_FILES_PER_BULK_IMPORT_JOB) {
        let (bucket, key) = (file.bucket.trim(), file.key.trim());
        if bucket.is_empty() || key.is_empty() {
            continue;
        }
        let mut delete = client.delete_object().bucket(bucket).key(key);
        if let Some(version) = file
            .version_id
            .as_deref()
            .map(str::trim)
            .filter(|version| !version.is_empty())
        {
            delete = delete.version_id(version);
        }
        match delete.send().await {
            Ok(_) => removed += 1,
            Err(error) => {
                ::tracing::warn!(
                    bucket = ?bucket,
                    key = ?key,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "this emulator's Amazon S3 did not remove a bulk import job's source file"
                );
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rejected row standing at `at` whose source text is `source`.
    fn rejected(at: usize, source: &str) -> RejectedRow {
        RejectedRow {
            at,
            source: source.to_string(),
        }
    }

    /// RULE: a report holds one line per rejected row, each the row as the source
    /// held it followed by the fixed reason it was not processed, in the order the
    /// import read them.
    ///
    /// The rows span what the rule generalises over: how many rows were rejected,
    /// and what a row's own text is — a line of another format, a row short of a
    /// column, one carrying the separator inside a quoted field, and one holding
    /// the report's own reason text, which is still just this row's text.
    #[test]
    fn a_report_names_every_rejected_row_as_the_source_held_it() {
        let cases: &[(&str, Vec<RejectedRow>, &str)] = &[
            ("no row was rejected", vec![], ""),
            (
                "one row of another format",
                vec![rejected(1, "{\"reading\": 1.5}")],
                "{\"reading\": 1.5},partialEntry,Unable to process row.\n",
            ),
            (
                "several rows, in the order the import read them",
                vec![rejected(0, "a1,p1"), rejected(2, "a1,p1,DOUBLE,x,1.5")],
                "a1,p1,partialEntry,Unable to process row.\n\
                 a1,p1,DOUBLE,x,1.5,partialEntry,Unable to process row.\n",
            ),
            (
                "a row carrying the separator inside a quoted field",
                vec![rejected(0, "a1,p1,STRING,x,\"idle, waiting\"")],
                "a1,p1,STRING,x,\"idle, waiting\",partialEntry,Unable to process row.\n",
            ),
            (
                "a row whose own text reads like the reason",
                vec![rejected(0, "partialEntry,Unable to process row.")],
                "partialEntry,Unable to process row.,partialEntry,Unable to process row.\n",
            ),
        ];
        for (case, rows, expected) in cases {
            let report = error_report(rows);
            assert_eq!(
                report, *expected,
                "case {case:?}: expected the report {expected:?}, got {report:?}"
            );
        }
    }

    /// RULE: a report is bounded, and what it holds is whole rows.
    #[test]
    fn a_report_holds_whole_rows_up_to_the_bound() {
        let row = "x".repeat(4096);
        let rows: Vec<RejectedRow> = (0..1_000).map(|at| rejected(at, &row)).collect();
        let report = error_report(&rows);
        assert!(
            report.len() <= MAX_ERROR_REPORT_BYTES,
            "a report is bounded at {MAX_ERROR_REPORT_BYTES} bytes, got {}",
            report.len()
        );
        for (index, line) in report.lines().enumerate() {
            assert_eq!(
                line,
                format!("{row}{UNPROCESSED_ROW}"),
                "line {index} must be a whole row, got {line:?}"
            );
        }
    }

    /// RULE: the report stands directly under the prefix the request stated,
    /// named after the job that wrote it.
    ///
    /// The rows span the forms a prefix takes — a folder name, a deep path, one
    /// written without a trailing separator, and the bucket root — and the forms
    /// the modelled `BulkImportJobName` pattern admits
    /// (`^[\p{L}\p{N}\p{Zs}._:/-]+$`): a name with a space, with punctuation, and
    /// with a separator of its own.
    #[test]
    fn a_report_stands_under_the_prefix_the_request_stated() {
        let job_id = "11111111-2222-4333-8444-555555555555";
        let cases: &[(&str, &str, &str, &str)] = &[
            (
                "a folder name",
                "report/",
                "Historical import",
                "report/Historical import_11111111-2222-4333-8444-555555555555",
            ),
            (
                "a deep path",
                "errors/2026/01/",
                "turbine.import-7",
                "errors/2026/01/turbine.import-7_11111111-2222-4333-8444-555555555555",
            ),
            (
                "a prefix written without a trailing separator",
                "errors",
                "csv_import:2026/01",
                "errorscsv_import:2026/01_11111111-2222-4333-8444-555555555555",
            ),
            (
                "the bucket root",
                "",
                "Import",
                "Import_11111111-2222-4333-8444-555555555555",
            ),
        ];
        for (case, prefix, job_name, expected) in cases {
            let key = error_report_key(prefix, job_name, job_id);
            assert_eq!(
                key, *expected,
                "case {case:?}: expected the key {expected:?}, got {key:?}"
            );
        }
    }
}
