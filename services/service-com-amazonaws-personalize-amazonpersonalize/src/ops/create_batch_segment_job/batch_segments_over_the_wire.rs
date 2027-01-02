// SPDX-License-Identifier: CC0-1.0

//! What `CreateBatchSegmentJob` ADMITS, and what a submission it refuses leaves behind.
//!
//! RULE: a submission this service cannot judge valid is refused with the class the model
//! declares for it and persists nothing, and a job whose own work could not be carried out is
//! recorded `CREATE FAILED` carrying the reason rather than reported as a success. What a
//! job that DID its work computes — the audience its model holds for each record it read — is
//! the companion rule, pinned over the wire end to end in
//! `tests/all/inference_pipeline/batch_segment_jobs.rs` and over the model itself in
//! `crate::state::batch_segments`.
//!
//! The suite seeds the dataset group and the records an import loaded into it DIRECTLY, then
//! drives the solution, the solution version, every Amazon S3 call and every batch segment
//! call through the production router, so what is asserted is what a signing AWS client
//! would see.
//!
//! The table spans what the rule generalises over: which member of a submission is at fault
//! and which class that member's fault belongs to — a reference that resolves to nothing, a
//! count outside the range the service computes, a path outside the storage it reads and
//! writes, a model that makes no segments, and a name already taken.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::batch_segments::MAX_SEGMENT_USERS;
use crate::state::{service_state, DatasetGroupRecord, DatasetRecord, STATUS_ACTIVE};

/// The region every seeded resource and every request's credential scope names.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The bucket the job's records are read from and its segments written to.
const BUCKET: &str = "personalize-segments";

/// The recipe that "creates segments of users based on their affinity for the items you
/// specify" (`crate::state::pipeline::RECIPES`) — the kind of model a batch segment job
/// reads.
const SEGMENTATION_RECIPE: &str = "arn:aws:personalize:::recipe/aws-item-affinity";

/// A recipe whose model predicts items for a user instead, so it generates no segments.
const PERSONALIZATION_RECIPE: &str = "arn:aws:personalize:::recipe/aws-user-personalization";

/// The dataset group every case's pipeline is fitted to.
const GROUP: &str = "audience";

/// The interactions the seeded Interactions dataset holds: `user-a` read `item-1` twice,
/// `user-c` read it once, and `user-b` read `item-2`. So the audience of `item-1` is
/// `user-a` then `user-c`, and the audience of `item-2` is `user-b` alone.
const SEEDED_INTERACTIONS: &[(&str, &str)] = &[
    ("user-a", "item-1"),
    ("user-a", "item-1"),
    ("user-c", "item-1"),
    ("user-b", "item-2"),
];

/// The items the seeded Items dataset describes, and the genre each carries — what an
/// `itemAttributes` record selects by.
const SEEDED_ITEMS: &[(&str, &str)] = &[("item-1", "Adventure"), ("item-2", "Drama")];

/// How long a case waits for a resource to reach a terminal status before calling it stuck.
/// Far above the emulator's own create span, so a loaded machine does not fail the suite.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(30);

/// The one status an `awsJson1_1` service puts on a client error, whatever `@httpError` the
/// error shape declares (the rule `tests/all/client_error_status.rs` states for this
/// service).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The whole sentence Amazon Personalize refuses a `numResults` outside the range it
/// computes segments over with, written out here rather than read from the handler's own
/// helper so a test asserting the emulator's own string cannot pass itself.
const NUM_RESULTS_SENTENCE: &str = "NumResults cannot be greater than 5000000 or negative";

/// The instant the seeded records were created at.
fn seeded_at() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// One emulator: this control plane beside Amazon S3 on ONE shared engine, with the dataset
/// group and the records an import loaded into it already seeded.
fn seeded_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are verified by the emulator, never by a service; this suite is about
    // behaviour, so it signs with a fixed scope and verifies nothing.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(::service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));

    {
        let state = service_state(&*engine).expect("the shared engine holds this state");
        let mut state = state.lock();
        let created_at = seeded_at();
        let group_arn = crate::state::dataset_group_arn(REGION, GROUP);
        state.dataset_groups.insert(
            group_arn.clone(),
            DatasetGroupRecord {
                name: GROUP.to_string(),
                dataset_group_arn: group_arn.clone(),
                region: REGION.to_string(),
                role_arn: None,
                kms_key_arn: None,
                domain: None,
                creation_date_time: created_at,
                last_updated_date_time: created_at,
                active_at: created_at,
                tags: Vec::new(),
            },
        );
        let interactions: Vec<BTreeMap<String, String>> = SEEDED_INTERACTIONS
            .iter()
            .map(|(user_id, item_id)| {
                BTreeMap::from([
                    ("user_id".to_string(), (*user_id).to_string()),
                    ("item_id".to_string(), (*item_id).to_string()),
                    ("timestamp".to_string(), "1700000000".to_string()),
                ])
            })
            .collect();
        seed_dataset(&mut state, &group_arn, "Interactions", interactions);
        let items: Vec<BTreeMap<String, String>> = SEEDED_ITEMS
            .iter()
            .map(|(item_id, genres)| {
                BTreeMap::from([
                    ("item_id".to_string(), (*item_id).to_string()),
                    ("GENRES".to_string(), (*genres).to_string()),
                ])
            })
            .collect();
        seed_dataset(&mut state, &group_arn, "Items", items);
    }

    router
}

/// One seeded dataset of the group, holding the rows an import job read into it, and the
/// completed job that read them — which is what makes the group one a solution may be
/// fitted to ([`crate::state::holds_records`]).
fn seed_dataset(
    state: &mut crate::state::ComAmazonawsPersonalizeAmazonpersonalizeState,
    group_arn: &str,
    dataset_type: &str,
    imported: Vec<BTreeMap<String, String>>,
) {
    let created_at = seeded_at();
    let dataset_arn = crate::state::dataset_arn(REGION, GROUP, dataset_type);
    let rows = imported.len();
    state.datasets.insert(
        dataset_arn.clone(),
        DatasetRecord {
            name: format!("{GROUP}-{dataset_type}"),
            dataset_arn: dataset_arn.clone(),
            dataset_group_arn: group_arn.to_string(),
            dataset_type: dataset_type.to_uppercase(),
            schema_arn: crate::state::schema_arn(REGION, &format!("{GROUP}-{dataset_type}")),
            tracking_id: None,
            creation_date_time: created_at,
            last_updated_date_time: created_at,
            active_at: created_at,
            tags: Vec::new(),
            imported,
            latest_update: None,
        },
    );
    let job_name = format!("{GROUP}-{dataset_type}-import");
    let job_arn = crate::state::pipeline::dataset_import_job_arn(REGION, &job_name);
    state.dataset_import_jobs.insert(
        job_arn.clone(),
        crate::state::pipeline::DatasetImportJobRecord {
            job_name,
            dataset_import_job_arn: job_arn,
            dataset_arn,
            data_location: Some(format!("s3://{BUCKET}/seeded/{dataset_type}.csv")),
            role_arn: None,
            import_mode: crate::state::pipeline::DEFAULT_IMPORT_MODE.to_string(),
            publish_attribution_metrics_to_s3: false,
            imported_rows: rows,
            creation_date_time: created_at,
            last_updated_date_time: created_at,
            active_at: created_at,
            failure_reason: None,
            tags: Vec::new(),
        },
    );
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name` — the routing
/// signal the router reads first.
fn sigv4(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0"
    )
}

/// One control-plane call (`AmazonPersonalize.<Operation>` on `POST /`).
async fn control(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let host = format!("personalize.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
        .header("authorization", sigv4("personalize"))
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A control-plane call that must succeed.
async fn control_ok(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let (status, parsed) = control(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {parsed}"
    );
    parsed
}

/// One path-style request to the emulator's S3 front door.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, bytes::Bytes) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", sigv4("s3"))
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, response.into_body())
}

/// The error code of a refusal body, with any namespace stripped.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` member of a refusal body.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Create the bucket the records are read from and the segments written to.
async fn create_bucket(router: &MultiServiceRouter) {
    let (created, _) = s3(router, "PUT", &format!("/{BUCKET}"), &[]).await;
    assert!(
        created == 200 || created == 409,
        "CreateBucket {BUCKET}: expected 200 or 409, got {created}"
    );
}

/// Upload one object.
async fn upload(router: &MultiServiceRouter, key: &str, body: &str) {
    let (put, _) = s3(router, "PUT", &format!("/{BUCKET}/{key}"), body.as_bytes()).await;
    assert_eq!(put, 200, "PutObject {key}: expected 200, got {put}");
}

/// Train a solution version of `recipe` on the seeded group, and return its ARN.
async fn trained_version(router: &MultiServiceRouter, case: &str, suffix: &str, recipe: &str) -> String {
    let solution = control_ok(
        router,
        "CreateSolution",
        json!({
            "name": format!("solution-{suffix}"),
            "datasetGroupArn": crate::state::dataset_group_arn(REGION, GROUP),
            "recipeArn": recipe,
        }),
        case,
    )
    .await["solutionArn"]
        .as_str()
        .expect("a solutionArn")
        .to_string();
    let version = control_ok(
        router,
        "CreateSolutionVersion",
        json!({"solutionArn": solution}),
        case,
    )
    .await["solutionVersionArn"]
        .as_str()
        .expect("a solutionVersionArn")
        .to_string();
    let described = control_ok(
        router,
        "DescribeSolutionVersion",
        json!({"solutionVersionArn": version}),
        case,
    )
    .await["solutionVersion"]
        .clone();
    assert_eq!(
        described["status"].as_str(),
        Some(STATUS_ACTIVE),
        "case {case:?}: expected the solution version to train, got {described}"
    );
    version
}

/// The request body of one batch segment job submission.
fn submission(job_name: &str, version: &str, input_key: &str, num_results: Option<i64>) -> Value {
    let mut body = json!({
        "jobName": job_name,
        "solutionVersionArn": version,
        "jobInput": {"s3DataSource": {"path": format!("s3://{BUCKET}/{input_key}")}},
        "jobOutput": {"s3DataDestination": {"path": format!("s3://{BUCKET}/segments/")}},
        "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/PersonalizeBatch"),
    });
    if let Some(num_results) = num_results {
        body["numResults"] = json!(num_results);
    }
    body
}

/// Poll `DescribeBatchSegmentJob` until the job leaves the transient statuses, and return it.
async fn await_terminal(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let deadline = std::time::Instant::now() + TERMINAL_DEADLINE;
    loop {
        let job = control_ok(
            router,
            "DescribeBatchSegmentJob",
            json!({"batchSegmentJobArn": arn}),
            case,
        )
        .await["batchSegmentJob"]
            .clone();
        let reported = job["status"].as_str().unwrap_or_default().to_string();
        if !reported.is_empty() && !crate::state::is_creating(&reported) {
            return job;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the batch segment job never left {reported:?}"
        );
        ::tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// One accepted submission is persisted under the ARN minted from its own name, and
/// `DescribeBatchSegmentJob` reports every member the submission carried.
#[tokio::test]
async fn an_accepted_submission_is_reported_by_the_describe_that_reads_it_back() {
    let case = "a submission naming every member this service keeps";
    let router = seeded_router();
    create_bucket(&router).await;
    let input_key = "input/accepted.json";
    upload(&router, input_key, "{\"itemId\": \"item-1\"}\n").await;
    let version = trained_version(&router, case, "accepted", SEGMENTATION_RECIPE).await;

    let job_name = "job-accepted";
    let created = control_ok(
        &router,
        "CreateBatchSegmentJob",
        submission(job_name, &version, input_key, Some(10)),
        case,
    )
    .await;
    let arn = created["batchSegmentJobArn"]
        .as_str()
        .expect("a batchSegmentJobArn")
        .to_string();
    assert_eq!(
        arn,
        crate::state::batch_segments::batch_segment_job_arn(REGION, job_name),
        "case {case:?}: expected the ARN minted from the job's own name, got {arn:?}"
    );

    let job = await_terminal(&router, case, &arn).await;
    assert_eq!(
        job["status"].as_str(),
        Some(STATUS_ACTIVE),
        "case {case:?}: expected the job to report its terminal status, got {job}"
    );
    assert_eq!(
        job["jobName"].as_str(),
        Some(job_name),
        "case {case:?}: expected the job's own name, got {job}"
    );
    assert_eq!(
        job["solutionVersionArn"].as_str(),
        Some(version.as_str()),
        "case {case:?}: expected the solution version the job read, got {job}"
    );
    assert_eq!(
        job["numResults"].as_i64(),
        Some(10),
        "case {case:?}: expected the cap the submission asked for, got {job}"
    );
    assert_eq!(
        job["roleArn"].as_str(),
        Some(format!("arn:aws:iam::{ACCOUNT}:role/PersonalizeBatch").as_str()),
        "case {case:?}: expected the role the submission named, got {job}"
    );
    assert_eq!(
        job["jobInput"]["s3DataSource"]["path"].as_str(),
        Some(format!("s3://{BUCKET}/{input_key}").as_str()),
        "case {case:?}: expected the input path the submission named, got {job}"
    );
    assert_eq!(
        job["jobOutput"]["s3DataDestination"]["path"].as_str(),
        Some(format!("s3://{BUCKET}/segments/").as_str()),
        "case {case:?}: expected the output path the submission named, got {job}"
    );
    assert!(
        job["failureReason"].is_null(),
        "case {case:?}: expected no failure on a job that did its work, got {job}"
    );
    assert!(
        job["creationDateTime"].as_f64().is_some(),
        "case {case:?}: expected the instant the job was created, got {job}"
    );
}

/// A job whose own work could not be carried out is recorded `CREATE FAILED` carrying the
/// reason — never as a success, and the destination holds no segment file for it.
#[tokio::test]
async fn a_job_whose_records_could_not_be_read_fails_carrying_the_reason() {
    let case = "an input path nothing was uploaded to";
    let router = seeded_router();
    create_bucket(&router).await;
    let version = trained_version(&router, case, "failed", SEGMENTATION_RECIPE).await;
    let input_key = "input/absent.json";

    let created = control_ok(
        &router,
        "CreateBatchSegmentJob",
        submission("job-failed", &version, input_key, Some(10)),
        case,
    )
    .await;
    let arn = created["batchSegmentJobArn"]
        .as_str()
        .expect("a batchSegmentJobArn")
        .to_string();
    let job = await_terminal(&router, case, &arn).await;
    assert_eq!(
        job["status"].as_str(),
        Some("CREATE FAILED"),
        "case {case:?}: expected the job to report its work failed, got {job}"
    );
    let reported = job["failureReason"].as_str().unwrap_or_default().to_string();
    assert!(
        reported.contains(input_key),
        "case {case:?}: expected the reason to name the data it could not read, got {job}"
    );
    let (status, _) = s3(
        &router,
        "GET",
        &format!("/{BUCKET}/segments/absent.json.out"),
        &[],
    )
    .await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected no segment file for a job that produced none, got {status}"
    );
}

/// One row of the refusal table: the submission it sends, and the error class and message it
/// must earn.
struct RefusalCase {
    label: &'static str,
    body: Value,
    expected_code: &'static str,
    expected_message: String,
}

/// Every submission this service cannot judge valid is refused with the class the model
/// declares for it, and persists nothing.
#[tokio::test]
async fn a_submission_this_service_cannot_judge_valid_is_refused_and_persists_nothing() {
    let router = seeded_router();
    create_bucket(&router).await;
    let input_key = "input/refusals.json";
    upload(&router, input_key, "{\"itemId\": \"item-1\"}\n").await;
    let version = trained_version(&router, "refusals", "refusals", SEGMENTATION_RECIPE).await;
    let personalizing =
        trained_version(&router, "refusals", "ranking", PERSONALIZATION_RECIPE).await;
    // One accepted job, so the name-already-taken row has a name to collide with.
    control_ok(
        &router,
        "CreateBatchSegmentJob",
        submission("job-taken", &version, input_key, Some(10)),
        "refusals",
    )
    .await;

    let absent_version = crate::state::pipeline::solution_version_arn(REGION, "absent", "00000001");
    let absent_filter = crate::state::pipeline::filter_arn(REGION, "absent");
    let cases = [
        RefusalCase {
            label: "a solution version nothing created",
            body: submission("job-absent-version", &absent_version, input_key, Some(10)),
            expected_code: "ResourceNotFoundException",
            expected_message: crate::state::resource_not_found_message(
                crate::state::MissingResource::Solution,
                &absent_version,
            ),
        },
        RefusalCase {
            label: "a filter nothing created",
            body: {
                let mut body = submission("job-absent-filter", &version, input_key, Some(10));
                body["filterArn"] = json!(absent_filter);
                body
            },
            expected_code: "ResourceNotFoundException",
            expected_message: crate::state::resource_not_found_message(
                crate::state::MissingResource::Filter,
                &absent_filter,
            ),
        },
        RefusalCase {
            label: "one user past the segment ceiling",
            body: submission(
                "job-over-cap",
                &version,
                input_key,
                Some(MAX_SEGMENT_USERS as i64 + 1),
            ),
            expected_code: "InvalidInputException",
            expected_message: NUM_RESULTS_SENTENCE.to_string(),
        },
        RefusalCase {
            label: "a negative user count",
            body: submission("job-negative-cap", &version, input_key, Some(-1)),
            expected_code: "InvalidInputException",
            expected_message: NUM_RESULTS_SENTENCE.to_string(),
        },
        RefusalCase {
            label: "an input path outside Amazon S3",
            body: {
                let mut body = submission("job-input-scheme", &version, input_key, Some(10));
                body["jobInput"]["s3DataSource"]["path"] = json!("https://example.test/records");
                body
            },
            expected_code: "InvalidInputException",
            expected_message: crate::state::batch_segments::path_outside_s3_message(
                "jobInput.s3DataSource",
                "https://example.test/records",
            ),
        },
        RefusalCase {
            label: "an output path outside Amazon S3",
            body: {
                let mut body = submission("job-output-scheme", &version, input_key, Some(10));
                body["jobOutput"]["s3DataDestination"]["path"] =
                    json!("https://example.test/segments");
                body
            },
            expected_code: "InvalidInputException",
            expected_message: crate::state::batch_segments::path_outside_s3_message(
                "jobOutput.s3DataDestination",
                "https://example.test/segments",
            ),
        },
        RefusalCase {
            label: "a solution version whose recipe generates no segments",
            body: submission("job-wrong-recipe", &personalizing, input_key, Some(10)),
            expected_code: "InvalidInputException",
            expected_message: crate::state::batch_segments::unsupported_recipe_message(
                PERSONALIZATION_RECIPE,
            ),
        },
        RefusalCase {
            label: "a job name already taken",
            body: submission("job-taken", &version, input_key, Some(10)),
            expected_code: "ResourceAlreadyExistsException",
            expected_message: crate::state::pipeline::already_exists_message(
                "batch segment job",
                "job-taken",
            ),
        },
    ];

    for case in cases {
        let label = case.label;
        let (status, body) = control(&router, "CreateBatchSegmentJob", case.body.clone()).await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {label:?}: expected the refusal status, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            case.expected_code,
            "case {label:?}: expected {} , got {body}",
            case.expected_code
        );
        assert_eq!(
            error_message(&body),
            case.expected_message,
            "case {label:?}: expected {:?}, got {:?}",
            case.expected_message,
            error_message(&body)
        );
        // Nothing of a refused submission is recorded: the only job this store holds is the
        // one that was accepted above.
        let name = case.body["jobName"].as_str().unwrap_or_default();
        if name != "job-taken" {
            let arn = crate::state::batch_segments::batch_segment_job_arn(REGION, name);
            let (described, job) = control(
                &router,
                "DescribeBatchSegmentJob",
                json!({"batchSegmentJobArn": arn}),
            )
            .await;
            assert_eq!(
                described, CLIENT_ERROR_STATUS,
                "case {label:?}: expected a refused submission to persist nothing, got \
                 {described} {job}"
            );
        }
    }
}

/// An ARN this store holds no batch segment job for is refused by the describe, in the
/// sentence every lookup of that kind words the class with.
#[tokio::test]
async fn a_describe_of_an_unknown_job_is_refused() {
    let router = seeded_router();
    let arn = crate::state::batch_segments::batch_segment_job_arn(REGION, "never-created");
    let (status, body) = control(
        &router,
        "DescribeBatchSegmentJob",
        json!({"batchSegmentJobArn": arn.clone()}),
    )
    .await;
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "expected the refusal status, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "expected the not-found class, got {body}"
    );
    assert_eq!(
        error_message(&body),
        crate::state::resource_not_found_message(
            crate::state::MissingResource::BatchSegmentJob,
            &arn
        ),
        "expected the sentence a lookup of that kind words, got {body}"
    );
}
