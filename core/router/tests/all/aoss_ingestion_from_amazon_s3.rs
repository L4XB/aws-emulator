// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 and Amazon SQS harness an ingestion suite drives, and nothing else.
//!
//! The suite that used to live here — what an OpenSearch Serverless INGESTION takes in from
//! its Amazon S3 source and indexes into the collection's own index — needed only services the
//! OWNING crate's own test target links, so it moved to
//! `services/service-com-amazonaws-opensearchserverless-opensearchserverless/tests/all/\
//! ingestion_from_amazon_s3.rs` (with its sibling
//! `ingestion_counts_each_source_object_encoding.rs`), whose test target links OpenSearch
//! Serverless, Amazon S3 and Amazon SQS alone rather than every service crate this crate's one
//! integration-test target links, whose compiled code has to stay inside the link budget.
//!
//! What stays is the harness `opensearch_ingestion_from_amazon_s3.rs` beside it drives — the
//! assembled router, the Amazon S3 and Amazon SQS wires, and the two JSON readers — so that
//! suite, whose own service pair is a different one, keeps ONE caller of each wire rather than
//! a second copy of it.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call of this harness is signed for.
pub(crate) const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries.
pub(crate) const ACCOUNT: &str = "000000000000";

/// The emulator as it is ASSEMBLED, on one engine: an ingestion's own calls are dispatched
/// back into this same router, so the bucket it reads and the queue it drains are the ones a
/// suite writes to.
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`): the status and the parsed
/// answer.
pub(crate) async fn sqs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization("sqs"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Dispatch one request against Amazon S3's REST surface, path-style.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &str) -> (u16, String) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization("s3"))
        .header("content-type", "application/octet-stream")
        .body(Bytes::from(body.to_owned()))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// `PUT /<bucket>` — `CreateBucket`.
pub(crate) async fn given_bucket(router: &MultiServiceRouter, bucket: &str) {
    let (status, answered) = s3(router, "PUT", &format!("/{bucket}"), "").await;
    assert_eq!(
        status, 200,
        "setup CreateBucket({bucket}): expected 200, got {status} with {answered}"
    );
}

/// `PUT /<bucket>/<key>` — `PutObject`.
pub(crate) async fn put_object(router: &MultiServiceRouter, bucket: &str, key: &str, body: &str) {
    let (status, answered) = s3(router, "PUT", &format!("/{bucket}/{key}"), body).await;
    assert_eq!(
        status, 200,
        "setup PutObject({bucket}, {key}): expected 200, got {status} with {answered}"
    );
}

/// The value at a dotted path of a JSON document, or `Value::Null` where there is none.
pub(crate) fn at(document: &Value, path: &str) -> Value {
    let mut here = document;
    for segment in path.split('.') {
        match here.get(segment) {
            Some(next) => here = next,
            None => return Value::Null,
        }
    }
    here.clone()
}

/// The string at a dotted path, or the empty string.
pub(crate) fn text(document: &Value, path: &str) -> String {
    at(document, path).as_str().unwrap_or_default().to_string()
}
