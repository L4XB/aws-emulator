// SPDX-License-Identifier: CC0-1.0

//! What an accepted bulk import leaves behind in Amazon S3, driven end to end
//! over HTTP with the emulator's own object store mounted beside this service on
//! ONE engine — exactly as the assembled router mounts them — so the objects a
//! job writes and removes are objects Amazon S3 really holds.
//!
//! The rules these suites pin:
//!
//! * `deleteFilesAfterImport` is "if set to true, your data files is deleted from
//!   S3, after ingestion into IoT SiteWise storage": a job created with it has
//!   every file it named removed from the bucket that holds it, and a job created
//!   without it has none removed — so no job's sources go because another job
//!   asked for its own to;
//! * `errorReportLocation` is "the Amazon S3 destination where errors associated
//!   with the job creation request are saved": a job with rows it could not
//!   process saves exactly one object directly under that prefix, named after the
//!   job, holding one line per rejected row — the row as the source held it, then
//!   the fixed reason it was not processed — while a job that rejected no row
//!   saves nothing there at all;
//! * a `FileFormat` names ONE of its alternative members (`csv`, `parquet`,
//!   `mp4`, `annotation`), so a request whose format states several of them, or
//!   none, is refused with the modelled `InvalidRequestException` and creates no
//!   job and removes no file.
//!
//! The HTTP harness (`call`, `error_code`, the asset fixture) is
//! `asset_lifecycle`'s and the object-store harness (`router_with_object_store`,
//! `s3`, `create_bucket`, `stage`, `settled_job_status`) is `capture_import`'s;
//! this suite reuses both rather than growing copies.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::asset_lifecycle::{call, create_asset, create_model, error_code, property_id};
use crate::capture_import::{
    create_bucket, router_with_object_store, s3, settled_job_status, stage, BUCKET, JOB_ROLE_ARN,
};

/// The wire error code `CreateBulkImportJob` refuses a bad request with
/// (`smithy_query(query="operation", operation="CreateBulkImportJob")` —
/// `InvalidRequestException`, client, HTTP 400).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The whole sentence a request stating other than one file format is refused
/// with.
///
/// Written out here rather than imported from the crate, so the suite pins the
/// text a caller reads instead of agreeing with whatever the handler holds. It is
/// entirely fixed: no part of it comes from the request or from state.
const ONE_JOB_FORMAT: &str = "Job configuration must contain one job format.";

/// What every line of an error report carries after the row itself — the same
/// independent oracle: fixed text, with the ROW as its only variable part.
const UNPROCESSED_ROW: &str = ",partialEntry,Unable to process row.";

/// The `columnNames` every CSV below is written under, in the order its fields
/// follow. Source: `smithy_query(query="shape", shape="ColumnName")` — the pair
/// form of an identifier, the data type, the timestamp and the value.
const COLUMNS: [&str; 5] = [
    "ASSET_ID",
    "PROPERTY_ID",
    "DATA_TYPE",
    "TIMESTAMP_SECONDS",
    "VALUE",
];

/// A row naming an asset this account does not hold: ids of the form every `ID`
/// member models (a lowercase hyphenated UUID that is not the all-zero one),
/// which no create minted. Such a row describes a sample, so it is rejected by
/// the LANDING step rather than by the reading of the file.
const UNKNOWN_STREAM_ROW: &str = "11111111-2222-4333-8444-555555555555,\
                                  22222222-3333-4444-8555-666666666666,\
                                  DOUBLE,1700000000,9.0";

/// The `jobConfiguration` a CSV import states: the column list above.
fn csv_configuration() -> Value {
    json!({ "fileFormat": { "csv": { "columnNames": COLUMNS } } })
}

/// A router holding the staging bucket, an asset with a DOUBLE measurement
/// property, and the `(assetId, propertyId)` pair the staged rows name.
async fn fixture() -> (MultiServiceRouter, String, String) {
    let router = router_with_object_store();
    create_bucket(&router).await;
    let model = create_model(
        &router,
        "Mixer",
        json!([{ "name": "Pressure", "dataType": "DOUBLE", "type": { "measurement": {} } }]),
    )
    .await;
    let asset = create_asset(&router, "Mixer1", &model).await;
    let (status, described) = call(&router, "GET", &format!("/assets/{asset}"), None).await;
    assert_eq!(status, 200, "DescribeAsset: got {status} {described}");
    let property = property_id(&described["assetProperties"], "Pressure");
    (router, asset, property)
}

/// One CSV row naming the fixture's stream: its fields in the order [`COLUMNS`]
/// declares them, with the line terminator that ends it.
fn row(asset: &str, property: &str, seconds: i64, value: &str) -> String {
    format!("{asset},{property},DOUBLE,{seconds},{value}\n")
}

/// `POST /jobs` with `body`.
async fn create_job(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", "/jobs", Some(body)).await
}

/// The text of the object at `key`, or `None` when the store serves no such
/// object — the one question both halves of a settled import are asked.
async fn object_text(router: &MultiServiceRouter, key: &str) -> Option<String> {
    let read = s3(router)
        .get_object()
        .bucket(BUCKET)
        .key(key)
        .send()
        .await
        .ok()?;
    let bytes = read.body.collect().await.ok()?.into_bytes();
    Some(String::from_utf8_lossy(bytes.as_ref()).into_owned())
}

/// Whether Amazon S3 still answers for the object at `key`, asked the way a
/// client checks for one: `HeadObject`.
async fn object_is_held(router: &MultiServiceRouter, key: &str) -> bool {
    s3(router)
        .head_object()
        .bucket(BUCKET)
        .key(key)
        .send()
        .await
        .is_ok()
}

/// The keys of every object under `prefix`, in the order the listing reported
/// them.
async fn keys_under(router: &MultiServiceRouter, prefix: &str) -> Vec<String> {
    let listed = s3(router)
        .list_objects_v2()
        .bucket(BUCKET)
        .prefix(prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("ListObjectsV2({prefix}): {error:?}"));
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// The `jobName`s `ListBulkImportJobs` reports for the account.
async fn listed_job_names(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "GET", "/jobs", None).await;
    assert_eq!(status, 200, "ListBulkImportJobs: got {status} {body}");
    body["jobSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("a listing holds a jobSummaries list, got {body}"))
        .iter()
        .filter_map(|summary| summary["name"].as_str().map(str::to_string))
        .collect()
}

// ---------------------------------------------------------------------------
// deleteFilesAfterImport
// ---------------------------------------------------------------------------

/// One job of the delete table: what it states for `deleteFilesAfterImport` and
/// how many files it names.
struct DeleteCase {
    case: &'static str,
    /// What the create states for the flag; `None` leaves the member unsaid.
    flag: Option<bool>,
    /// How many source files the job names.
    files: usize,
}

/// RULE: a bulk import job created with `deleteFilesAfterImport` has every file
/// it named removed from Amazon S3 once those files have been read, and a job
/// created without it has none removed.
///
/// The rows span what the rule generalises over: the three things a create can
/// say about the flag (true, false, unsaid) and how many files one job names
/// (one, several). Every job runs over sources of its own in one bucket, and
/// every source is checked after every job has finished, so a source that went
/// because ANOTHER job asked for its own to go is a failure of this test.
#[tokio::test]
async fn delete_files_after_import_removes_the_sources_of_the_job_that_asked_and_no_others() {
    let (router, asset, property) = fixture().await;
    let cases: &[DeleteCase] = &[
        DeleteCase {
            case: "the flag is true",
            flag: Some(true),
            files: 1,
        },
        DeleteCase {
            case: "the flag is false",
            flag: Some(false),
            files: 1,
        },
        DeleteCase {
            case: "the flag is left unsaid",
            flag: None,
            files: 1,
        },
        DeleteCase {
            case: "the flag is true over several files",
            flag: Some(true),
            files: 3,
        },
        DeleteCase {
            case: "the flag is false over several files",
            flag: Some(false),
            files: 2,
        },
    ];

    // Stage one source per file of every job, each holding a row of its own, so
    // an object that is still there is that job's own source and nobody else's.
    let mut staged: Vec<(usize, Vec<(String, String)>)> = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let mut files = Vec::new();
        for file in 0..case.files {
            let key = format!("incoming/{index}/{file}.csv");
            let body = row(
                &asset,
                &property,
                1_700_000_000 + (index * 10 + file) as i64,
                "1.5",
            );
            stage(&router, &key, body.as_bytes()).await;
            files.push((key, body));
        }
        staged.push((index, files));
    }

    // Every job runs to its terminal status before anything is checked.
    for ((index, files), case) in staged.iter().zip(cases) {
        let mut body = json!({
            "jobName": format!("source-import-{index}"),
            "jobRoleArn": JOB_ROLE_ARN,
            "files": files
                .iter()
                .map(|(key, _)| json!({ "bucket": BUCKET, "key": key }))
                .collect::<Vec<Value>>(),
            "errorReportLocation": { "bucket": BUCKET, "prefix": format!("errors/{index}/") },
            "jobConfiguration": csv_configuration(),
            "adaptiveIngestion": true,
        });
        if let Some(flag) = case.flag {
            body.as_object_mut()
                .expect("an object body")
                .insert("deleteFilesAfterImport".to_string(), json!(flag));
        }
        let (status, started) = create_job(&router, body).await;
        assert_eq!(
            status, 202,
            "case {:?}: the import must be accepted, got {status} {started}",
            case.case
        );
        let job_id = started["jobId"].as_str().unwrap_or_default().to_string();
        let terminal = settled_job_status(&router, &job_id).await;
        assert_eq!(
            terminal, "COMPLETED",
            "case {:?}: every row named this account's stream, got {terminal:?}",
            case.case
        );
        // What the job echoes about the flag and what it did to the files are the
        // same decision, so the read is asserted beside the bucket.
        let (status, described) = call(&router, "GET", &format!("/jobs/{job_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: DescribeBulkImportJob: got {status} {described}",
            case.case
        );
        assert_eq!(
            described["deleteFilesAfterImport"].as_bool(),
            case.flag,
            "case {:?}: the read reports the flag the create stated, got {described}",
            case.case
        );
    }

    for ((_, files), case) in staged.iter().zip(cases) {
        for (key, body) in files {
            let held = object_is_held(&router, key).await;
            if case.flag == Some(true) {
                assert!(
                    !held,
                    "case {:?}: the source {key} must be gone from the bucket, \
                     Amazon S3 still answers for it",
                    case.case
                );
                continue;
            }
            assert!(
                held,
                "case {:?}: the source {key} must still be in the bucket, \
                 Amazon S3 answers for it no longer",
                case.case
            );
            let text = object_text(&router, key).await;
            assert_eq!(
                text.as_deref(),
                Some(body.as_str()),
                "case {:?}: the kept source {key} must be unchanged, got {text:?}",
                case.case
            );
        }
    }
}

// ---------------------------------------------------------------------------
// errorReportLocation
// ---------------------------------------------------------------------------

/// One job of the report table: the lines its file holds and which of them the
/// import cannot process.
struct ReportCase {
    case: &'static str,
    /// The lines of the staged file, in order. `true` marks a line the import
    /// must reject, which is the line the report must then name.
    lines: &'static [(&'static str, bool)],
}

/// RULE: a bulk import job saves the rows it could not process under the
/// `errorReportLocation` the create named — one object directly under that
/// prefix, named after the job, holding one line per rejected row: the row
/// exactly as the source held it, then the fixed reason it was not processed. A
/// job that rejected no row saves nothing there.
///
/// The rows span what the rule generalises over: WHY a row is not processed (a
/// line that is no row of this format at all, a row short of its columns, a row
/// whose timestamp is not a number, and a row naming a stream this account does
/// not hold — the two different steps of an import that reject rows), how many
/// rows of one file are rejected, where in the file they stand, and a file every
/// row of which lands.
#[tokio::test]
async fn the_rows_a_job_could_not_process_are_saved_under_its_error_report_location() {
    let (router, asset, property) = fixture().await;
    let cases: &[ReportCase] = &[
        ReportCase {
            case: "a line that is no row of this format, after a good one",
            lines: &[
                ("GOOD", false),
                ("{\"assetId\": \"x\", \"value\": 1.5}", true),
            ],
        },
        ReportCase {
            case: "a line that is no row of this format, before a good one",
            lines: &[("{\"value\": 1.5}", true), ("GOOD", false)],
        },
        ReportCase {
            case: "a row short of its columns",
            lines: &[("GOOD", false), ("a1,p1", true), ("GOOD", false)],
        },
        ReportCase {
            case: "a row whose timestamp is no number",
            lines: &[("a1,p1,DOUBLE,yesterday,1.5", true)],
        },
        ReportCase {
            case: "a row naming a stream this account does not hold",
            lines: &[("GOOD", false), (UNKNOWN_STREAM_ROW, true)],
        },
        ReportCase {
            case: "several rejected rows, in the order the file held them",
            lines: &[
                ("{\"value\": 1.5}", true),
                ("GOOD", false),
                ("a1,p1", true),
                (UNKNOWN_STREAM_ROW, true),
            ],
        },
        ReportCase {
            case: "every row lands",
            lines: &[("GOOD", false), ("GOOD", false)],
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        // The good rows differ in their instant, so each one really lands rather
        // than replacing the one before it.
        let mut seconds = 1_700_100_000 + (index as i64) * 1_000;
        let mut text = String::new();
        let mut expected: Vec<String> = Vec::new();
        for (line, rejected) in case.lines {
            if *line == "GOOD" {
                text.push_str(&row(&asset, &property, seconds, "1.5"));
                seconds += 1;
                continue;
            }
            text.push_str(line);
            text.push('\n');
            if *rejected {
                expected.push(format!("{line}{UNPROCESSED_ROW}"));
            }
        }
        let key = format!("batch/{index}/mixed.csv");
        stage(&router, &key, text.as_bytes()).await;

        let prefix = format!("report/{index}/");
        let job_name = format!("report-import-{index}");
        let (status, started) = create_job(
            &router,
            json!({
                "jobName": &job_name,
                "jobRoleArn": JOB_ROLE_ARN,
                "files": [{ "bucket": BUCKET, "key": &key }],
                "errorReportLocation": { "bucket": BUCKET, "prefix": &prefix },
                "jobConfiguration": csv_configuration(),
                "adaptiveIngestion": true,
                "deleteFilesAfterImport": false,
            }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {:?}: the import must be accepted, got {status} {started}",
            case.case
        );
        let job_id = started["jobId"].as_str().unwrap_or_default().to_string();
        let terminal = settled_job_status(&router, &job_id).await;
        let wanted = if expected.is_empty() {
            "COMPLETED"
        } else {
            "COMPLETED_WITH_FAILURES"
        };
        assert_eq!(
            terminal, wanted,
            "case {:?}: expected the job to finish {wanted}, got {terminal:?}",
            case.case
        );

        let reports = keys_under(&router, &prefix).await;
        if expected.is_empty() {
            assert!(
                reports.is_empty(),
                "case {:?}: a job that rejected no row saves nothing under its prefix, \
                 got {reports:?}",
                case.case
            );
        } else {
            assert_eq!(
                reports.len(),
                1,
                "case {:?}: expected one object under {prefix}, got {reports:?}",
                case.case
            );
            let report_key = reports.first().map(String::as_str).unwrap_or_default();
            assert!(
                report_key.starts_with(&format!("{prefix}{job_name}_")),
                "case {:?}: the report stands under the prefix, named after the job: \
                 got {report_key:?}",
                case.case
            );
            let held = object_text(&router, report_key).await;
            let lines: Vec<String> = held
                .as_deref()
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect();
            assert_eq!(
                lines, expected,
                "case {:?}: expected the report {expected:?}, got {held:?}",
                case.case
            );
        }

        // The rows it COULD process are still landed, and the source is kept: the
        // create stated `deleteFilesAfterImport` false.
        assert!(
            object_is_held(&router, &key).await,
            "case {:?}: the source {key} must be kept, Amazon S3 answers for it no longer",
            case.case
        );
    }

    // Every good row of every case read back through the stream it named, so a
    // report over the rejected rows did not cost the accepted ones.
    let (status, history) = call(
        &router,
        "GET",
        &format!("/properties/history?assetId={asset}&propertyId={property}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "GetAssetPropertyValueHistory: got {status} {history}"
    );
    let landed = history["assetPropertyValueHistory"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    let good: usize = cases
        .iter()
        .map(|case| case.lines.iter().filter(|(line, _)| *line == "GOOD").count())
        .sum();
    assert_eq!(
        landed, good,
        "expected the {good} rows that describe a sample to be landed, got {history}"
    );
}

// ---------------------------------------------------------------------------
// The one-of rule over FileFormat
// ---------------------------------------------------------------------------

/// Every `FileFormat` member, stated on its own. Source:
/// `smithy_query(query="shape", shape="FileFormat")` — csv, parquet, mp4,
/// annotation; `csv` is the one with a body of its own, and its column list has
/// to describe a usable row.
fn one_format(member: &str) -> Value {
    match member {
        "csv" => json!({ "csv": { "columnNames": COLUMNS } }),
        other => json!({ other: {} }),
    }
}

/// A `FileFormat` stating each member of `members` at once.
fn formats(members: &[&str]) -> Value {
    let mut format = serde_json::Map::new();
    for member in members {
        let stated = one_format(member);
        for (name, body) in stated.as_object().expect("an object format") {
            format.insert(name.clone(), body.clone());
        }
    }
    Value::Object(format)
}

/// RULE: a `FileFormat` states exactly ONE of its alternative members, so a
/// request whose format states several of them — or none — is refused with the
/// modelled `InvalidRequestException` (HTTP 400) and creates no job; a format
/// stating one is accepted.
///
/// The rows span what the rule generalises over: which members are stated
/// together, how many (two, three, all four, and none at all), and each member
/// stated alone. Every case is run twice — with the format on the job's own
/// `jobConfiguration` and with it on the FILE, which is the same shape in both
/// places — and every create states `deleteFilesAfterImport`, so a refused
/// request can be shown to have removed nothing.
#[tokio::test]
async fn a_file_format_naming_other_than_one_member_is_refused() {
    let (router, asset, property) = fixture().await;
    // (case, the members the format states, whether the create is accepted).
    let cases: &[(&str, &[&str], bool)] = &[
        ("csv and parquet", &["csv", "parquet"], false),
        ("csv and mp4", &["csv", "mp4"], false),
        ("parquet and annotation", &["parquet", "annotation"], false),
        ("mp4 and annotation", &["mp4", "annotation"], false),
        ("three members", &["csv", "parquet", "mp4"], false),
        (
            "every member",
            &["csv", "parquet", "mp4", "annotation"],
            false,
        ),
        ("no member at all", &[], false),
        ("csv alone", &["csv"], true),
        ("parquet alone", &["parquet"], true),
        ("mp4 alone", &["mp4"], true),
        ("annotation alone", &["annotation"], true),
    ];

    for (index, (case, members, accepted)) in cases.iter().enumerate() {
        for (where_stated, on_the_job) in [("the job configuration", true), ("the file", false)] {
            let key = format!("formats/{index}/{}.csv", usize::from(on_the_job));
            let body = row(&asset, &property, 1_700_200_000 + index as i64, "1.5");
            stage(&router, &key, body.as_bytes()).await;
            let job_name = format!("format-import-{index}-{}", usize::from(on_the_job));
            let format = formats(members);
            let mut file = json!({ "bucket": BUCKET, "key": &key });
            let mut request = json!({
                "jobName": &job_name,
                "jobRoleArn": JOB_ROLE_ARN,
                "errorReportLocation": { "bucket": BUCKET, "prefix": "formats/errors/" },
                "deleteFilesAfterImport": true,
            });
            if on_the_job {
                request
                    .as_object_mut()
                    .expect("an object body")
                    .insert("jobConfiguration".to_string(), json!({ "fileFormat": format }));
            } else {
                file.as_object_mut()
                    .expect("an object file")
                    .insert("fileFormat".to_string(), format);
            }
            request
                .as_object_mut()
                .expect("an object body")
                .insert("files".to_string(), json!([file]));

            let (status, answered) = create_job(&router, request).await;
            let label = format!("{case} stated on {where_stated}");
            if *accepted {
                assert_eq!(
                    status, 202,
                    "case {label:?}: a format naming one member is accepted, got {status} \
                     {answered}"
                );
                assert!(
                    listed_job_names(&router).await.contains(&job_name),
                    "case {label:?}: the accepted job must be listed"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {label:?}: expected the modelled refusal, got {status} {answered}"
            );
            assert!(
                error_code(&answered).contains(INVALID_REQUEST),
                "case {label:?}: expected {INVALID_REQUEST}, got {answered}"
            );
            assert_eq!(
                answered["message"].as_str(),
                Some(ONE_JOB_FORMAT),
                "case {label:?}: expected the message {ONE_JOB_FORMAT:?}, got {answered}"
            );
            // Nothing was created and nothing was removed: the refused name is
            // held by no job, and the source the request named is still there
            // despite `deleteFilesAfterImport`.
            assert!(
                !listed_job_names(&router).await.contains(&job_name),
                "case {label:?}: the refused job name must be held by no job"
            );
            let kept = object_text(&router, &key).await;
            assert_eq!(
                kept.as_deref(),
                Some(body.as_str()),
                "case {label:?}: the source {key} must be left in place, got {kept:?}"
            );
        }
    }
}
