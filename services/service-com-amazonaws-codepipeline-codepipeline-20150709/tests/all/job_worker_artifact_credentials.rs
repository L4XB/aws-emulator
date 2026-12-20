// SPDX-License-Identifier: CC0-1.0

//! What a JOB WORKER is handed to read and write the artifacts of the job it performs —
//! end to end, with CodePipeline, S3, KMS and Lambda mounted on one engine, so the
//! function the execution plane hands the job to really runs and really reads the artifact
//! with what it was handed.
//!
//! The rule under test: a job CodePipeline hands to a worker carries the temporary
//! credentials for the artifact store its artifacts live in — "temporary credentials that
//! are issued by Amazon Web Services Secure Token Service" which "can be used to access
//! input and output artifacts in the S3 bucket used to store artifact for the pipeline" —
//! whenever the action it performs reads or writes an artifact, and the customer managed
//! key the artifact store declares beside them where it declares one
//! (`JobData$encryptionKey` is "optional and might not be present"). That holds for every
//! plane a job reaches a worker through: the event a function-backed action's handler is
//! invoked with, and the job a later `GetJobDetails` reads back, which report the one
//! session the execution holds rather than two different ones.
//!
//! The rows differ along what the rule generalises over: whether the action touches an
//! artifact at all, and whether the artifact store declares a customer managed key — the
//! two facts that decide which members the worker is served.

use std::io::Write as _;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for CodePipeline.
const PIPELINE_TARGET: &str = "CodePipeline_20150709";

/// The `X-Amz-Target` prefix KMS's own model records.
const KMS_TARGET: &str = "TrentService";

/// A `roleArn` satisfying `RoleArn`'s modelled pattern, for the pipeline and the function.
/// IAM is not mounted here, so no role lookup has an answer and the declarations are
/// accepted.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// The module and attribute the deployment package carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long a wait for a condition the clock owes gives up after — a generous ceiling at
/// which the test reports what it last saw, not a schedule anything is timed against.
const WAIT: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(50);

/// The bytes the source object carries, which are the bytes of the artifact the source
/// action produces from it — so a worker that really read the artifact reports them back.
const SOURCE_BYTES: &str = "the artifact a job worker reads";

/// The handler of the function each row invokes: the shape AWS documents for a Lambda
/// invoke action — read the job out of `event["CodePipeline.job"]`, do the work with what
/// the job carries, report the job — whose work is reading the input artifact it was
/// handed WITH the session it was handed, and publishing what it was served as the action's
/// output variables.
///
/// Every member is read with `get`, so a row served none reports that rather than failing:
/// what each row asserts is which members the worker was served, and a handler that raised
/// on an absent one could not tell the two apart.
const ARTIFACT_READER: &str = r#"
import boto3

PIPELINE = boto3.client("codepipeline")


def lambda_handler(event, context):
    job = event["CodePipeline.job"]
    data = job["data"]
    credentials = data.get("artifactCredentials") or {}
    served = {
        "JobId": job["id"],
        "ServedCredentials": "yes" if "artifactCredentials" in data else "no",
        "ServedEncryptionKey": "yes" if "encryptionKey" in data else "no",
        "EncryptionKeyId": (data.get("encryptionKey") or {}).get("id", ""),
        "AccessKeyId": credentials.get("accessKeyId", ""),
        "SecretLength": str(len(credentials.get("secretAccessKey", ""))),
        "TokenLength": str(len(credentials.get("sessionToken", ""))),
        "ArtifactText": "",
    }
    try:
        inputs = data.get("inputArtifacts") or []
        if inputs and credentials:
            location = inputs[0]["location"]["s3Location"]
            store = boto3.client(
                "s3",
                aws_access_key_id=credentials["accessKeyId"],
                aws_secret_access_key=credentials["secretAccessKey"],
                aws_session_token=credentials["sessionToken"],
            )
            read = store.get_object(
                Bucket=location["bucketName"], Key=location["objectKey"]
            )
            served["ArtifactText"] = read["Body"].read().decode("utf-8")
        PIPELINE.put_job_success_result(jobId=job["id"], outputVariables=served)
        return {"reported": job["id"]}
    except Exception as error:
        PIPELINE.put_job_failure_result(
            jobId=job["id"],
            failureDetails={
                "type": "JobFailed",
                "message": "{}: {}".format(type(error).__name__, error),
                "externalExecutionId": context.aws_request_id,
            },
        )
        return {"reported": "failure"}
"#;

/// One emulator: the shared engine with CodePipeline, S3, KMS and Lambda on it, and the
/// router that dispatches to all four — the execution plane writes its artifacts to S3
/// under a key KMS issues, invokes the function through the framework's in-process
/// callback, and the function calls S3 and CodePipeline back through the same emulator.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_kms_trentservice::EmulatedService::new(std::sync::Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One awsJson request to `service`, as its status and parsed body.
    async fn rpc(&self, service: &str, target: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/{service}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{service}.us-east-1.amazonaws.com/"))
            .header("host", format!("{service}.us-east-1.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", target)
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One CodePipeline operation that must succeed.
    async fn cp_ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .rpc(
                "codepipeline",
                &format!("{PIPELINE_TARGET}.{operation}"),
                body,
            )
            .await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One KMS operation that must succeed.
    async fn kms_ok(&self, operation: &str, body: &Value) -> Value {
        let (status, response) = self
            .rpc("kms", &format!("{KMS_TARGET}.{operation}"), body)
            .await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {response}"
        );
        response
    }

    /// One Lambda call: the service speaks restJson1, so each operation has its own method
    /// and URI.
    async fn lambda(&self, method: &str, uri: &str, body: &Value) -> (u16, Value) {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/lambda/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let payload = if body.is_null() {
            bytes::Bytes::new()
        } else {
            bytes::Bytes::from(body.to_string())
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://lambda.us-east-1.amazonaws.com{uri}"))
            .header("host", "lambda.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(payload)
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One S3 request, path style, the way the emulated S3 service routes it.
    async fn s3(&self, method: &str, uri: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let authorization = "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.us-east-1.amazonaws.com{uri}"))
            .header("host", "s3.us-east-1.amazonaws.com")
            .header("authorization", authorization)
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        (parts.status.as_u16(), body.to_vec())
    }

    /// Create a bucket.
    async fn bucket(&self, name: &str) {
        let (status, body) = self.s3("PUT", &format!("/{name}"), b"").await;
        assert_eq!(
            status,
            200,
            "the bucket {name:?} must be created, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// Put one object.
    async fn put_object(&self, bucket: &str, key: &str, body: &[u8]) {
        let (status, answered) = self.s3("PUT", &format!("/{bucket}/{key}"), body).await;
        assert_eq!(
            status,
            200,
            "the object {bucket}/{key} must be written, got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Create a `python3.12` function whose code is `source`, and wait for it to reach
    /// `Active` — the state an invocation needs.
    async fn function(&self, name: &str, source: &str) {
        let (status, created) = self
            .lambda(
                "POST",
                "/2015-03-31/functions",
                &json!({
                    "FunctionName": name,
                    "Role": ROLE_ARN,
                    "Runtime": "python3.12",
                    "Handler": HANDLER,
                    "Timeout": 30,
                    "Code": {
                        "ZipFile": base64::engine::general_purpose::STANDARD
                            .encode(package(source)),
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "CreateFunction {name:?} must succeed, got {status} with {created}"
        );
        let uri = format!("/2015-03-31/functions/{name}/configuration");
        let deadline = Instant::now() + WAIT;
        loop {
            let (status, configuration) = self.lambda("GET", &uri, &Value::Null).await;
            assert_eq!(
                status, 200,
                "GetFunctionConfiguration {name:?} must succeed, got {configuration}"
            );
            if configuration["State"] == json!("Active") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the function {name:?} never became Active, last {configuration}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }
}

/// A .zip deployment package holding `source` as `lambda_function.py`, written in memory
/// the way a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// A pipeline whose first stage produces `SourceOutput` from `bucket`/`source.zip` and
/// whose second invokes `function` with the job — reading that artifact when `reads` says
/// so, and touching none at all when it does not.
fn declaration(name: &str, bucket: &str, function: &str, reads: bool, key: Option<&str>) -> Value {
    let mut invoke = json!({
        "name": "InvokeWorker",
        "actionTypeId": {
            "category": "Invoke", "owner": "AWS", "provider": "Lambda", "version": "1"
        },
        "configuration": {"FunctionName": function},
    });
    if reads {
        invoke["inputArtifacts"] = json!([{"name": "SourceOutput"}]);
    }
    let mut store = json!({"type": "S3", "location": bucket});
    if let Some(key) = key {
        store["encryptionKey"] = json!({"id": key, "type": "KMS"});
    }
    json!({"pipeline": {
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": store,
        "stages": [
            {
                "name": "Source",
                "actions": [{
                    "name": "SourceAction",
                    "actionTypeId": {
                        "category": "Source", "owner": "AWS", "provider": "S3", "version": "1"
                    },
                    "configuration": {
                        "S3Bucket": bucket,
                        "S3ObjectKey": "source.zip",
                        "PollForSourceChanges": "false",
                    },
                    "outputArtifacts": [{"name": "SourceOutput"}],
                }],
            },
            {"name": "WorkStage", "actions": [invoke]},
        ],
    }})
}

/// The invoke action's execution detail for `pipeline`, waited for until it reports a
/// terminal status.
async fn terminal_worker_action(emulator: &Emulator, case: &str, pipeline: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .cp_ok("ListActionExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let detail = listed["actionExecutionDetails"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|detail| detail["actionName"] == json!("InvokeWorker"))
            .cloned();
        if let Some(detail) = &detail {
            let status = detail["status"].as_str().unwrap_or_default();
            if matches!(status, "Succeeded" | "Failed" | "Abandoned") {
                return detail.clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the worker's action never reached a terminal status, last \
             {detail:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: the job CodePipeline hands a worker carries the artifact-store session that
/// worker reads and writes the job's artifacts with whenever its action touches an
/// artifact, plus the customer managed key the store declares where it declares one — and
/// the job read back reports that same session.
#[tokio::test]
async fn a_job_handed_to_a_worker_carries_the_artifact_store_session_it_needs() {
    // (case, the action reads an artifact, the artifact store declares a key)
    let rows: Vec<(&str, bool, bool)> = vec![
        ("an artifact to read, a store with no declared key", true, false),
        ("an artifact to read, a store with a customer managed key", true, true),
        ("an action that touches no artifact", false, false),
        ("no artifact, a store with a customer managed key", false, true),
    ];

    let emulator = Emulator::new();
    emulator.function("artifact-reader", ARTIFACT_READER).await;
    let created = emulator
        .kms_ok("CreateKey", &json!({"Description": "an artifact store"}))
        .await;
    let key = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("a created key reports its ARN, got {created}"))
        .to_string();

    let mut served_sessions: Vec<String> = Vec::new();
    for (index, (case, reads, declares_key)) in rows.into_iter().enumerate() {
        let pipeline = format!("job-session-{index}");
        emulator.bucket(&pipeline).await;
        emulator
            .put_object(&pipeline, "source.zip", SOURCE_BYTES.as_bytes())
            .await;
        emulator
            .cp_ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    &pipeline,
                    "artifact-reader",
                    reads,
                    declares_key.then_some(key.as_str()),
                ),
            )
            .await;

        let detail = terminal_worker_action(&emulator, case, &pipeline).await;
        assert_eq!(
            detail["status"],
            json!("Succeeded"),
            "case {case:?}: the worker reported its job done, got {detail}"
        );
        let reported = &detail["output"]["outputVariables"];
        assert_eq!(
            reported["ServedCredentials"],
            json!(if reads { "yes" } else { "no" }),
            "case {case:?}: a worker is served the artifact-store session exactly when its \
             job touches an artifact, got {reported}"
        );
        assert_eq!(
            reported["ServedEncryptionKey"],
            json!(if declares_key { "yes" } else { "no" }),
            "case {case:?}: the declared key is served with the job and nothing is served \
             where none is declared, got {reported}"
        );
        if declares_key {
            assert_eq!(
                reported["EncryptionKeyId"],
                json!(key),
                "case {case:?}: the key served is the one the store declares, got {reported}"
            );
        }
        if !reads {
            continue;
        }

        // The session is usable material, all three members of it, and it is what the
        // worker read the artifact with: the bytes it reports back are the artifact's.
        let access_key_id = reported["AccessKeyId"].as_str().unwrap_or_default();
        assert!(
            !access_key_id.is_empty(),
            "case {case:?}: expected a non-empty accessKeyId, got {reported}"
        );
        for member in ["SecretLength", "TokenLength"] {
            let length: usize = reported[member]
                .as_str()
                .unwrap_or("0")
                .parse()
                .unwrap_or_default();
            assert!(
                length > 0,
                "case {case:?}: expected a non-empty {member}, got {reported}"
            );
        }
        assert_eq!(
            reported["ArtifactText"],
            json!(SOURCE_BYTES),
            "case {case:?}: the worker read the artifact with the session it was served, \
             got {reported}"
        );
        assert!(
            !served_sessions.contains(&access_key_id.to_string()),
            "case {case:?}: each execution is served a session of its own, got \
             {access_key_id:?} again"
        );
        served_sessions.push(access_key_id.to_string());

        // Read the job back: `GetJobDetails` reports the session the job was handed over
        // with, not a second one for the same artifact store.
        let job_id = reported["JobId"].as_str().unwrap_or_default().to_string();
        for attempt in 0..2 {
            let details = emulator
                .cp_ok("GetJobDetails", &json!({"jobId": job_id}))
                .await;
            let data = &details["jobDetails"]["data"];
            assert_eq!(
                data["artifactCredentials"]["accessKeyId"],
                json!(access_key_id),
                "case {case:?}: read {attempt} reports the session the job was handed, got \
                 {details}"
            );
            assert_eq!(
                data["encryptionKey"]["id"].as_str(),
                declares_key.then_some(key.as_str()),
                "case {case:?}: read {attempt} reports the store's declared key, got {details}"
            );
        }
    }
}
