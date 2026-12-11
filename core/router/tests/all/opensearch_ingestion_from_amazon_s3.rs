// SPDX-License-Identifier: CC0-1.0

//! An OpenSearch Service INGESTION reads the objects of its Amazon S3 source and indexes
//! them into an index of the DOMAIN it belongs to — on the assembled emulator, where that
//! source and the queue a stream's notifications arrive on are the Amazon S3 and the Amazon
//! SQS this emulator serves.
//!
//! RULE: an ingestion job is a one-time bulk ingestion and an ingestion stream a continuous
//! one, and both account for exactly the objects they really handled: `ObjectsDiscovered` is
//! the keys the source listing answered, `ObjectsIngested` is the objects whose documents the
//! domain's index took, and `ObjectsFailed` is the rest, each recorded in the failure index
//! the create named. An object holds one JSON document or a sequence of them, one per line,
//! and counts as the one object it is either way. A job reaches `COMPLETED` /
//! `INGESTION_COMPLETE` once it has read its source, and `FAILED` with the source failure
//! code the object store ANSWERED when the source cannot be read at all. Every document a
//! count claims is a document a client reads back out of the domain's own data plane, under
//! the object's own key, with its bytes unchanged.
//!
//! Three crates have to agree for the rule to be worth anything — the ingestion and the
//! domain's data plane are
//! `service-com-amazonaws-opensearch-amazonopensearchservice`'s, the objects are Amazon S3's
//! and the notifications Amazon SQS's — so the suite lives in this cross-service target.
//!
//! What the sibling suite pins and this one does not repeat: the CONTROL plane of these
//! resources, its refusals, its paging and the clock-owed statuses of a release and a
//! cancellation
//! (`services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/\
//! ingestion_streams_and_jobs.rs`). Here the rows differ along what the ingestion READS: an
//! object holding one JSON document, an object holding several of them one per line, one that
//! holds no document at all, a source narrowed by a key prefix and one that is not, a bucket
//! named by name and one named by ARN, a bucket the object store holds nothing under, and the
//! objects a stream's one-time initial scan takes in beside the object a notification names
//! afterwards.
//!
//! The staging helpers — the router, the bucket, the objects and the queue calls — are the
//! sibling ingestion suite's ([`crate::aoss_ingestion_from_amazon_s3`]), so this file holds
//! no second copy of one.
//!
//! Every wait is a poll for the CONDITION, bounded by how many times it LOOKS; nothing here
//! asserts how long a step took.

use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::aoss_ingestion_from_amazon_s3::{
    at, build_router, given_bucket, put_object, sqs, text, ACCOUNT, REGION,
};

/// The API version every control-plane path of this service is prefixed with.
const PREFIX: &str = "/2021-01-01";

/// The role an ingestion stream assumes to read its source, in the form
/// `IngestionRoleArn`'s own pattern declares.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/OpenSearchIngestionRole")
}

/// How many times a read looks again for work the ingestion owes, and how long one look
/// waits. Generous — a host running every suite of this workspace at once is far slower than
/// one running this file alone — while one look is short, so work that is done is seen to be
/// done at once.
const SETTLE_ATTEMPTS: usize = 1_200;
/// See [`SETTLE_ATTEMPTS`].
const SETTLE_PAUSE: Duration = Duration::from_millis(25);

/// One call of this service, over the `restJson1` wire its model declares: the HTTP status
/// and the parsed answer.
async fn opensearch(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let host = format!("es.{REGION}.amazonaws.com");
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/es/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(Bytes::from(payload))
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

/// [`opensearch`], asserting the call was accepted.
async fn opensearch_ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Value {
    let (status, answer) = opensearch(router, method, path, body).await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200 from {method} {path}, got {status} with {answer}"
    );
    answer
}

/// Create a domain and poll until it reports itself created with nothing in flight — the
/// condition an ingestion needs, since it indexes into that domain's cluster.
async fn provisioned_domain(router: &MultiServiceRouter, name: &str) {
    opensearch_ok(
        router,
        "the domain",
        "POST",
        &format!("{PREFIX}/opensearch/domain"),
        Some(json!({ "DomainName": name })),
    )
    .await;
    for _ in 0..SETTLE_ATTEMPTS {
        let read = opensearch_ok(
            router,
            "the domain read",
            "GET",
            &format!("{PREFIX}/opensearch/domain/{name}"),
            None,
        )
        .await;
        let status = at(&read, "DomainStatus");
        if status["Created"].as_bool() == Some(true)
            && status["Processing"].as_bool() == Some(false)
        {
            return;
        }
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
    panic!("setup: the domain {name} never reported itself provisioned");
}

/// One document of a domain's index as its own data plane serves it, and the status that read
/// answered — read through the prefixed addressing, so no host has to be resolved.
async fn read_document(
    router: &MultiServiceRouter,
    domain: &str,
    index: &str,
    id: &str,
) -> (u16, Value) {
    opensearch(
        router,
        "GET",
        &format!("/_aws/es/{domain}/{index}/_doc/{id}"),
        None,
    )
    .await
}

/// The `S3` statistics an ingestion reports: discovered, ingested, failed.
fn counters(detail: &Value) -> (i64, i64, i64) {
    let s3 = at(detail, "Statistics.S3");
    (
        s3["ObjectsDiscovered"].as_i64().unwrap_or(-1),
        s3["ObjectsIngested"].as_i64().unwrap_or(-1),
        s3["ObjectsFailed"].as_i64().unwrap_or(-1),
    )
}

/// Poll `GetIngestionJob` until the job reports `status`, answering the detail that read
/// reported.
async fn await_job_status(
    router: &MultiServiceRouter,
    domain: &str,
    id: &str,
    status: &str,
) -> Value {
    for _ in 0..SETTLE_ATTEMPTS {
        let read = opensearch_ok(
            router,
            "the job read",
            "GET",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionJob/{id}"),
            None,
        )
        .await;
        let detail = at(&read, "IngestionJobDetail");
        if text(&detail, "Status") == status {
            return detail;
        }
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
    panic!("the ingestion job {id} never reported {status}");
}

/// Poll `GetIngestionStream` until the stream reports at least `ingested` objects ingested,
/// answering the detail that read reported.
async fn await_stream_ingested(
    router: &MultiServiceRouter,
    domain: &str,
    id: &str,
    ingested: i64,
) -> Value {
    for _ in 0..SETTLE_ATTEMPTS {
        let read = opensearch_ok(
            router,
            "the stream read",
            "GET",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionStream/{id}"),
            None,
        )
        .await;
        let detail = at(&read, "IngestionStreamDetail");
        if counters(&detail).1 >= ingested {
            return detail;
        }
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
    panic!("the ingestion stream {id} never reported {ingested} ingested objects");
}

/// One row of the job rule: what the source holds, how the create names it, and what the job
/// must then have accounted for and the domain must hold.
struct Row {
    case: &'static str,
    bucket: &'static str,
    /// How the create names that bucket — by name, or by its ARN.
    named: &'static str,
    /// The objects staged in it, as `(key, bytes)`.
    objects: Vec<(&'static str, &'static str)>,
    /// The key prefix the source names, where it names one.
    key_prefix: Option<&'static str>,
    index: &'static str,
    /// (discovered, ingested, failed).
    counted: (i64, i64, i64),
    /// The documents the index must hold, as `(id, _source)`.
    documents: Vec<(&'static str, Value)>,
    /// The ids the index must NOT hold.
    absent: Vec<&'static str>,
    /// The object keys the FAILURE index must hold a record under.
    failures: Vec<&'static str>,
}

/// The rows, spanning the forms an object carries documents in, an object that carries none,
/// a source narrowed by a key prefix, and a bucket named by ARN.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two objects, each one JSON document",
            bucket: "opensearch-documents",
            named: "opensearch-documents",
            objects: vec![
                ("first.json", r#"{"title":"first","total":10}"#),
                ("second.json", r#"{"title":"second","total":20}"#),
            ],
            key_prefix: None,
            index: "orders-documents",
            counted: (2, 2, 0),
            documents: vec![
                ("first.json", json!({ "title": "first", "total": 10 })),
                ("second.json", json!({ "title": "second", "total": 20 })),
            ],
            absent: vec!["third.json"],
            failures: vec![],
        },
        Row {
            case: "one object carrying newline-delimited documents",
            bucket: "opensearch-ndjson",
            named: "arn:aws:s3:::opensearch-ndjson",
            objects: vec![(
                "stream.ndjson",
                "{\"title\":\"line one\"}\n\n{\"title\":\"line two\"}\n",
            )],
            key_prefix: None,
            index: "orders-ndjson",
            counted: (1, 1, 0),
            documents: vec![
                ("stream.ndjson:1", json!({ "title": "line one" })),
                ("stream.ndjson:2", json!({ "title": "line two" })),
            ],
            absent: vec!["stream.ndjson"],
            failures: vec![],
        },
        Row {
            case: "an object carrying no document at all beside one that does",
            bucket: "opensearch-refused",
            named: "opensearch-refused",
            objects: vec![
                ("good.json", r#"{"title":"readable"}"#),
                ("bad.json", "not a document at all"),
            ],
            key_prefix: None,
            index: "orders-refused",
            counted: (2, 1, 1),
            documents: vec![("good.json", json!({ "title": "readable" }))],
            absent: vec!["bad.json"],
            failures: vec!["bad.json"],
        },
        Row {
            case: "a key prefix that admits one of two objects",
            bucket: "opensearch-prefixed",
            named: "opensearch-prefixed",
            objects: vec![
                ("ship-1.json", r#"{"title":"shipped"}"#),
                ("skip-1.json", r#"{"title":"skipped"}"#),
            ],
            key_prefix: Some("ship"),
            index: "orders-prefixed",
            counted: (1, 1, 0),
            documents: vec![("ship-1.json", json!({ "title": "shipped" }))],
            absent: vec!["skip-1.json"],
            failures: vec![],
        },
    ]
}

/// RULE: a bulk ingestion job accounts for exactly the objects its source held that its key
/// prefix admitted — one ingested for each whose documents the index took, one failed for
/// each it did not, recorded in the failure index the create named — and every document it
/// ingested is served by the domain's own data plane under the key it came from.
#[tokio::test]
async fn a_bulk_ingestion_job_indexes_the_objects_of_its_amazon_s3_source() {
    let router = build_router();
    provisioned_domain(&router, "ingested").await;

    for row in rows() {
        given_bucket(&router, row.bucket).await;
        for (key, body) in &row.objects {
            put_object(&router, row.bucket, key, body).await;
        }
        let failure_index = format!("{}-failures", row.index);
        let mut source = json!({ "Bucket": row.named });
        if let Some(prefix) = row.key_prefix {
            source["KeyPrefix"] = json!(prefix);
        }
        let created = opensearch_ok(
            &router,
            row.case,
            "POST",
            &format!("{PREFIX}/opensearch/domain/ingested/ingestionJob"),
            Some(json!({
                "IngestionJobName": format!("job-{}", row.index),
                "IndexName": row.index,
                "FailureIndexName": &failure_index,
                "Source": { "S3": source },
            })),
        )
        .await;
        let id = text(&created, "IngestionJobDetail.IngestionJobId");

        // The job runs and then completes, which is the condition polled for: a one-time
        // bulk ingestion "scans the source bucket, indexes the documents it finds, and then
        // completes".
        let detail = await_job_status(&router, "ingested", &id, "COMPLETED").await;
        assert_eq!(
            text(&detail, "State"),
            "INGESTION_COMPLETE",
            "case {}: expected the state a finished ingestion rests in, got {detail}",
            row.case
        );
        assert_eq!(
            counters(&detail),
            row.counted,
            "case {}: expected (discovered, ingested, failed) == {:?}, got {detail}",
            row.case,
            row.counted
        );

        for (document_id, expected) in &row.documents {
            let (status, answer) = read_document(&router, "ingested", row.index, document_id).await;
            assert_eq!(
                status, 200,
                "case {}: expected the domain to serve the document {document_id}, got \
                 {status} with {answer}",
                row.case
            );
            assert_eq!(
                at(&answer, "_source"),
                *expected,
                "case {}: expected the document's source to be the object's own bytes, got \
                 {answer}",
                row.case
            );
        }
        for document_id in &row.absent {
            let (status, answer) = read_document(&router, "ingested", row.index, document_id).await;
            assert_ne!(
                status, 200,
                "case {}: expected the index to hold no document {document_id}, got {answer}",
                row.case
            );
        }
        for key in &row.failures {
            let (status, answer) = read_document(&router, "ingested", &failure_index, key).await;
            assert_eq!(
                status, 200,
                "case {}: expected the failure index to record {key}, got {status} with \
                 {answer}",
                row.case
            );
            assert_eq!(
                at(&answer, "_source.objectKey"),
                json!(key),
                "case {}: expected the failure record to name the object it is about, got \
                 {answer}",
                row.case
            );
        }
    }
}

/// RULE: a job whose source the object store answers it holds nothing under reaches `FAILED`
/// with the source failure code that answer establishes, having accounted for nothing.
#[tokio::test]
async fn an_ingestion_job_whose_source_is_not_there_fails_with_the_answered_code() {
    let router = build_router();
    provisioned_domain(&router, "ingest-absent").await;

    let created = opensearch_ok(
        &router,
        "the job over an absent source",
        "POST",
        &format!("{PREFIX}/opensearch/domain/ingest-absent/ingestionJob"),
        Some(json!({
            "IngestionJobName": "absent-source",
            "IndexName": "orders",
            "Source": { "S3": { "Bucket": "no-such-ingestion-bucket" } },
        })),
    )
    .await;
    let id = text(&created, "IngestionJobDetail.IngestionJobId");

    let detail = await_job_status(&router, "ingest-absent", &id, "FAILED").await;
    assert_eq!(
        text(&detail, "State"),
        "FAILED",
        "case the absent source: expected the failed processing state, got {detail}"
    );
    assert_eq!(
        at(&detail, "FailureReasons")
            .as_array()
            .and_then(|reasons| reasons.first())
            .map(|reason| text(reason, "Code"))
            .unwrap_or_default(),
        "SOURCE_RESOURCE_NOT_FOUND",
        "case the absent source: expected the code the object store's own answer establishes, \
         got {detail}"
    );
    assert_eq!(
        counters(&detail),
        (0, 0, 0),
        "case the absent source: a job that read nothing counts nothing, got {detail}"
    );
    let (status, answer) = read_document(&router, "ingest-absent", "orders", "anything").await;
    assert_ne!(
        status, 200,
        "case the absent source: expected it to index nothing, got {answer}"
    );
}

/// RULE: an ingestion stream takes in the objects its buckets ALREADY hold where their
/// configuration asks for a one-time scan, and then the objects the Amazon S3 event
/// notifications its queue delivers name — accounting for each of them and taking each
/// processed notification off the queue.
#[tokio::test]
async fn an_ingestion_stream_takes_in_its_initial_scan_and_then_its_notifications() {
    let router = build_router();
    provisioned_domain(&router, "ingest-stream").await;

    let bucket = "opensearch-stream-source";
    given_bucket(&router, bucket).await;
    put_object(&router, bucket, "event-1.json", r#"{"sku":"staged-1"}"#).await;
    put_object(&router, bucket, "event-2.json", r#"{"sku":"staged-2"}"#).await;

    // A second bucket, which declines the initial scan: what it already holds is not taken
    // in, which is what `InitialScan` DISABLED asks for.
    let unscanned = "opensearch-stream-unscanned";
    given_bucket(&router, unscanned).await;
    put_object(&router, unscanned, "ignored.json", r#"{"sku":"ignored"}"#).await;

    let (status, created) = sqs(
        &router,
        "CreateQueue",
        json!({ "QueueName": "opensearch-stream-events" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup CreateQueue: expected 200, got {status} with {created}"
    );
    let queue_url = text(&created, "QueueUrl");
    let queue_arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:opensearch-stream-events");

    let created = opensearch_ok(
        &router,
        "the stream",
        "POST",
        &format!("{PREFIX}/opensearch/domain/ingest-stream/ingestionStream"),
        Some(json!({
            "IngestionStreamName": "event-stream",
            "IndexName": "events",
            "RoleArn": role_arn(),
            "Source": { "S3": {
                "SqsArn": &queue_arn,
                "Buckets": [
                    { "Bucket": bucket, "InitialScan": "ENABLED" },
                    { "Bucket": unscanned, "InitialScan": "DISABLED" },
                ],
            } },
        })),
    )
    .await;
    let id = text(&created, "IngestionStreamDetail.IngestionStreamId");

    // The one-time scan of the objects the ENABLED bucket already holds.
    let detail = await_stream_ingested(&router, "ingest-stream", &id, 2).await;
    assert_eq!(
        text(&detail, "Status"),
        "ACTIVE",
        "case the initial scan: a provisioned stream is the status it runs in, got {detail}"
    );
    assert_eq!(
        counters(&detail),
        (2, 2, 0),
        "case the initial scan: expected the two objects the bucket held, got {detail}"
    );
    for key in ["event-1.json", "event-2.json"] {
        let (status, answer) = read_document(&router, "ingest-stream", "events", key).await;
        assert_eq!(
            status, 200,
            "case the scanned document of {key}: expected the domain to serve it, got {status} \
             with {answer}"
        );
    }
    let (status, answer) = read_document(&router, "ingest-stream", "events", "ignored.json").await;
    assert_ne!(
        status, 200,
        "case the bucket that declined the scan: expected what it already held not to be \
         taken in, got {answer}"
    );

    // ... and then the notifications: a new object, and the Amazon S3 event notification that
    // names it delivered to the stream's queue.
    put_object(&router, bucket, "event-3.json", r#"{"sku":"notified-3"}"#).await;
    let notification = json!({
        "Records": [{
            "eventName": "ObjectCreated:Put",
            "s3": {
                "bucket": { "name": bucket },
                "object": { "key": "event-3.json" },
            },
        }],
    });
    let (status, sent) = sqs(
        &router,
        "SendMessage",
        json!({ "QueueUrl": &queue_url, "MessageBody": notification.to_string() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the notification: expected SendMessage accepted, got {status} with {sent}"
    );

    let detail = await_stream_ingested(&router, "ingest-stream", &id, 3).await;
    assert_eq!(
        counters(&detail),
        (3, 3, 0),
        "case the notified object: expected the stream to account for it beside the scanned \
         ones, got {detail}"
    );
    let (status, answer) = read_document(&router, "ingest-stream", "events", "event-3.json").await;
    assert_eq!(
        status, 200,
        "case the notified document: expected the domain to serve it, got {status} with {answer}"
    );
    assert_eq!(
        at(&answer, "_source"),
        json!({ "sku": "notified-3" }),
        "case the notified document: expected the object's own bytes, got {answer}"
    );

    // The notification was taken OFF the queue: a consumer that has processed a message
    // deletes it, so nothing is left to deliver again.
    for _ in 0..SETTLE_ATTEMPTS {
        let (status, read) = sqs(
            &router,
            "GetQueueAttributes",
            json!({
                "QueueUrl": &queue_url,
                "AttributeNames": ["ApproximateNumberOfMessages"],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case the drained queue: expected 200, got {status} with {read}"
        );
        if text(&read, "Attributes.ApproximateNumberOfMessages") == "0" {
            return;
        }
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
    panic!("case the drained queue: the notification was never taken off the queue");
}
