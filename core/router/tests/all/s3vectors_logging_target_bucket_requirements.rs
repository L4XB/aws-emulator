// SPDX-License-Identifier: CC0-1.0

//! The requirements the TARGET of a vector bucket's server access logging has to meet,
//! driven end to end over the two services that decide them: Amazon S3 holds the general
//! purpose bucket the logs would be delivered to, and `s3vectors` resolves that bucket
//! before it stores the delivery.
//!
//! THE RULE: `PutVectorBucketLogging` enables or updates logging only onto a target bucket
//! Amazon S3 holds for this account, in the same Region as the vector bucket, whose default
//! encryption is not SSE-KMS or DSSE-KMS, and which does not have S3 Object Lock enabled; a
//! target failing any one of those is refused with HTTP 400 `ValidationException` naming the
//! failed requirement, and the configuration in force is left exactly as it was. Disabling
//! logging names no target, so it asks nothing of one.
//!
//! The rows span what the rule generalises over: a target that qualifies, one Amazon S3
//! holds no bucket under, one held in another Region, both KMS default-encryption forms, and
//! Object Lock. Two crates have to agree for any of it to hold, so this is the suite that
//! can pin it: the vector service's own test target holds no object store to create the
//! target bucket in.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the vector bucket and every qualifying target bucket live in.
const REGION: &str = "us-east-1";

/// Another Region, for the target bucket that is held somewhere else.
const OTHER_REGION: &str = "eu-west-1";

/// The XML namespace an Amazon S3 request document carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The vector bucket every row puts a logging configuration on.
const VECTOR_BUCKET: &str = "logging-target-requirements";

/// The emulator as it is ASSEMBLED, on one engine, so the bucket Amazon S3 holds is the
/// bucket the vector service resolves.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` and `region`, which
/// is what routes the request and what Region it is signed for. The signature is never
/// checked: request authentication is off on this router.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One request against Amazon S3's REST surface, path-style, at `region`'s endpoint.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let host = format!("s3.{region}.amazonaws.com");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("authorization", authorization("s3", region));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(Bytes::from(body.to_owned()))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// `PUT /<bucket>` — `CreateBucket`, in `region` and with any bound headers.
async fn create_bucket(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    headers: &[(&str, &str)],
) {
    // "If you don't specify a Region, the bucket is created in the US East (N. Virginia)
    // Region (us-east-1) by default", and a regional endpoint serves only a create that
    // names its own Region (`CreateBucketConfiguration$LocationConstraint`).
    let body = match region == "us-east-1" {
        true => String::new(),
        false => format!(
            "<CreateBucketConfiguration xmlns=\"{XMLNS}\">\
             <LocationConstraint>{region}</LocationConstraint>\
             </CreateBucketConfiguration>"
        ),
    };
    let (status, answer) = s3(router, region, "PUT", &format!("/{bucket}"), headers, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateBucket({bucket:?}) in {region} must succeed, got {status} {answer}"
    );
}

/// `PUT /<bucket>?encryption` — `PutBucketEncryption` naming `algorithm` as the bucket's
/// default.
async fn put_default_encryption(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    algorithm: &str,
) {
    let body = format!(
        "<ServerSideEncryptionConfiguration xmlns=\"{XMLNS}\"><Rule>\
         <ApplyServerSideEncryptionByDefault><SSEAlgorithm>{algorithm}</SSEAlgorithm>\
         <KMSMasterKeyID>arn:aws:kms:{REGION}:000000000000:key/logging-target</KMSMasterKeyID>\
         </ApplyServerSideEncryptionByDefault></Rule></ServerSideEncryptionConfiguration>"
    );
    let (status, answer) = s3(
        router,
        REGION,
        "PUT",
        &format!("/{bucket}?encryption"),
        &[],
        &body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutBucketEncryption({bucket:?}, {algorithm:?}) must succeed, \
         got {status} {answer}"
    );
}

/// One `s3vectors` operation over its `restJson1` wire, reported as `(status, body)`.
async fn vectors(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let host = format!("s3vectors.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/{operation}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header("authorization", authorization("s3vectors", REGION))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A `vectorBucketLoggingStatus` that enables logging onto `target`.
fn enabled(target: &str) -> Value {
    json!({
        "loggingEnabled": {
            "targetBucket": target,
            "targetPrefix": "vectors/logs/",
            "targetObjectKeyFormat": { "partitionedPrefix": { "partitionDateSource": "EventTime" } },
        }
    })
}

/// The status `GetVectorBucketLogging` reports for the vector bucket.
async fn reported_status(router: &MultiServiceRouter) -> Value {
    let (status, body) = vectors(
        router,
        "GetVectorBucketLogging",
        &json!({ "vectorBucketName": VECTOR_BUCKET }),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetVectorBucketLogging must succeed, got {status} {body}"
    );
    body["vectorBucketLoggingStatus"].clone()
}

/// Put `status` on the vector bucket, reported as `(http status, body)`.
async fn put_logging(router: &MultiServiceRouter, status: &Value) -> (u16, Value) {
    vectors(
        router,
        "PutVectorBucketLogging",
        &json!({ "vectorBucketName": VECTOR_BUCKET, "vectorBucketLoggingStatus": status }),
    )
    .await
}

/// A router holding the vector bucket and every target bucket the rows below name.
async fn fixture() -> MultiServiceRouter {
    let router = build_router();
    let (status, body) = vectors(
        &router,
        "CreateVectorBucket",
        &json!({ "vectorBucketName": VECTOR_BUCKET }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateVectorBucket must succeed, got {status} {body}"
    );

    // A target that meets every requirement, and one of them per requirement that fails.
    create_bucket(&router, "qualifying target", REGION, "logs-qualifying", &[]).await;
    create_bucket(&router, "other-Region target", OTHER_REGION, "logs-elsewhere", &[]).await;
    create_bucket(&router, "SSE-KMS target", REGION, "logs-sse-kms", &[]).await;
    put_default_encryption(&router, "SSE-KMS target", "logs-sse-kms", "aws:kms").await;
    create_bucket(&router, "DSSE-KMS target", REGION, "logs-dsse-kms", &[]).await;
    put_default_encryption(&router, "DSSE-KMS target", "logs-dsse-kms", "aws:kms:dsse").await;
    create_bucket(
        &router,
        "Object Lock target",
        REGION,
        "logs-object-locked",
        // "Specifies whether you want S3 Object Lock to be enabled for the new bucket"
        // (`CreateBucketRequest$ObjectLockEnabledForBucket`, bound to this header).
        &[("x-amz-bucket-object-lock-enabled", "true")],
    )
    .await;
    router
}

/// The `message` of a refusal body, whichever casing the protocol rendered.
fn message_of(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A target bucket that meets every published requirement is accepted, and the stored
/// configuration reads back through `GetVectorBucketLogging`.
#[tokio::test]
async fn a_qualifying_target_bucket_is_accepted_and_reads_back() {
    let router = fixture().await;
    let status = enabled("logs-qualifying");

    let (http_status, body) = put_logging(&router, &status).await;
    assert_eq!(
        http_status, 200,
        "a target meeting every requirement must be accepted, got {http_status} {body}"
    );
    let reported = reported_status(&router).await;
    assert_eq!(
        reported, status,
        "the stored configuration must read back, got {reported}"
    );
}

/// A target bucket failing one of the published requirements is refused with the modelled
/// 400 naming that requirement, and the configuration in force is left exactly as it was.
///
/// The rows are one per published requirement, plus the second KMS form, because the
/// requirement names both.
#[tokio::test]
async fn a_target_bucket_failing_a_requirement_is_refused_and_changes_nothing() {
    let router = fixture().await;

    // What is in force throughout: a qualifying target, so every refusal below has
    // something to leave alone.
    let in_force = enabled("logs-qualifying");
    let (http_status, body) = put_logging(&router, &in_force).await;
    assert_eq!(
        http_status, 200,
        "the fixture put must succeed, got {http_status} {body}"
    );

    // (case, target bucket, the requirement the sentence has to name)
    let cases = [
        (
            "a bucket Amazon S3 holds for nobody",
            "logs-never-created",
            "owned by the same Amazon Web Services account",
        ),
        (
            "a bucket held in another Region",
            "logs-elsewhere",
            "in the same Amazon Web Services Region",
        ),
        (
            "a bucket whose default encryption is SSE-KMS",
            "logs-sse-kms",
            "must not use SSE-KMS or DSSE-KMS default encryption",
        ),
        (
            "a bucket whose default encryption is DSSE-KMS",
            "logs-dsse-kms",
            "must not use SSE-KMS or DSSE-KMS default encryption",
        ),
        (
            "a bucket with S3 Object Lock enabled",
            "logs-object-locked",
            "must not have S3 Object Lock enabled",
        ),
    ];

    for (case, target, requirement) in cases {
        let (http_status, body) = put_logging(&router, &enabled(target)).await;
        let code = body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            (http_status, code),
            (400, "ValidationException"),
            "case {case:?}: must be refused as the modelled 400, got {http_status} {body}"
        );
        let message = message_of(&body);
        assert!(
            message.contains(requirement),
            "case {case:?}: the sentence must name the failed requirement \
             ({requirement:?}), got {message:?}"
        );
        assert_eq!(
            body["fieldList"][0]["path"].as_str(),
            Some("targetBucket"),
            "case {case:?}: fieldList must name the member that failed, got {body}"
        );

        let reported = reported_status(&router).await;
        assert_eq!(
            reported, in_force,
            "case {case:?}: a refused put must leave the configuration in force, \
             got {reported}"
        );
    }
}

/// Disabling logging names no target bucket, so it is served whatever state the target the
/// bucket was logging to is in — including a target that has since stopped qualifying.
#[tokio::test]
async fn disabling_logging_asks_nothing_of_a_target_bucket() {
    let router = fixture().await;
    let (http_status, body) = put_logging(&router, &enabled("logs-qualifying")).await;
    assert_eq!(
        http_status, 200,
        "the fixture put must succeed, got {http_status} {body}"
    );

    // The target stops qualifying after the fact: its default encryption becomes SSE-KMS.
    put_default_encryption(&router, "the target stops qualifying", "logs-qualifying", "aws:kms")
        .await;

    let (http_status, body) = put_logging(&router, &json!({})).await;
    assert_eq!(
        http_status, 200,
        "an empty status must disable logging whatever the target is, got {http_status} {body}"
    );
    let reported = reported_status(&router).await;
    assert_eq!(
        reported,
        json!({}),
        "logging must be disabled, got {reported}"
    );

    // And enabling it again onto the same target is now refused: the check is made at the
    // time of the put.
    let (http_status, body) = put_logging(&router, &enabled("logs-qualifying")).await;
    assert_eq!(
        http_status, 400,
        "a target that has stopped qualifying must be refused, got {http_status} {body}"
    );
}
