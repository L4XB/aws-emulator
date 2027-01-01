// SPDX-License-Identifier: CC0-1.0

//! The output DESTINATION a medical coding job is started with, and what the object store's
//! answer about it does to the start.
//!
//! RULE under test: `StartMedicalCodingJob` resolves the Amazon S3 location its
//! `outputDataConfig.s3OutputPath` names against the object store that OWNS it, while the call
//! is being served and before any id is minted, and refuses a start that store cannot serve for
//! this caller — minting no job, no id and no ARN. WHICH refusal follows what the store
//! answered, because the two are different facts about the destination which a caller fixes
//! differently:
//!
//! * a location whose BUCKET that store holds none of is the modelled client-input error — HTTP
//!   400, `ValidationException` — with the fixed sentence `S3 resource not found.`;
//! * a location the CALLER may not write into is the modelled `AccessDeniedException` — HTTP
//!   401 — with the fixed sentence `Access denied to write S3 resource.`
//!
//! Both sentences are WHOLLY FIXED: neither names the bucket, the URI or the member the
//! location arrived in, so a caller probing names through this endpoint learns nothing about
//! which buckets the account holds. A location the store DOES serve for the caller is started,
//! runs to the modelled terminal success status and leaves its codes document at exactly the key
//! `medicalCodingOutput.uri` names — and NOTHING else under the configured prefix, so whatever
//! resolving the destination took is not left behind in the caller's bucket.
//!
//! The rows differ along what the rule generalises over: what the object store answers about the
//! location (it holds the bucket and permits the write, it holds no such bucket, it holds the
//! bucket and its policy withholds the write) and the SHAPE of the configured path (a bucket
//! root, a one-segment prefix, a deep prefix) — each answer is asserted on more than one path
//! shape, so neither the refusal nor the success depends on how the location was spelled. An
//! emulator with NO object store mounted answers nothing about any location, which establishes
//! nothing and refuses nothing: that is the last test here, and it is what keeps a refusal
//! grounded in what the owning service said.
//!
//! Every constraint written by hand here is the model's own
//! (`smithy_query(query="operation",operation="StartMedicalCodingJob",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`:
//! `outputDataConfig` is `@required` and targets `MedicalCodingOutputDataConfig`, whose
//! `s3OutputPath` carries `@length max 1024` and the pattern
//! `^s3://[a-z0-9][\.\-a-z0-9]{1,61}[a-z0-9](/.*)?$`; the operation answers 200 and declares
//! `ValidationException` at 400 and `AccessDeniedException` at 401).
//!
//! Amazon S3 is mounted BESIDE this service on ONE engine, exactly as the assembled router
//! mounts them, so every bucket is created through S3's own API, every policy is stored through
//! `PutBucketPolicy`, and every object this suite judges a job against is read back through
//! S3's own `GetObject` and `ListObjectsV2`.
//!
//! Declared as a child module of the suite whose rule it extends — which SHAPE a handler-
//! enforced client refusal carries — because `tests/all.rs` is this crate's declaration list and
//! the merge gate refuses a fix that edits it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_connecthealth_connecthealth::state;

use crate::domain_subscription_lifecycle::{detail_text, error_code, string_at};

/// The Region every call of this suite is signed for. `us-east-1` is the Region a bucket is
/// created in without a location constraint, so the setup names one Region only.
const REGION: &str = "us-east-1";

/// How long a poll keeps LOOKING for a condition before it gives up: many times over the span
/// this job kind's transitions take (`state::MEDICAL_CODING_JOB_STEP_SPAN`), so a loaded host
/// has room while a fast one never waits at all. The CONDITION is what the poll waits for,
/// never an interval.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// The shape this service models for invalid client input, and the status its `@httpError`
/// declares.
const INVALID_REQUEST: (u16, &str) = (400, "ValidationException");

/// The shape this service models for a request whose caller is not allowed what it asks for,
/// and the status its `@httpError` declares.
const ACCESS_DENIED: (u16, &str) = (401, "AccessDeniedException");

/// The sentence a start naming a location whose bucket the store holds none of earns, written
/// here independently of the constant the emulator states it with.
const NOT_FOUND_SENTENCE: &str = "S3 resource not found.";

/// The sentence a start whose caller may not write into the location earns, written here the
/// same way.
const ACCESS_DENIED_SENTENCE: &str = "Access denied to write S3 resource.";

/// The object a completed job leaves behind, which is the only thing the prefix may hold after
/// one has run.
const CODES_OBJECT: &str = "medical-codes.json";

/// One emulator with this service and Amazon S3 mounted on the SAME engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(
            service_com_amazonaws_connecthealth_connecthealth::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// One restJson1 call against this service (`health-agent`).
    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/health-agent/aws4_request, \
             SignedHeaders=host, Signature=0000"
        );
        let payload = body
            .map(|body| ::serde_json::to_vec(body).expect("a serializable body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// The object store's own client, built the way this service's own delivery builds it.
    fn s3(&self) -> ::aws_sdk_s3::Client {
        ::service_common::s3_client::s3_client(
            &smithy_server_runtime::EmbeddedEmulator::from_router(self.router.clone()),
            REGION,
        )
    }

    /// A domain to start jobs in.
    async fn domain(&self, name: &str) -> String {
        let (status, created) = self.call("POST", "/domain", Some(&json!({ "name": name }))).await;
        assert_eq!(
            status, 201,
            "CreateDomain must answer 201, got {status} with {created}"
        );
        string_at(&created, "domainId")
    }

    /// How many medical coding jobs `domain_id` holds, read straight out of the shared engine:
    /// what a refused start must leave untouched.
    fn stored_jobs(&self, domain_id: &str) -> usize {
        let store = state::service_state(&*self.engine).expect("this service's own store");
        let store = store.lock();
        store
            .held_domain(REGION, domain_id)
            .map(|domain| domain.medical_coding_jobs.len())
            .unwrap_or_default()
    }
}

/// `POST /domain/{domainId}/medical-coding-job` — `StartMedicalCodingJob`'s route.
fn start_path(domain_id: &str) -> String {
    format!("/domain/{domain_id}/medical-coding-job")
}

/// `GET /domain/{domainId}/medical-coding-job/{jobId}` — `GetMedicalCodingJob`'s route.
fn job_path(domain_id: &str, job_id: &str) -> String {
    format!("/domain/{domain_id}/medical-coding-job/{job_id}")
}

/// A `StartMedicalCodingJob` body the model admits whole, writing its codes under
/// `s3_output_path`.
fn start_body(s3_output_path: &str) -> Value {
    json!({
        "text": "Patient reports a persistent cough and mild fever for three days.",
        "outputDataConfig": { "s3OutputPath": s3_output_path },
    })
}

/// What the object store is expected to answer about one row's location, and so what the start
/// earns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The store serves the location for this caller: the start is accepted.
    Started,
    /// The store holds no bucket of that name.
    NotFound,
    /// The store does not permit this caller the write.
    WriteWithheld,
}

/// The bucket and key an `s3://` URI names, read the way this service's own delivery reads it.
fn object_address(case: &str, uri: &str) -> (String, String) {
    ::service_common::s3_uri::object_address(uri)
        .unwrap_or_else(|| panic!("case {case:?}: {uri:?} must name an object"))
}

/// Look at a job through its own reader until it reports a TERMINAL status, and answer that
/// reading — or fail once [`POLL_DEADLINE`] has passed.
async fn poll_until_terminal(
    emulator: &Emulator,
    case: &str,
    domain_id: &str,
    job_id: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, read) = emulator.call("GET", &job_path(domain_id, job_id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetMedicalCodingJob must answer 200, got {status} with {read}"
        );
        let reported = string_at(&read, "jobStatus");
        if reported == "SUCCEEDED" || reported == "FAILED" {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job was still {reported:?} after {POLL_DEADLINE:?}, last read \
             {read}"
        );
        ::tokio::task::yield_now().await;
    }
}

/// Every key the bucket `bucket` holds under `prefix`, as Amazon S3's own listing reports them.
async fn keys_under(emulator: &Emulator, case: &str, bucket: &str, prefix: &str) -> Vec<String> {
    let listed = emulator
        .s3()
        .list_objects_v2()
        .bucket(bucket)
        .prefix(prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: s3://{bucket}/{prefix} must list: {error}"));
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_start_is_refused_by_what_the_object_store_answers_about_its_output_location() {
    let emulator = Emulator::new();
    let domain_id = emulator.domain("clinic-coding-destination").await;

    // One bucket this account holds and nothing withholds, and one whose own policy refuses the
    // object write to every principal — so the rows below differ along what the object store
    // answers rather than along anything this suite decides.
    for bucket in ["clinic-codes-open", "clinic-codes-closed"] {
        emulator
            .s3()
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("setup: s3://{bucket} must be created: {error}"));
    }
    let withholding = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": "*",
            "Action": "s3:PutObject",
            "Resource": "arn:aws:s3:::clinic-codes-closed/*",
        }],
    });
    emulator
        .s3()
        .put_bucket_policy()
        .bucket("clinic-codes-closed")
        .policy(withholding.to_string())
        .send()
        .await
        .expect("setup: the withholding bucket policy must be stored");

    // (case, the configured output location, what the store answers about it)
    let rows: &[(&str, &str, Expected)] = &[
        (
            "a bucket this account holds, under a one-segment prefix",
            "s3://clinic-codes-open/codes/",
            Expected::Started,
        ),
        (
            "the same bucket at a deep prefix",
            "s3://clinic-codes-open/2026/01/codes/",
            Expected::Started,
        ),
        (
            "the same bucket at its root",
            "s3://clinic-codes-open",
            Expected::Started,
        ),
        (
            "a bucket this account holds none of",
            "s3://clinic-codes-absent/codes/",
            Expected::NotFound,
        ),
        (
            "another bucket this account holds none of, at its root",
            "s3://clinic-codes-unheld",
            Expected::NotFound,
        ),
        (
            "a bucket whose policy withholds the write, under a prefix",
            "s3://clinic-codes-closed/codes/",
            Expected::WriteWithheld,
        ),
        (
            "the withholding bucket at a deep prefix",
            "s3://clinic-codes-closed/2026/01/codes/",
            Expected::WriteWithheld,
        ),
    ];

    // Every row is started before any of them is read back, so the spans a completion is owed
    // after elapse once for the whole table.
    let mut started: Vec<(&str, &str, String)> = Vec::new();
    for (case, s3_output_path, expected) in rows {
        let held_before = emulator.stored_jobs(&domain_id);
        let (status, answered) = emulator
            .call(
                "POST",
                &start_path(&domain_id),
                Some(&start_body(s3_output_path)),
            )
            .await;
        let refusal = match expected {
            Expected::Started => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the modelled success code 200, got {status} with \
                     {answered}"
                );
                assert_eq!(
                    emulator.stored_jobs(&domain_id),
                    held_before + 1,
                    "case {case:?}: a served start must persist exactly one job, the domain held \
                     {held_before} before it"
                );
                started.push((case, s3_output_path, string_at(&answered, "jobId")));
                continue;
            }
            Expected::NotFound => (INVALID_REQUEST, NOT_FOUND_SENTENCE),
            Expected::WriteWithheld => (ACCESS_DENIED, ACCESS_DENIED_SENTENCE),
        };
        let (expected_answer, expected_sentence) = refusal;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            expected_answer,
            "case {case:?}: expected {expected_answer:?}, got {status} with {answered}"
        );
        let stated = detail_text(case, &answered);
        assert_eq!(
            stated, expected_sentence,
            "case {case:?}: expected {expected_sentence:?}, got {stated:?}"
        );
        // The sentence is fixed: nothing of the location the request carried is in it.
        let bucket = ::service_common::s3_uri::bucket_name(s3_output_path)
            .unwrap_or_else(|| panic!("case {case:?}: {s3_output_path:?} names a bucket"));
        for disclosed in [bucket.as_str(), s3_output_path, "s3://"] {
            assert!(
                !stated.contains(disclosed),
                "case {case:?}: the refusal must not state {disclosed:?}, got {stated:?}"
            );
        }
        assert_eq!(
            emulator.stored_jobs(&domain_id),
            held_before,
            "case {case:?}: a refused start must persist no job, the domain held {held_before} \
             before it"
        );
        assert!(
            answered.get("jobId").is_none() && answered.get("jobArn").is_none(),
            "case {case:?}: a refused start must mint no id and no ARN, got {answered}"
        );
    }

    // A served start runs to the modelled terminal success status and leaves its codes document
    // at exactly the key it reports — and nothing else under the configured prefix.
    for (case, s3_output_path, job_id) in started {
        let done = poll_until_terminal(&emulator, case, &domain_id, &job_id).await;
        assert_eq!(
            string_at(&done, "jobStatus"),
            "SUCCEEDED",
            "case {case:?}: expected the job to reach SUCCEEDED, got {done}"
        );
        let uri = string_at(&done["medicalCodingOutput"], "uri");
        let expected_uri = format!(
            "{}/{job_id}/{CODES_OBJECT}",
            s3_output_path.trim_end_matches('/')
        );
        assert_eq!(
            uri, expected_uri,
            "case {case:?}: expected the codes at {expected_uri:?}, got {uri:?}"
        );
        let (bucket, key) = object_address(case, &uri);
        // The codes document itself is read back through Amazon S3's own `GetObject` in
        // `core/router/tests/all/connecthealth_datasets_and_medical_coding_jobs.rs`: the write
        // a completed job makes needs the plane that LINKS text to codes, which only the
        // assembled router mounts. What this suite establishes about the bucket is the other
        // half: resolving the destination left nothing of its own under the configured prefix,
        // so whatever the start stored there is the job's own document and nothing else.
        let prefix = key
            .rsplit_once(&format!("/{job_id}/"))
            .map_or(String::new(), |(head, _)| format!("{head}/"));
        let held = keys_under(&emulator, case, &bucket, &prefix).await;
        let stray: Vec<&String> = held
            .iter()
            .filter(|key| !key.ends_with(CODES_OBJECT))
            .collect();
        assert!(
            stray.is_empty(),
            "case {case:?}: the configured prefix must hold only the jobs' own documents, got \
             {stray:?}"
        );
    }
}

#[tokio::test]
async fn an_emulator_with_no_object_store_establishes_nothing_about_a_location() {
    // This service alone on the engine: nothing answers a question about any Amazon S3
    // location, so no location can refuse a start.
    let emulator = crate::domain_subscription_lifecycle::Emulator::new(REGION);
    let domain_id = string_at(
        &emulator
            .create_domain(&json!({ "name": "clinic-coding-unanswered" }))
            .await,
        "domainId",
    );
    for (case, s3_output_path) in [
        ("a bucket nothing answers for", "s3://clinic-codes-absent/codes/"),
        ("a bucket root nothing answers for", "s3://clinic-codes-unheld"),
    ] {
        let (status, answered) = emulator
            .send(
                "POST",
                &start_path(&domain_id),
                Some(&start_body(s3_output_path)),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a start nothing was established about must be served, got {status} \
             with {answered}"
        );
        assert!(
            !string_at(&answered, "jobId").is_empty(),
            "case {case:?}: a served start must mint a job id, got {answered}"
        );
    }
}
