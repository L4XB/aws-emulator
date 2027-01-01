// SPDX-License-Identifier: CC0-1.0

//! What an INGESTION of an Amazon OpenSearch Service domain reads out of its Amazon S3 source
//! and indexes into the domain it belongs to.
//!
//! RULE: an ingestion job is a one-time bulk ingestion and an ingestion stream a continuous
//! one, and both account for exactly the objects they really handled: `ObjectsDiscovered` is
//! the keys the source listing answered, `ObjectsIngested` is the objects whose documents the
//! domain's index took, and `ObjectsFailed` is the rest, each recorded in the failure index
//! the create named. An object holds one JSON document or a sequence of them, one per line,
//! and counts as the one object it is either way. A job reaches `COMPLETED` /
//! `INGESTION_COMPLETE` once it has read its source, and `FAILED` with the source failure code
//! the object store ANSWERED when the source cannot be read at all. Every document a count
//! claims is a document a client reads back out of the domain's own data plane, under the
//! object's own key, with its bytes unchanged.
//!
//! The rows differ along what the ingestion READS: an object holding one JSON document, an
//! object holding several of them one per line, one that holds no document at all, a source
//! narrowed by a key prefix and one that is not, a bucket named by name and one named by ARN,
//! a bucket the object store holds nothing under, and the objects a stream's one-time initial
//! scan takes in beside the object a notification names afterwards.
//!
//! Amazon S3 and Amazon SQS are mounted beside this service on ONE shared engine
//! ([`Emulator::with_ingestion_sources`]), because an ingestion reaches both while it runs:
//! the objects are read through Amazon S3's own operations and a stream's notifications arrive
//! on the queue Amazon SQS serves. The control-plane harness comes from
//! [`super::domain_lifecycle`], the data-plane reads from [`super::domain_rest_data_plane`] and
//! the queue client from [`super::alerting_monitors`]; this suite adds no second copy of any of
//! them. What the CONTROL plane of an ingestion answers — its records, its refusals, its paging
//! and the clock-owed statuses of a release and a cancellation — is
//! [`super::ingestion_streams_and_jobs`]'s and is not repeated here.
//!
//! Every wait is a poll for the CONDITION the ingestion owes; nothing here asserts how long a
//! step took.

use serde_json::{json, Value};

use super::alerting_monitors::sqs;
use super::domain_lifecycle::{poll_until, settled_domain, Emulator, PREFIX, REGION};
use super::domain_rest_data_plane::rest_prefixed;

/// The role an ingestion stream assumes to read its source, in the form `RoleArn`'s own
/// pattern declares.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/OpenSearchIngestionRole",
        ::engine::emulator_account_id()
    )
}

/// Create a domain and wait for the CONDITION an ingestion needs — the domain reporting itself
/// created with nothing in flight — since an ingestion indexes into that domain's cluster.
async fn provisioned_domain(emulator: &Emulator, name: &str) {
    let created = emulator.create(json!({ "DomainName": name })).await;
    assert_eq!(
        created.status, 200,
        "setup CreateDomain({name:?}): expected 200, got {} with {:?}",
        created.status, created.body
    );
    settled_domain(emulator, name).await;
}

/// The `S3` statistics an ingestion reports: discovered, ingested, failed.
fn counters(detail: &Value) -> (i64, i64, i64) {
    let s3 = &detail["Statistics"]["S3"];
    (
        s3["ObjectsDiscovered"].as_i64().unwrap_or(-1),
        s3["ObjectsIngested"].as_i64().unwrap_or(-1),
        s3["ObjectsFailed"].as_i64().unwrap_or(-1),
    )
}

/// The `IngestionJobDetail` `GetIngestionJob` reports for `id`.
async fn job_detail(emulator: &Emulator, domain: &str, id: &str) -> Value {
    let read = emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionJob/{id}"),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case GetIngestionJob({id:?}): expected 200, got {} with {:?}",
        read.status, read.body
    );
    read.body["IngestionJobDetail"].clone()
}

/// The `IngestionStreamDetail` `GetIngestionStream` reports for `id`.
async fn stream_detail(emulator: &Emulator, domain: &str, id: &str) -> Value {
    let read = emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionStream/{id}"),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case GetIngestionStream({id:?}): expected 200, got {} with {:?}",
        read.status, read.body
    );
    read.body["IngestionStreamDetail"].clone()
}

/// Wait until the job reports `status`, then answer the detail a read sees.
async fn job_in_status(emulator: &Emulator, domain: &str, id: &str, status: &str) -> Value {
    let case = format!("the job {id} reaching {status}");
    poll_until(&case, || async {
        job_detail(emulator, domain, id).await["Status"].as_str() == Some(status)
    })
    .await;
    job_detail(emulator, domain, id).await
}

/// Wait until the stream has accounted for at least `ingested` objects, then answer the detail
/// a read sees.
async fn stream_with_ingested(emulator: &Emulator, domain: &str, id: &str, ingested: i64) -> Value {
    let case = format!("the stream {id} accounting for {ingested} ingested objects");
    poll_until(&case, || async {
        counters(&stream_detail(emulator, domain, id).await).1 >= ingested
    })
    .await;
    stream_detail(emulator, domain, id).await
}

/// One document of a domain's index as its own data plane serves it.
async fn read_document(
    emulator: &Emulator,
    domain: &str,
    index: &str,
    id: &str,
) -> super::domain_lifecycle::Answer {
    rest_prefixed(emulator, domain, "GET", &format!("/{index}/_doc/{id}"), None).await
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

/// The rows, spanning the forms an object carries documents in, an object that carries none, a
/// source narrowed by a key prefix, and a bucket named by ARN.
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
/// prefix admitted — one ingested for each whose documents the index took, one failed for each
/// it did not, recorded in the failure index the create named — and every document it ingested
/// is served by the domain's own data plane under the key it came from.
#[tokio::test]
async fn a_bulk_ingestion_job_indexes_the_objects_of_its_amazon_s3_source() {
    let emulator = Emulator::with_ingestion_sources();
    let domain = "ingested";
    provisioned_domain(&emulator, domain).await;

    for row in rows() {
        for (key, body) in &row.objects {
            emulator.given_object(row.bucket, key, body);
        }
        let failure_index = format!("{}-failures", row.index);
        let mut source = json!({ "Bucket": row.named });
        if let Some(prefix) = row.key_prefix {
            source["KeyPrefix"] = json!(prefix);
        }
        let created = emulator
            .call(
                "POST",
                &format!("{PREFIX}/opensearch/domain/{domain}/ingestionJob"),
                Some(json!({
                    "IngestionJobName": format!("job-{}", row.index),
                    "IndexName": row.index,
                    "FailureIndexName": &failure_index,
                    "Source": { "S3": source },
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {}: expected 200 from CreateIngestionJob, got {} with {:?}",
            row.case, created.status, created.body
        );
        let id = created.body["IngestionJobDetail"]["IngestionJobId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: expected the created job's id, got {:?}",
                    row.case, created.body
                )
            })
            .to_string();

        // The job runs and then completes, which is the condition polled for: a one-time bulk
        // ingestion scans its source, indexes the documents it finds, and then completes.
        let detail = job_in_status(&emulator, domain, &id, "COMPLETED").await;
        assert_eq!(
            detail["State"].as_str(),
            Some("INGESTION_COMPLETE"),
            "case {}: expected the state a finished ingestion rests in, got {detail:?}",
            row.case
        );
        assert_eq!(
            counters(&detail),
            row.counted,
            "case {}: expected (discovered, ingested, failed) == {:?}, got {detail:?}",
            row.case,
            row.counted
        );

        for (document_id, expected) in &row.documents {
            let answer = read_document(&emulator, domain, row.index, document_id).await;
            assert_eq!(
                answer.status, 200,
                "case {}: expected the domain to serve the document {document_id}, got {} with \
                 {:?}",
                row.case, answer.status, answer.body
            );
            assert_eq!(
                &answer.body["_source"],
                expected,
                "case {}: expected the document's source to be the object's own bytes, got {:?}",
                row.case,
                answer.body
            );
        }
        for document_id in &row.absent {
            let answer = read_document(&emulator, domain, row.index, document_id).await;
            assert_ne!(
                answer.status, 200,
                "case {}: expected the index to hold no document {document_id}, got {:?}",
                row.case, answer.body
            );
        }
        for key in &row.failures {
            let answer = read_document(&emulator, domain, &failure_index, key).await;
            assert_eq!(
                answer.status, 200,
                "case {}: expected the failure index to record {key}, got {} with {:?}",
                row.case, answer.status, answer.body
            );
            assert_eq!(
                answer.body["_source"]["objectKey"],
                json!(key),
                "case {}: expected the failure record to name the object it is about, got {:?}",
                row.case,
                answer.body
            );
        }
    }
}

/// RULE: a job whose source the object store answers it holds nothing under reaches `FAILED`
/// with the source failure code that answer establishes, having accounted for nothing.
#[tokio::test]
async fn an_ingestion_job_whose_source_is_not_there_fails_with_the_answered_code() {
    let emulator = Emulator::with_ingestion_sources();
    let domain = "ingest-absent";
    provisioned_domain(&emulator, domain).await;

    let created = emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionJob"),
            Some(json!({
                "IngestionJobName": "absent-source",
                "IndexName": "orders",
                "Source": { "S3": { "Bucket": "no-such-ingestion-bucket" } },
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case the job over an absent source: expected 200 from CreateIngestionJob, got {} with \
         {:?}",
        created.status, created.body
    );
    let id = created.body["IngestionJobDetail"]["IngestionJobId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case the job over an absent source: expected the created job's id, got {:?}",
                created.body
            )
        })
        .to_string();

    let detail = job_in_status(&emulator, domain, &id, "FAILED").await;
    assert_eq!(
        detail["State"].as_str(),
        Some("FAILED"),
        "case the absent source: expected the failed processing state, got {detail:?}"
    );
    assert_eq!(
        detail["FailureReasons"]
            .as_array()
            .and_then(|reasons| reasons.first())
            .and_then(|reason| reason["Code"].as_str()),
        Some("SOURCE_RESOURCE_NOT_FOUND"),
        "case the absent source: expected the code the object store's own answer establishes, got \
         {detail:?}"
    );
    assert_eq!(
        counters(&detail),
        (0, 0, 0),
        "case the absent source: a job that read nothing counts nothing, got {detail:?}"
    );
    let answer = read_document(&emulator, domain, "orders", "anything").await;
    assert_ne!(
        answer.status, 200,
        "case the absent source: expected it to index nothing, got {:?}",
        answer.body
    );
}

/// RULE: an ingestion stream takes in the objects its buckets ALREADY hold where their
/// configuration asks for a one-time scan, and then the objects the Amazon S3 event
/// notifications its queue delivers name — accounting for each of them and taking each
/// processed notification off the queue.
#[tokio::test]
async fn an_ingestion_stream_takes_in_its_initial_scan_and_then_its_notifications() {
    let emulator = Emulator::with_ingestion_sources();
    let domain = "ingest-stream";
    provisioned_domain(&emulator, domain).await;

    let bucket = "opensearch-stream-source";
    emulator.given_object(bucket, "event-1.json", r#"{"sku":"staged-1"}"#);
    emulator.given_object(bucket, "event-2.json", r#"{"sku":"staged-2"}"#);

    // A second bucket, which declines the initial scan: what it already holds is not taken in,
    // which is what `InitialScan` DISABLED asks for.
    let unscanned = "opensearch-stream-unscanned";
    emulator.given_object(unscanned, "ignored.json", r#"{"sku":"ignored"}"#);

    let queue_name = "opensearch-stream-events";
    let queue = sqs(&emulator)
        .create_queue()
        .queue_name(queue_name)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: CreateQueue({queue_name}) failed: {error:?}"));
    let queue_url = queue
        .queue_url()
        .unwrap_or_else(|| panic!("setup: CreateQueue({queue_name}) answered no queue url"))
        .to_string();
    let queue_arn = format!(
        "arn:aws:sqs:{REGION}:{}:{queue_name}",
        ::engine::emulator_account_id()
    );

    let created = emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain/{domain}/ingestionStream"),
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
    assert_eq!(
        created.status, 200,
        "case the stream: expected 200 from CreateIngestionStream, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["IngestionStreamDetail"]["IngestionStreamId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case the stream: expected the created stream's id, got {:?}",
                created.body
            )
        })
        .to_string();

    // The one-time scan of the objects the ENABLED bucket already holds.
    let detail = stream_with_ingested(&emulator, domain, &id, 2).await;
    assert_eq!(
        detail["Status"].as_str(),
        Some("ACTIVE"),
        "case the initial scan: a provisioned stream is the status it runs in, got {detail:?}"
    );
    assert_eq!(
        counters(&detail),
        (2, 2, 0),
        "case the initial scan: expected the two objects the bucket held, got {detail:?}"
    );
    for key in ["event-1.json", "event-2.json"] {
        let answer = read_document(&emulator, domain, "events", key).await;
        assert_eq!(
            answer.status, 200,
            "case the scanned document of {key}: expected the domain to serve it, got {} with {:?}",
            answer.status, answer.body
        );
    }
    let answer = read_document(&emulator, domain, "events", "ignored.json").await;
    assert_ne!(
        answer.status, 200,
        "case the bucket that declined the scan: expected what it already held not to be taken \
         in, got {:?}",
        answer.body
    );

    // ... and then the notifications: a new object, and the Amazon S3 event notification that
    // names it delivered to the stream's queue.
    emulator.given_object(bucket, "event-3.json", r#"{"sku":"notified-3"}"#);
    let notification = json!({
        "Records": [{
            "eventName": "ObjectCreated:Put",
            "s3": {
                "bucket": { "name": bucket },
                "object": { "key": "event-3.json" },
            },
        }],
    });
    sqs(&emulator)
        .send_message()
        .queue_url(&queue_url)
        .message_body(notification.to_string())
        .send()
        .await
        .unwrap_or_else(|error| panic!("case the notification: SendMessage failed: {error:?}"));

    let detail = stream_with_ingested(&emulator, domain, &id, 3).await;
    assert_eq!(
        counters(&detail),
        (3, 3, 0),
        "case the notified object: expected the stream to account for it beside the scanned ones, \
         got {detail:?}"
    );
    let answer = read_document(&emulator, domain, "events", "event-3.json").await;
    assert_eq!(
        answer.status, 200,
        "case the notified document: expected the domain to serve it, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["_source"],
        json!({ "sku": "notified-3" }),
        "case the notified document: expected the object's own bytes, got {:?}",
        answer.body
    );

    // The notification was taken OFF the queue: a consumer that has processed a message deletes
    // it, so nothing is left to deliver again.
    poll_until("the notification taken off the queue", || async {
        let read = sqs(&emulator)
            .get_queue_attributes()
            .queue_url(&queue_url)
            .attribute_names(::aws_sdk_sqs::types::QueueAttributeName::ApproximateNumberOfMessages)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case the drained queue: read failed: {error:?}"));
        read.attributes()
            .and_then(|attributes| {
                attributes.get(&::aws_sdk_sqs::types::QueueAttributeName::ApproximateNumberOfMessages)
            })
            .map(String::as_str)
            == Some("0")
    })
    .await;
}
