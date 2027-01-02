// SPDX-License-Identifier: CC0-1.0

//! The NAME an asynchronous analysis job's output gives each input object it read.
//!
//! RULE: an `InputDataConfig$S3Uri` is a byte PREFIX of the keys Amazon S3 lists under
//! it, so a job names an analysed object by that key with only WHOLE key components of
//! the prefix removed — the object's own name is reported as Amazon S3 holds it, never
//! shortened by a prefix that stops part-way through it. The name is what an output
//! record's `File` field carries, and what a family whose artifact is one object per
//! input file keys that object by ("the output file name is the same as the input file,
//! with `.out` appended at the end", `OutputDataConfig$S3Uri`), so a client can join a
//! job's output back to the objects it submitted.
//!
//! The rows differ along what the rule generalises over: where the submitted prefix ends
//! (at the delimiter, inside an object's name, at one object), how deep the object sits
//! under it, and which `InputFormat` splits the object into documents.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio`
// carries no `time` feature, so there is no timer driver. It is safe here only because
// every call below is awaited sequentially on a current-thread runtime with nothing in
// the background.
use std::io::Read;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::comprehend_client::{create_bucket_payload, Comprehend};

/// The bucket every run's input and output live in.
const BUCKET: &str = "input-object-names-bucket";

/// The role every submission names.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendRole";

/// Longest a poll waits for the clock to owe a job its terminal status. A job walks two
/// phase spans (`crate::state::LIFECYCLE_PHASE_SPAN` each); this leaves ample head-room
/// on a loaded machine.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again. Nothing is asserted about this interval.
const POLL_PAUSE: Duration = Duration::from_millis(40);

/// A document of two lines, so a `ONE_DOC_PER_LINE` object holds two documents and a
/// `ONE_DOC_PER_FILE` object holds one.
const TWO_LINE_DOCUMENT: &str =
    "Maria Gonzalez joined Acme Corporation in Seattle last March.\n\
     Our support team at Globex Industries resolved the dispute.";

/// One row: the prefix a submission names, the objects written into the bucket, and the
/// `(File, Line)` pairs the job's records must carry, in the order the input is listed.
struct Row {
    case: &'static str,
    /// The submitted `InputDataConfig$S3Uri` key part.
    prefix: &'static str,
    /// Where this row's output goes, so no two rows share a directory.
    output_prefix: &'static str,
    /// `InputDataConfig$InputFormat`, one of
    /// `smithy_query(query="shape", shape="InputFormat")`.
    input_format: &'static str,
    /// The objects this row writes, as whole keys. Some sit outside the prefix, so the
    /// row also pins which objects the prefix selects.
    objects: &'static [&'static str],
    /// The `File` each record names and the `Line` it carries, in listing order.
    records: &'static [(&'static str, Option<u64>)],
}

/// The rows the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "a prefix ending at the delimiter, one document per file",
        prefix: "corpus/",
        output_prefix: "corpus-out/",
        input_format: "ONE_DOC_PER_FILE",
        objects: &["corpus/2026/audit.txt", "corpus/report.txt"],
        records: &[("2026/audit.txt", None), ("report.txt", None)],
    },
    Row {
        case: "a prefix stopping inside the object's name, one document per line",
        prefix: "memos/note-",
        output_prefix: "memos-out/",
        input_format: "ONE_DOC_PER_LINE",
        // `memos/summary.txt` sits under the same folder but NOT under the submitted
        // prefix, so the prefix still selects by bytes and this object is not analysed.
        objects: &["memos/note-east.txt", "memos/note-west.txt", "memos/summary.txt"],
        records: &[
            ("note-east.txt", Some(0)),
            ("note-east.txt", Some(1)),
            ("note-west.txt", Some(0)),
            ("note-west.txt", Some(1)),
        ],
    },
    Row {
        case: "a prefix that is a leading part of a name at the bucket root",
        prefix: "ledger-",
        output_prefix: "ledger-out-directory/",
        input_format: "ONE_DOC_PER_LINE",
        objects: &["ledger-april.txt"],
        records: &[("ledger-april.txt", Some(0)), ("ledger-april.txt", Some(1))],
    },
    Row {
        case: "a folder written without its trailing delimiter",
        prefix: "journal",
        output_prefix: "journal-out-directory/",
        input_format: "ONE_DOC_PER_FILE",
        objects: &["journal/week/one.txt"],
        records: &[("week/one.txt", None)],
    },
    Row {
        case: "a prefix naming one object",
        prefix: "single/only-this-one.txt",
        output_prefix: "single-out/",
        input_format: "ONE_DOC_PER_FILE",
        objects: &["single/only-this-one.txt"],
        records: &[("only-this-one.txt", None)],
    },
];

/// Create `BUCKET`, so a run's reads and writes have somewhere to go.
async fn create_bucket(comprehend: &Comprehend) {
    let (status, body) = comprehend
        .s3(
            "PUT",
            &format!("/{BUCKET}"),
            create_bucket_payload().as_bytes(),
        )
        .await;
    assert_eq!(
        status,
        200,
        "CreateBucket {BUCKET}: expected 200, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// Write one object into `BUCKET`.
async fn put_object(comprehend: &Comprehend, key: &str, body: &[u8]) {
    let (status, response) = comprehend.s3("PUT", &format!("/{BUCKET}/{key}"), body).await;
    assert_eq!(
        status,
        200,
        "PutObject {key}: expected 200, got {status}: {:?}",
        String::from_utf8_lossy(&response)
    );
}

/// Start one entities-detection job for `row` and answer its `JobId`.
async fn start_entities_job(comprehend: &Comprehend, row: &Row, job_name: &str) -> String {
    let body = json!({
        "JobName": job_name,
        "LanguageCode": "en",
        "InputDataConfig": {
            "S3Uri": format!("s3://{BUCKET}/{}", row.prefix),
            "InputFormat": row.input_format,
        },
        "OutputDataConfig": { "S3Uri": format!("s3://{BUCKET}/{}", row.output_prefix) },
        "DataAccessRoleArn": ROLE_ARN,
    });
    let case = row.case;
    let submitted = comprehend.ok("StartEntitiesDetectionJob", &body).await;
    submitted["JobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JobId, got {submitted}"))
        .to_string()
}

/// Look at `job_id` again until the clock owes it a terminal status, and answer the
/// properties it then reports.
async fn settled(comprehend: &Comprehend, case: &str, operation: &str, job_id: &str) -> Value {
    // `DescribeEntitiesDetectionJob` answers `EntitiesDetectionJobProperties`, and every
    // family's Describe answers the member named after its own job the same way.
    let properties_member = format!(
        "{}Properties",
        operation.strip_prefix("Describe").unwrap_or(operation)
    );
    let started = Instant::now();
    let mut seen: Vec<String> = Vec::new();
    loop {
        let output = comprehend
            .ok(operation, &json!({ "JobId": job_id }))
            .await;
        let properties = output[&properties_member].clone();
        let status = properties["JobStatus"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if seen.last() != Some(&status) {
            seen.push(status.clone());
        }
        if matches!(status.as_str(), "COMPLETED" | "FAILED" | "STOPPED") {
            assert_eq!(
                status, "COMPLETED",
                "case {case:?}: expected the run to COMPLETE, statuses seen {seen:?}: \
                 {properties}"
            );
            return properties;
        }
        assert!(
            started.elapsed() < SETTLE_TIMEOUT,
            "case {case:?}: the job never reached a terminal status; statuses seen: {seen:?}"
        );
        sleep(POLL_PAUSE);
    }
}

/// The JSON records the `output.tar.gz` at `archive` holds: it is gunzipped, its single
/// `output` member read, and each line parsed.
fn archive_records(case: &str, archive: &[u8]) -> Vec<Value> {
    let decoder = flate2::read::GzDecoder::new(archive);
    let mut tar = tar::Archive::new(decoder);
    let mut body = String::new();
    for entry in tar
        .entries()
        .unwrap_or_else(|error| panic!("case {case:?}: the output archive is not a tar: {error}"))
    {
        let mut entry = entry
            .unwrap_or_else(|error| panic!("case {case:?}: unreadable archive entry: {error}"));
        entry
            .read_to_string(&mut body)
            .unwrap_or_else(|error| panic!("case {case:?}: unreadable archive member: {error}"));
    }
    body.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("case {case:?}: {line:?} is not JSON: {error}"))
        })
        .collect()
}

#[tokio::test]
async fn an_output_record_names_the_whole_key_component_of_the_object_it_came_from() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;
    for row in ROWS {
        for key in row.objects {
            put_object(&comprehend, key, TWO_LINE_DOCUMENT.as_bytes()).await;
        }
    }

    // Every job is started before any is polled, so the rows' processing spans overlap
    // rather than being waited for one after another.
    let mut jobs: Vec<(&Row, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let job_id = start_entities_job(&comprehend, row, &format!("names-row-{index}")).await;
        jobs.push((row, job_id));
    }

    for (row, job_id) in &jobs {
        let case = row.case;
        let properties = settled(
            &comprehend,
            case,
            "DescribeEntitiesDetectionJob",
            job_id,
        )
        .await;
        let reported = properties["OutputDataConfig"]["S3Uri"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let key = reported
            .strip_prefix(&format!("s3://{BUCKET}/"))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the archive's own location, got {properties}")
            })
            .to_string();
        let (status, archive) = comprehend.s3("GET", &format!("/{BUCKET}/{key}"), b"").await;
        assert_eq!(
            status, 200,
            "case {case:?}: the reported output archive must be readable at {key:?}, got \
             {status}"
        );

        let records = archive_records(case, &archive);
        let named: Vec<(String, Option<u64>)> = records
            .iter()
            .map(|record| {
                (
                    record["File"].as_str().unwrap_or_default().to_string(),
                    record.get("Line").and_then(Value::as_u64),
                )
            })
            .collect();
        let expected: Vec<(String, Option<u64>)> = row
            .records
            .iter()
            .map(|(file, line)| ((*file).to_string(), *line))
            .collect();
        assert_eq!(
            named, expected,
            "case {case:?}: the prefix {:?} selects {:?}, so its records must name \
             {expected:?}, got {named:?}",
            row.prefix, row.objects,
        );
    }
}

#[tokio::test]
async fn a_per_input_file_output_object_is_keyed_by_the_whole_key_component() {
    let comprehend = Comprehend::with_object_storage();
    create_bucket(&comprehend).await;

    // The PII family is the one whose artifact is an object per analysed input file,
    // named after that file, so the same naming rule decides an output KEY there.
    let case = "a prefix stopping inside the object's name";
    let objects = ["receipts/scan-north.txt", "receipts/scan-south.txt"];
    for key in objects {
        put_object(&comprehend, key, TWO_LINE_DOCUMENT.as_bytes()).await;
    }

    let body = json!({
        "LanguageCode": "en",
        "Mode": "ONLY_OFFSETS",
        "InputDataConfig": {
            "S3Uri": format!("s3://{BUCKET}/receipts/scan-"),
            "InputFormat": "ONE_DOC_PER_LINE",
        },
        "OutputDataConfig": { "S3Uri": format!("s3://{BUCKET}/receipts-out/") },
        "DataAccessRoleArn": ROLE_ARN,
    });
    let submitted = comprehend
        .ok("StartPiiEntitiesDetectionJob", &body)
        .await;
    let job_id = submitted["JobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JobId, got {submitted}"))
        .to_string();
    let properties = settled(
        &comprehend,
        case,
        "DescribePiiEntitiesDetectionJob",
        &job_id,
    )
    .await;
    let directory = properties["OutputDataConfig"]["S3Uri"]
        .as_str()
        .unwrap_or_default()
        .strip_prefix("s3://")
        .unwrap_or_else(|| panic!("case {case:?}: expected an S3 URI, got {properties}"))
        .to_string();

    for key in objects {
        let name = key
            .strip_prefix("receipts/")
            .expect("the row's objects sit under the folder");
        let path = format!("{directory}{name}.out");
        let (status, written) = comprehend.s3("GET", &format!("/{path}"), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the output of {key:?} at {path:?}, got {status}"
        );
        let written = String::from_utf8(written)
            .unwrap_or_else(|error| panic!("case {case:?}: {path:?} is not UTF-8: {error}"));
        for (line, record) in written
            .lines()
            .filter(|line| !line.trim().is_empty())
            .enumerate()
        {
            let record: Value = serde_json::from_str(record)
                .unwrap_or_else(|error| panic!("case {case:?}: {record:?} is not JSON: {error}"));
            assert_eq!(
                record["File"].as_str(),
                Some(name),
                "case {case:?}: a record names the object's whole name, got {record}"
            );
            assert_eq!(
                record["Line"].as_u64(),
                Some(line as u64),
                "case {case:?}: a record names the line it came from, got {record}"
            );
        }
    }
}
