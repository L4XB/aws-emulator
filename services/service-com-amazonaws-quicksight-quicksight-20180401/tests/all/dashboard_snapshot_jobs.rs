// SPDX-License-Identifier: CC0-1.0

//! Dashboard snapshot jobs, end to end over the wire.
//!
//! RULE under test: **`StartDashboardSnapshotJob` records a job under
//! `(AwsAccountId, DashboardId, SnapshotJobId)`, rendering ONE file per file group the
//! request names in the format that file names out of the dashboard's published version;
//! `DescribeDashboardSnapshotJob` answers from that record with the status the clock has made
//! due; and once the job's completion falls due each rendered file is stored in the S3
//! destination the request named, which is what `DescribeDashboardSnapshotJobResult` reports
//! the `s3://` URI of.** A request that names a dashboard the account does not hold, a sheet
//! the dashboard does not present, no anonymous user to generate the snapshot for, or a job
//! id another job of that dashboard still holds, is refused and records nothing. A refusal
//! classes the condition it refuses: a resource the request names and the service cannot find
//! — a dashboard, or a sheet of it — is a 404 `ResourceNotFoundException`, and the sheet
//! refusal states only the sheet id the request carried. A read of a snapshot job the
//! dashboard holds none of states a fixed sentence about the requested job.
//!
//! The rows vary what the rule generalises over: the format each file is in (every value of
//! the model's `SnapshotFileFormatType`), how many file groups the request names, how many
//! sheets a file selects and with which scope, whether a destination is configured at all,
//! and the account and dashboard the job belongs to.
//!
//! Amazon S3 is mounted beside QuickSight on ONE engine, so the bucket a job lands in is a
//! real bucket of this emulator's object store and every file this suite asserts about is
//! read back through S3's own `GetObject` — a snapshot reported as stored is a snapshot the
//! owning service hands out.
//!
//! Nothing here waits on the wall clock: a case that observes a status moves the job's own
//! stored due instants, which is what the handlers read the clock against.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_quicksight_quicksight_20180401::state as qs_state;
use service_com_amazonaws_quicksight_quicksight_20180401::EmulatedService;

/// The account every row uses unless it is about account keying.
const ACCOUNT: &str = "000000000000";

/// A second, unrelated 12-digit account id, for the rows about keying.
const OTHER_ACCOUNT: &str = "210987654321";

/// The Region the suite signs for, and the Region every destination bucket is in.
const REGION: &str = "us-west-2";

/// The sheets every fixture dashboard presents.
const FIRST_SHEET: &str = "sheet-1";

/// See [`FIRST_SHEET`].
const SECOND_SHEET: &str = "sheet-2";

/// QuickSight and Amazon S3 on one shared engine.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases are about the handlers, not about signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // The bucket a snapshot job lands its files in is a bucket of THIS object store.
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// The in-process transport a client of this emulator's own Amazon S3 travels over.
    fn s3(&self) -> ::aws_sdk_s3::Client {
        ::service_common::s3_client::s3_client(&EmbeddedEmulator::from_router(self.router.clone()), REGION)
    }

    /// Dispatch one QuickSight request signed for [`REGION`] and answer its status and parsed
    /// JSON body.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("a JSON body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://quicksight.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/quicksight/aws4_request, \
                     SignedHeaders=host, Signature=abc"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create the fixture dashboard `dashboard_id`, presenting [`FIRST_SHEET`] and
    /// [`SECOND_SHEET`].
    async fn create_dashboard(&self, case: &str, account: &str, dashboard_id: &str) {
        let (status, body) = self
            .call(
                "POST",
                &format!("/accounts/{account}/dashboards/{dashboard_id}"),
                Some(json!({
                    "Name": "Snapshot fixture",
                    "Definition": {
                        "DataSetIdentifierDeclarations": [{
                            "Identifier": "orders",
                            "DataSetArn": format!(
                                "arn:aws:quicksight:{REGION}:{account}:dataset/orders"
                            ),
                        }],
                        "Sheets": [
                            { "SheetId": FIRST_SHEET, "Name": "Overview" },
                            { "SheetId": SECOND_SHEET },
                        ],
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the fixture dashboard create expected 200, got {status} with {body}"
        );
    }

    /// Create the destination bucket `bucket` in this emulator's own object store.
    async fn create_bucket(&self, case: &str, bucket: &str) {
        self.s3()
            .create_bucket()
            .bucket(bucket)
            // A create addressed to a Region's own endpoint states that Region as its
            // location constraint, which is what Amazon S3 admits outside its default Region.
            .create_bucket_configuration(
                ::aws_sdk_s3::types::CreateBucketConfiguration::builder()
                    .location_constraint(::aws_sdk_s3::types::BucketLocationConstraint::from(
                        REGION,
                    ))
                    .build(),
            )
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the fixture bucket create must succeed: {error:?}")
            });
    }

    /// `StartDashboardSnapshotJob`.
    async fn start_snapshot_job(
        &self,
        account: &str,
        dashboard_id: &str,
        body: Value,
    ) -> (u16, Value) {
        self.call(
            "POST",
            &format!("/accounts/{account}/dashboards/{dashboard_id}/snapshot-jobs"),
            Some(body),
        )
        .await
    }

    /// `DescribeDashboardSnapshotJob`.
    async fn describe_snapshot_job(
        &self,
        account: &str,
        dashboard_id: &str,
        job_id: &str,
    ) -> (u16, Value) {
        self.call(
            "GET",
            &format!("/accounts/{account}/dashboards/{dashboard_id}/snapshot-jobs/{job_id}"),
            None,
        )
        .await
    }

    /// `DescribeDashboardSnapshotJobResult`.
    async fn describe_snapshot_job_result(
        &self,
        account: &str,
        dashboard_id: &str,
        job_id: &str,
    ) -> (u16, Value) {
        self.call(
            "GET",
            &format!(
                "/accounts/{account}/dashboards/{dashboard_id}/snapshot-jobs/{job_id}/result"
            ),
            None,
        )
        .await
    }

    /// Move the job's stored due instants, so a case observes a status without waiting for
    /// the clock: `started` and `completed` say whether the run and the completion are due.
    fn settle(
        &self,
        case: &str,
        account: &str,
        dashboard_id: &str,
        job_id: &str,
        started: bool,
        completed: bool,
    ) {
        let state = qs_state::service_state(&*self.engine).expect("the QuickSight store");
        let mut store = state.lock();
        let record = store
            .dashboard_snapshot_jobs
            .get_mut(&(
                account.to_string(),
                dashboard_id.to_string(),
                job_id.to_string(),
            ))
            .unwrap_or_else(|| panic!("case {case:?}: the started job is not stored"));
        let now = SystemTime::now();
        // A due instant is set a whole second clear of now in each direction, so no case
        // depends on how fast the host runs between this write and the read that follows.
        let past = now - Duration::from_secs(1);
        let future = now + Duration::from_secs(3_600);
        record.starts_at = if started { past } else { future };
        record.completes_at = if completed { past } else { future };
    }

    /// The bytes and the media type the object store holds at `bucket`/`key`.
    async fn object(&self, case: &str, bucket: &str, key: &str) -> (Vec<u8>, Option<String>) {
        let answer = self
            .s3()
            .get_object()
            .bucket(bucket)
            .key(key)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: s3://{bucket}/{key} must be held by the object store: {error}")
            });
        let media_type = answer.content_type().map(str::to_string);
        let bytes = answer
            .body
            .collect()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the object body must read: {error}"))
            .into_bytes()
            .to_vec();
        (bytes, media_type)
    }
}

/// One anonymous user, which is what a snapshot job is generated for.
fn anonymous_user_configuration() -> Value {
    json!({
        "AnonymousUsers": [{
            "RowLevelPermissionTags": [{ "Key": "region", "Value": "west" }],
        }],
    })
}

/// A `SnapshotFileGroup` of one file, in `format`, selecting `sheets` with the scope each
/// entry names.
fn file_group(format: &str, sheets: &[(&str, &str)]) -> Value {
    json!({
        "Files": [{
            "FormatType": format,
            "SheetSelections": sheets
                .iter()
                .map(|(sheet_id, scope)| json!({
                    "SheetId": sheet_id,
                    "SelectionScope": scope,
                }))
                .collect::<Vec<Value>>(),
        }],
    })
}

/// The S3 destination configuration naming `bucket` under `prefix`.
fn destination(bucket: &str, prefix: &str) -> Value {
    json!({
        "S3Destinations": [{
            "BucketConfiguration": {
                "BucketName": bucket,
                "BucketPrefix": prefix,
                "BucketRegion": REGION,
            },
        }],
    })
}

/// The error shape a refusal body names.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The file groups a result reports for the one anonymous user the job was started for.
fn result_file_groups(body: &Value) -> Vec<Value> {
    body["Result"]["AnonymousUsers"][0]["FileGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One row of the rendering table: what the job asks for, and what each of its files is.
struct Row {
    case: &'static str,
    account: &'static str,
    dashboard_id: &'static str,
    job_id: &'static str,
    /// The file groups the start submits.
    file_groups: Vec<Value>,
    /// One entry per file the job owes, in order: the extension its key ends in, the media
    /// type the object carries, and the bytes the document must begin with.
    ///
    /// The magic bytes are each format's own file header: `%PDF-` opens a PDF document, `PK`
    /// opens the zip container an Office Open XML workbook is, and a CSV file opens with the
    /// first column of its heading row.
    files: Vec<(&'static str, &'static str, &'static [u8])>,
}

fn rendering_rows() -> Vec<Row> {
    vec![
        Row {
            case: "one PDF of one sheet, every visual on it",
            account: ACCOUNT,
            dashboard_id: "pdf-dashboard",
            job_id: "pdf-job",
            file_groups: vec![file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
            files: vec![("pdf", "application/pdf", b"%PDF-")],
        },
        Row {
            case: "one CSV of both sheets, one of them by selected visuals",
            account: ACCOUNT,
            dashboard_id: "csv-dashboard",
            job_id: "csv-job",
            file_groups: vec![json!({
                "Files": [{
                    "FormatType": "CSV",
                    "SheetSelections": [
                        {
                            "SheetId": FIRST_SHEET,
                            "SelectionScope": "SELECTED_VISUALS",
                            "VisualIds": ["visual-1", "visual-2"],
                        },
                        { "SheetId": SECOND_SHEET, "SelectionScope": "ALL_VISUALS" },
                    ],
                }],
            })],
            files: vec![("csv", "text/csv", b"Dashboard,")],
        },
        Row {
            case: "one Excel workbook, in another account",
            account: OTHER_ACCOUNT,
            dashboard_id: "excel-dashboard",
            job_id: "excel-job",
            file_groups: vec![file_group("EXCEL", &[(SECOND_SHEET, "ALL_VISUALS")])],
            files: vec![(
                "xlsx",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                b"PK",
            )],
        },
        Row {
            case: "three file groups, one per format the model admits",
            account: ACCOUNT,
            dashboard_id: "every-format-dashboard",
            job_id: "every-format-job",
            file_groups: vec![
                file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")]),
                file_group("CSV", &[(SECOND_SHEET, "ALL_VISUALS")]),
                file_group(
                    "EXCEL",
                    &[(FIRST_SHEET, "ALL_VISUALS"), (SECOND_SHEET, "ALL_VISUALS")],
                ),
            ],
            files: vec![
                ("pdf", "application/pdf", b"%PDF-"),
                ("csv", "text/csv", b"Dashboard,"),
                (
                    "xlsx",
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                    b"PK",
                ),
            ],
        },
    ]
}

#[tokio::test]
async fn a_snapshot_job_renders_every_requested_file_and_lands_it_in_the_configured_bucket() {
    for row in rendering_rows() {
        let case = row.case;
        let harness = Harness::new();
        let bucket = format!("{}-bucket", row.dashboard_id);
        let prefix = "exports";
        harness.create_bucket(case, &bucket).await;
        harness
            .create_dashboard(case, row.account, row.dashboard_id)
            .await;

        let (status, body) = harness
            .start_snapshot_job(
                row.account,
                row.dashboard_id,
                json!({
                    "SnapshotJobId": row.job_id,
                    "UserConfiguration": anonymous_user_configuration(),
                    "SnapshotConfiguration": {
                        "FileGroups": row.file_groups,
                        "DestinationConfiguration": destination(&bucket, prefix),
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the start expected 200, got {status} with {body}"
        );
        let expected_arn = format!(
            "arn:aws:quicksight:{REGION}:{}:dashboard/{}/snapshot-job/{}",
            row.account, row.dashboard_id, row.job_id
        );
        assert_eq!(
            body["Arn"],
            json!(expected_arn),
            "case {case:?}: the start must report the job's own ARN: {body}"
        );
        assert_eq!(
            body["SnapshotJobId"],
            json!(row.job_id),
            "case {case:?}: the start must report the job id it was given: {body}"
        );

        // Queued, then running, then completed — each observed by moving the job's own due
        // instants rather than by waiting for them.
        for (stage, started, completed, expected_status) in [
            ("queued", false, false, "QUEUED"),
            ("running", true, false, "RUNNING"),
            ("completed", true, true, "COMPLETED"),
        ] {
            harness.settle(case, row.account, row.dashboard_id, row.job_id, started, completed);
            let (status, body) = harness
                .describe_snapshot_job(row.account, row.dashboard_id, row.job_id)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?} at {stage:?}: the describe expected 200, got {status} with {body}"
            );
            assert_eq!(
                body["JobStatus"],
                json!(expected_status),
                "case {case:?} at {stage:?}: expected JobStatus {expected_status}, got {body}"
            );
            assert_eq!(
                body["SnapshotConfiguration"]["FileGroups"]
                    .as_array()
                    .map(Vec::len),
                Some(row.file_groups.len()),
                "case {case:?} at {stage:?}: the describe must report the file groups the start \
                 submitted: {body}"
            );
            assert_eq!(
                body["UserConfiguration"],
                json!({ "AnonymousUsers": [{ "RowLevelPermissionTagKeys": ["region"] }] }),
                "case {case:?} at {stage:?}: the describe reports the tag keys and never the \
                 values: {body}"
            );
        }

        let (status, body) = harness
            .describe_snapshot_job_result(row.account, row.dashboard_id, row.job_id)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the result expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["JobStatus"],
            json!("COMPLETED"),
            "case {case:?}: a job whose files were stored is completed: {body}"
        );
        let groups = result_file_groups(&body);
        assert_eq!(
            groups.len(),
            row.file_groups.len(),
            "case {case:?}: the result must report one file group per group the start named: \
             {body}"
        );

        // One S3 result per rendered file, in order, each addressing an object the object
        // store really holds.
        let reported: Vec<Value> = groups
            .iter()
            .flat_map(|group| {
                group["S3Results"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
            })
            .collect();
        assert_eq!(
            reported.len(),
            row.files.len(),
            "case {case:?}: the result must report one S3 result per rendered file: {body}"
        );
        for (index, (extension, media_type, magic)) in row.files.iter().enumerate() {
            let expected_key = format!(
                "{prefix}/{}/{}/{}.{extension}",
                row.dashboard_id,
                row.job_id,
                index + 1
            );
            let expected_uri = format!("s3://{bucket}/{expected_key}");
            assert_eq!(
                reported[index]["S3Uri"],
                json!(expected_uri),
                "case {case:?}: file {index} must be reported at the destination it landed in: \
                 {body}"
            );
            assert_eq!(
                reported[index]["S3DestinationConfiguration"]["BucketConfiguration"]["BucketName"],
                json!(bucket),
                "case {case:?}: file {index} must report the destination it was given: {body}"
            );
            assert_eq!(
                reported[index]["ErrorInfo"],
                Value::Null,
                "case {case:?}: file {index} landed, so it carries no error: {body}"
            );

            let (document, stored_media_type) = harness.object(case, &bucket, &expected_key).await;
            assert!(
                document.starts_with(magic),
                "case {case:?}: file {index} must be a {extension} document, got {:?}",
                &document[..document.len().min(8)]
            );
            assert_eq!(
                stored_media_type.as_deref(),
                Some(*media_type),
                "case {case:?}: file {index} must be stored as {media_type}"
            );
        }
    }
}

#[tokio::test]
async fn a_snapshot_file_is_derived_from_the_dashboard_and_the_sheets_the_request_selected() {
    let harness = Harness::new();
    let case = "a CSV of both sheets";
    let bucket = "derived-bucket";
    harness.create_bucket(case, bucket).await;
    harness.create_dashboard(case, ACCOUNT, "derived-dashboard").await;

    let (status, body) = harness
        .start_snapshot_job(
            ACCOUNT,
            "derived-dashboard",
            json!({
                "SnapshotJobId": "derived-job",
                "UserConfiguration": anonymous_user_configuration(),
                "SnapshotConfiguration": {
                    "FileGroups": [json!({
                        "Files": [{
                            "FormatType": "CSV",
                            "SheetSelections": [
                                {
                                    "SheetId": FIRST_SHEET,
                                    "SelectionScope": "SELECTED_VISUALS",
                                    "VisualIds": ["visual-7"],
                                },
                                { "SheetId": SECOND_SHEET, "SelectionScope": "ALL_VISUALS" },
                            ],
                        }],
                    })],
                    "DestinationConfiguration": destination(bucket, "csv"),
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the start expected 200, got {status} with {body}"
    );
    harness.settle(case, ACCOUNT, "derived-dashboard", "derived-job", true, true);
    let (status, body) = harness
        .describe_snapshot_job_result(ACCOUNT, "derived-dashboard", "derived-job")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the result expected 200, got {status} with {body}"
    );

    let (document, _) = harness
        .object(case, bucket, "csv/derived-dashboard/derived-job/1.csv")
        .await;
    let text = String::from_utf8(document).expect("the CSV file is text");
    // One row per sheet selection, each naming the dashboard the snapshot is of, the version
    // it was taken from, the job that took it, and the sheet, scope and visuals selected.
    for expected in [
        "Dashboard,Dashboard ID,Version,Snapshot job ID,Sheet ID,Sheet name,Selection scope,Visual IDs",
        "Snapshot fixture,derived-dashboard,1,derived-job,sheet-1,Overview,SELECTED_VISUALS,visual-7",
        "Snapshot fixture,derived-dashboard,1,derived-job,sheet-2,,ALL_VISUALS,",
    ] {
        assert!(
            text.lines().any(|line| line == expected),
            "case {case:?}: the snapshot must carry the row {expected:?}, got {text:?}"
        );
    }
}

#[tokio::test]
async fn a_result_is_refused_until_the_job_has_reached_a_terminal_state() {
    let harness = Harness::new();
    let case = "a job still running";
    let bucket = "pending-bucket";
    harness.create_bucket(case, bucket).await;
    harness.create_dashboard(case, ACCOUNT, "pending-dashboard").await;
    let (status, body) = harness
        .start_snapshot_job(
            ACCOUNT,
            "pending-dashboard",
            json!({
                "SnapshotJobId": "pending-job",
                "UserConfiguration": anonymous_user_configuration(),
                "SnapshotConfiguration": {
                    "FileGroups": [file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
                    "DestinationConfiguration": destination(bucket, "pending"),
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the start expected 200, got {status} with {body}"
    );

    for (stage, started, completed) in [("queued", false, false), ("running", true, false)] {
        harness.settle(case, ACCOUNT, "pending-dashboard", "pending-job", started, completed);
        let (status, body) = harness
            .describe_snapshot_job_result(ACCOUNT, "pending-dashboard", "pending-job")
            .await;
        assert_eq!(
            status, 400,
            "case {case:?} at {stage:?}: a job that has not finished has no result, got {status} \
             with {body}"
        );
        assert_eq!(
            error_code(&body),
            "PreconditionNotMetException",
            "case {case:?} at {stage:?}: expected the precondition refusal, got {body}"
        );
        assert_eq!(
            body["Message"],
            json!("Dashboard Snapshot Job with id pending-job has not reached a terminal state."),
            "case {case:?} at {stage:?}: the refusal must say the job is not terminal: {body}"
        );
    }

    harness.settle(case, ACCOUNT, "pending-dashboard", "pending-job", true, true);
    let (status, body) = harness
        .describe_snapshot_job_result(ACCOUNT, "pending-dashboard", "pending-job")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: once the job is terminal its result is readable, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_job_configured_with_no_destination_reports_its_files_and_no_s3_result() {
    let harness = Harness::new();
    let case = "no destination configuration at all";
    harness.create_dashboard(case, ACCOUNT, "no-destination-dashboard").await;
    let (status, body) = harness
        .start_snapshot_job(
            ACCOUNT,
            "no-destination-dashboard",
            json!({
                "SnapshotJobId": "no-destination-job",
                "UserConfiguration": anonymous_user_configuration(),
                "SnapshotConfiguration": {
                    "FileGroups": [file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the start expected 200, got {status} with {body}"
    );

    let (status, body) = harness
        .describe_snapshot_job(ACCOUNT, "no-destination-dashboard", "no-destination-job")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the describe expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["SnapshotConfiguration"]["DestinationConfiguration"]["S3Destinations"],
        json!([]),
        "case {case:?}: a job configured with no destination reports an empty destination \
         list: {body}"
    );

    harness.settle(
        case,
        ACCOUNT,
        "no-destination-dashboard",
        "no-destination-job",
        true,
        true,
    );
    let (status, body) = harness
        .describe_snapshot_job_result(ACCOUNT, "no-destination-dashboard", "no-destination-job")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the result expected 200, got {status} with {body}"
    );
    let groups = result_file_groups(&body);
    assert_eq!(
        groups.len(),
        1,
        "case {case:?}: the result reports the group the start named: {body}"
    );
    assert_eq!(
        groups[0]["Files"][0]["FormatType"],
        json!("PDF"),
        "case {case:?}: the result reports the file the start asked for: {body}"
    );
    assert_eq!(
        groups[0]["S3Results"],
        Value::Null,
        "case {case:?}: nothing was configured to land anywhere, so no S3 result is reported: \
         {body}"
    );
}

#[tokio::test]
async fn a_job_whose_destination_the_object_store_refuses_fails() {
    let harness = Harness::new();
    let case = "a destination bucket the object store does not hold";
    harness.create_dashboard(case, ACCOUNT, "absent-bucket-dashboard").await;
    let (status, body) = harness
        .start_snapshot_job(
            ACCOUNT,
            "absent-bucket-dashboard",
            json!({
                "SnapshotJobId": "absent-bucket-job",
                "UserConfiguration": anonymous_user_configuration(),
                "SnapshotConfiguration": {
                    "FileGroups": [file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
                    "DestinationConfiguration": destination("no-such-bucket", "exports"),
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the start expected 200, got {status} with {body}"
    );

    harness.settle(
        case,
        ACCOUNT,
        "absent-bucket-dashboard",
        "absent-bucket-job",
        true,
        true,
    );
    let (status, body) = harness
        .describe_snapshot_job(ACCOUNT, "absent-bucket-dashboard", "absent-bucket-job")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the describe expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["JobStatus"],
        json!("FAILED"),
        "case {case:?}: a job whose files the store would not take has failed: {body}"
    );

    let (status, body) = harness
        .describe_snapshot_job_result(ACCOUNT, "absent-bucket-dashboard", "absent-bucket-job")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the result expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["JobStatus"],
        json!("FAILED"),
        "case {case:?}: the result reports the same failure: {body}"
    );
    assert!(
        body["ErrorInfo"]["ErrorMessage"].is_string(),
        "case {case:?}: a failed job states what it ran into: {body}"
    );
    let groups = result_file_groups(&body);
    assert_eq!(
        groups[0]["S3Results"][0]["S3Uri"],
        Value::Null,
        "case {case:?}: nothing landed, so no URI is reported: {body}"
    );
    assert!(
        groups[0]["S3Results"][0]["ErrorInfo"][0]["ErrorMessage"].is_string(),
        "case {case:?}: the file that did not land says so: {body}"
    );
}

/// The one sentence a start that names no anonymous user is refused with, whatever the rest
/// of the request carries: the whole string is fixed text for this error class.
const NO_ANONYMOUS_USER_MESSAGE: &str =
    "No anonymous user objects were defined. At least one should even if it is empty";

/// The one sentence a read of a snapshot job the dashboard holds none of is refused with:
/// fixed text naming neither the job id nor its ARN.
const JOB_NOT_FOUND_MESSAGE: &str = "Requested dashboard snapshot job could not be found.";

/// One row of the refusal table: the request a start is refused for, and what it is refused
/// with.
struct Refusal {
    case: &'static str,
    dashboard_id: &'static str,
    job_id: &'static str,
    /// The `UserConfiguration` the start submits, if any.
    user_configuration: Option<Value>,
    /// The file groups the start's `SnapshotConfiguration` names.
    file_groups: Vec<Value>,
    /// Whether the fixture dashboard exists at all.
    dashboard_exists: bool,
    status: u16,
    code: &'static str,
    /// The message the refusal states, where this rule fixes it.
    message: Option<String>,
}

/// The sentence a selection of the sheet `sheet_id` is refused with. The sheet id is the one
/// the request carried; nothing else is interpolated — the dashboard the request addressed is
/// NOT part of the sentence.
fn sheet_not_found_message(sheet_id: &str) -> String {
    format!("Sheet {sheet_id} was not found in dashboard")
}

fn refusal_rows() -> Vec<Refusal> {
    vec![
        Refusal {
            case: "a dashboard the account does not hold",
            dashboard_id: "absent-dashboard",
            job_id: "absent-dashboard-job",
            user_configuration: Some(anonymous_user_configuration()),
            file_groups: vec![file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
            dashboard_exists: false,
            status: 404,
            code: "ResourceNotFoundException",
            message: None,
        },
        Refusal {
            case: "no user configuration at all",
            dashboard_id: "no-user-dashboard",
            job_id: "no-user-job",
            user_configuration: None,
            file_groups: vec![file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
            dashboard_exists: true,
            status: 400,
            code: "InvalidParameterValueException",
            message: Some(NO_ANONYMOUS_USER_MESSAGE.to_string()),
        },
        Refusal {
            case: "a user configuration naming no anonymous user",
            dashboard_id: "empty-user-dashboard",
            job_id: "empty-user-job",
            user_configuration: Some(json!({})),
            file_groups: vec![file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
            dashboard_exists: true,
            status: 400,
            code: "InvalidParameterValueException",
            message: Some(NO_ANONYMOUS_USER_MESSAGE.to_string()),
        },
        Refusal {
            case: "no user configuration, and a CSV file group of both sheets",
            dashboard_id: "no-user-csv-dashboard",
            job_id: "no-user-csv-job",
            user_configuration: None,
            file_groups: vec![file_group(
                "CSV",
                &[(FIRST_SHEET, "ALL_VISUALS"), (SECOND_SHEET, "ALL_VISUALS")],
            )],
            dashboard_exists: true,
            status: 400,
            code: "InvalidParameterValueException",
            message: Some(NO_ANONYMOUS_USER_MESSAGE.to_string()),
        },
        Refusal {
            case: "a sheet the dashboard does not present",
            dashboard_id: "unknown-sheet-dashboard",
            job_id: "unknown-sheet-job",
            user_configuration: Some(anonymous_user_configuration()),
            file_groups: vec![file_group("PDF", &[("appendix", "ALL_VISUALS")])],
            dashboard_exists: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(sheet_not_found_message("appendix")),
        },
        Refusal {
            case: "an unknown sheet id of word characters, digits and a hyphen",
            dashboard_id: "word-sheet-dashboard",
            job_id: "word-sheet-job",
            user_configuration: Some(anonymous_user_configuration()),
            // `ShortRestrictiveResourceId` admits `^[\w\-]+$` (smithy_query shape
            // SnapshotFileSheetSelection, member SheetId).
            file_groups: vec![file_group("PDF", &[("Q4_report-2", "ALL_VISUALS")])],
            dashboard_exists: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(sheet_not_found_message("Q4_report-2")),
        },
        Refusal {
            case: "an unknown sheet id of the shortest length the model admits",
            dashboard_id: "short-sheet-dashboard",
            job_id: "short-sheet-job",
            user_configuration: Some(anonymous_user_configuration()),
            // Length 1..512 on the same member: one character is the low bound.
            file_groups: vec![file_group("PDF", &[("x", "ALL_VISUALS")])],
            dashboard_exists: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(sheet_not_found_message("x")),
        },
        Refusal {
            case: "one known and one unknown sheet in the same file",
            dashboard_id: "mixed-sheet-dashboard",
            job_id: "mixed-sheet-job",
            user_configuration: Some(anonymous_user_configuration()),
            file_groups: vec![file_group(
                "PDF",
                &[(FIRST_SHEET, "ALL_VISUALS"), ("appendix", "ALL_VISUALS")],
            )],
            dashboard_exists: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(sheet_not_found_message("appendix")),
        },
        Refusal {
            case: "an unknown sheet in the second file group only",
            dashboard_id: "second-group-sheet-dashboard",
            job_id: "second-group-sheet-job",
            user_configuration: Some(anonymous_user_configuration()),
            file_groups: vec![
                file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")]),
                file_group("CSV", &[("extras", "SELECTED_VISUALS")]),
            ],
            dashboard_exists: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(sheet_not_found_message("extras")),
        },
    ]
}

#[tokio::test]
async fn a_start_outside_the_rule_is_refused_and_records_nothing() {
    for row in refusal_rows() {
        let case = row.case;
        let harness = Harness::new();
        if row.dashboard_exists {
            harness.create_dashboard(case, ACCOUNT, row.dashboard_id).await;
        }
        let mut body = json!({
            "SnapshotJobId": row.job_id,
            "SnapshotConfiguration": {
                "FileGroups": row.file_groups.clone(),
            },
        });
        if let Some(configuration) = row.user_configuration.clone() {
            body["UserConfiguration"] = configuration;
        }

        let (status, refusal) = harness
            .start_snapshot_job(ACCOUNT, row.dashboard_id, body)
            .await;
        assert_eq!(
            status, row.status,
            "case {case:?}: expected HTTP {}, got {status} with {refusal}",
            row.status
        );
        assert_eq!(
            error_code(&refusal),
            row.code,
            "case {case:?}: expected {}, got {refusal}",
            row.code
        );
        assert!(
            refusal["Message"].as_str().is_some_and(|message| !message.is_empty()),
            "case {case:?}: a refusal must carry a message: {refusal}"
        );
        if let Some(expected) = &row.message {
            assert_eq!(
                refusal["Message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected the message {expected:?}, got {refusal}"
            );
            assert!(
                !expected.contains(row.dashboard_id),
                "case {case:?}: the refusal names no dashboard, got {refusal}"
            );
        }

        // The refusal recorded nothing: the job the refused start named does not exist, and
        // a read of it states the one sentence a read of an absent job is refused with.
        let (status, missing) = harness
            .describe_snapshot_job(ACCOUNT, row.dashboard_id, row.job_id)
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused start stores no job, got {status} with {missing}"
        );
        assert_eq!(
            missing["Message"].as_str(),
            Some(JOB_NOT_FOUND_MESSAGE),
            "case {case:?}: expected the message {JOB_NOT_FOUND_MESSAGE:?}, got {missing}"
        );
    }
}

/// A read of a snapshot job no dashboard of the account holds states this one sentence,
/// whatever ids the request carried.
#[tokio::test]
async fn a_read_of_a_snapshot_job_that_does_not_exist_states_the_job_is_not_found() {
    let harness = Harness::new();
    let case = "a dashboard holding no job of that id";
    harness.create_dashboard(case, ACCOUNT, "no-job-dashboard").await;
    // The ids vary along what the rule generalises over: the job id's form and length.
    for (stage, dashboard_id, job_id) in [
        ("a job id nothing holds", "no-job-dashboard", "absent-job"),
        ("a one-character job id", "no-job-dashboard", "j"),
        ("a job id of word characters", "no-job-dashboard", "Q4_export-7"),
    ] {
        for (reader, body) in [
            ("the job", harness.describe_snapshot_job(ACCOUNT, dashboard_id, job_id).await),
            (
                "its result",
                harness.describe_snapshot_job_result(ACCOUNT, dashboard_id, job_id).await,
            ),
        ] {
            let (status, refusal) = body;
            assert_eq!(
                status, 404,
                "case {case:?} at {stage:?}: reading {reader} expected 404, got {status} with \
                 {refusal}"
            );
            assert_eq!(
                error_code(&refusal),
                "ResourceNotFoundException",
                "case {case:?} at {stage:?}: reading {reader} expected the not-found refusal, \
                 got {refusal}"
            );
            assert_eq!(
                refusal["Message"].as_str(),
                Some(JOB_NOT_FOUND_MESSAGE),
                "case {case:?} at {stage:?}: reading {reader} expected the message \
                 {JOB_NOT_FOUND_MESSAGE:?}, got {refusal}"
            );
        }
    }
}

#[tokio::test]
async fn a_job_id_is_the_running_jobs_until_the_reuse_window_has_passed() {
    let harness = Harness::new();
    let case = "a job id taken by a job of the same dashboard";
    let dashboard_id = "reuse-dashboard";
    let job_id = "reuse-job";
    harness.create_dashboard(case, ACCOUNT, dashboard_id).await;
    let start = json!({
        "SnapshotJobId": job_id,
        "UserConfiguration": anonymous_user_configuration(),
        "SnapshotConfiguration": {
            "FileGroups": [file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
        },
    });

    let (status, body) = harness
        .start_snapshot_job(ACCOUNT, dashboard_id, start.clone())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first start expected 200, got {status} with {body}"
    );

    // While the job runs, and for the whole day after it finished, the id is that job's.
    for (stage, started, completed) in [("running", true, false), ("just completed", true, true)] {
        harness.settle(case, ACCOUNT, dashboard_id, job_id, started, completed);
        let (status, refusal) = harness
            .start_snapshot_job(ACCOUNT, dashboard_id, start.clone())
            .await;
        assert_eq!(
            status, 409,
            "case {case:?} at {stage:?}: expected the conflict, got {status} with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ResourceExistsException",
            "case {case:?} at {stage:?}: expected the exists refusal, got {refusal}"
        );
        assert_eq!(
            refusal["Message"],
            json!("Snapshot Job already exist"),
            "case {case:?} at {stage:?}: the conflict is stated as the service states it: \
             {refusal}"
        );
    }

    // A day after it completed the id is free again, and the second start takes it.
    {
        let state = qs_state::service_state(&*harness.engine).expect("the QuickSight store");
        let mut store = state.lock();
        let record = store
            .dashboard_snapshot_jobs
            .get_mut(&(
                ACCOUNT.to_string(),
                dashboard_id.to_string(),
                job_id.to_string(),
            ))
            .unwrap_or_else(|| panic!("case {case:?}: the started job is not stored"));
        record.completes_at = SystemTime::now()
            - qs_state::DASHBOARD_SNAPSHOT_JOB_ID_REUSE_SPAN
            - Duration::from_secs(1);
    }
    let (status, body) = harness
        .start_snapshot_job(ACCOUNT, dashboard_id, start)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: past the reuse window the id is free, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_snapshot_job_is_identified_by_the_account_the_dashboard_and_the_job_id() {
    let harness = Harness::new();
    let case = "one job id under two dashboards and two accounts";
    let job_id = "shared-job";
    let start = json!({
        "SnapshotJobId": job_id,
        "UserConfiguration": anonymous_user_configuration(),
        "SnapshotConfiguration": {
            "FileGroups": [file_group("PDF", &[(FIRST_SHEET, "ALL_VISUALS")])],
        },
    });

    for (account, dashboard_id) in [
        (ACCOUNT, "first-dashboard"),
        (ACCOUNT, "second-dashboard"),
        (OTHER_ACCOUNT, "first-dashboard"),
    ] {
        harness.create_dashboard(case, account, dashboard_id).await;
        let (status, body) = harness
            .start_snapshot_job(account, dashboard_id, start.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {account}/{dashboard_id} holds its own job id, got {status} with \
             {body}"
        );
        assert_eq!(
            body["Arn"],
            json!(format!(
                "arn:aws:quicksight:{REGION}:{account}:dashboard/{dashboard_id}/snapshot-job/{job_id}"
            )),
            "case {case:?}: the ARN names the dashboard and the account that own the job: {body}"
        );
    }

    // And each of them is read back on its own key, while a dashboard that started none has
    // nothing under that id.
    for (account, dashboard_id, expected) in [
        (ACCOUNT, "first-dashboard", 200u16),
        (ACCOUNT, "second-dashboard", 200),
        (OTHER_ACCOUNT, "first-dashboard", 200),
        (OTHER_ACCOUNT, "second-dashboard", 404),
    ] {
        let (status, body) = harness
            .describe_snapshot_job(account, dashboard_id, job_id)
            .await;
        assert_eq!(
            status, expected,
            "case {case:?}: {account}/{dashboard_id} expected HTTP {expected}, got {status} with \
             {body}"
        );
    }
}
