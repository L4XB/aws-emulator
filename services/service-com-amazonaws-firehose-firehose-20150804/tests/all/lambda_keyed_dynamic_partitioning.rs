// SPDX-License-Identifier: CC0-1.0

//! Dynamic partitioning on the keys a LAMBDA data transformation returns, end to end.
//!
//! The rule under test: a record delivered by a destination that partitions dynamically is
//! written under the object key its OWN partition keys expand to, and the keys a Lambda data
//! transformation returns beside a record — the `partitionKeys` of that answer entry's
//! `metadata` object — are the values the destination's `!{partitionKeyFromLambda:<name>}`
//! expressions are expanded from. So records of one buffer whose returned keys differ land
//! under different prefixes, records sharing them land in one object, and a record the
//! transformation returned no usable value for a named key for is not delivered under the data
//! prefix at all: it goes to the destination's `ErrorOutputPrefix` as a record whose partition
//! keys could not be determined. The two partition-key namespaces are looked up APART — a
//! `partitionKeyFromQuery` name is answered by the `MetadataExtractionQuery` and a
//! `partitionKeyFromLambda` name by the transformation — so neither stands in for the other,
//! and a returned key the prefix names no expression for opens no partition of its own.
//!
//! Only an end-to-end run can pin this: the function is served by this same emulator's Lambda,
//! so the keys Firehose partitions by are the ones a real handler returned for a real record,
//! and the delivered objects are read back out of Amazon S3 over its own wire.
//!
//! The rows differ along what the rule generalises over: how many distinct values the returned
//! key takes, how many records fall in one partition, how many keys the prefix names, the type
//! of the returned value, a returned key the prefix does not name, a record with no usable key
//! at all, and whether a query key is derived beside the transformation's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::delivery_stream_lifecycle::{REGION, ROLE_ARN};
use crate::lambda_transform_delivery::package;

/// The endpoint every request here reaches the emulator on.
const HOST: &str = "127.0.0.1:9297";

/// The bucket every row's destination delivers to.
const BUCKET: &str = "firehose-lambda-keyed-sink";

/// `BucketARN` of [`BUCKET`], in the form that member's pattern requires.
const BUCKET_ARN: &str = "arn:aws:s3:::firehose-lambda-keyed-sink";

/// The function every row's processing names, and the module and attribute its deployment
/// package carries the handler as.
const FUNCTION: &str = "firehose-partition-key-transform";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The runtime the deployment package below is written for.
const RUNTIME: &str = "python3.12";

/// The function's own execution role, satisfying the model's `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// How long one invocation of that function is given, as its `Timeout`.
const FUNCTION_TIMEOUT: u64 = 20;

/// How long an outcome is waited for before a row fails: far longer than the emulator's own
/// delivery span, so a loaded machine does not fail a row the clock would have served. It
/// bounds nothing a row measures — every wait is for a CONDITION — it only ends a wait that
/// would never end.
const DEADLINE: Duration = Duration::from_secs(90);

/// How often an outcome is polled for while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The `firehose:error-output-type` a record whose partition keys could not be determined is
/// written under, and the `errorCode` its document names.
const EXTRACTION_FAILED_OUTPUT_TYPE: &str = "metadata-extraction-failed";
const EXTRACTION_FAILED_CODE: &str = "DynamicPartitioning.MetadataExtractionFailed";

/// The handler every row's destination names.
///
/// It is the transformation the scenario describes: each record is returned as it was, with the
/// partition keys the record's own document names returned beside it in `metadata.partitionKeys`
/// — so what a row observes is the keys Firehose read off a real answer. A record whose document
/// names none is returned with no metadata at all, which is a record the transformation derived
/// no key for.
const HANDLER_SOURCE: &str = r#"
import base64
import json


def lambda_handler(event, context):
    answered = []
    for record in event["records"]:
        payload = base64.b64decode(record["data"])
        entry = {
            "recordId": record["recordId"],
            "result": "Ok",
            "data": base64.b64encode(payload).decode("utf-8"),
        }
        document = json.loads(payload.decode("utf-8"))
        keys = document.get("keys")
        if keys is not None:
            entry["metadata"] = {"partitionKeys": keys}
        answered.append(entry)
    return {"records": answered}
"#;

// ---------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------

/// One row: a stream of its own, the prefix its objects are named by, the records it puts and
/// where each of them is expected to land.
struct Row {
    case: &'static str,
    /// The `Prefix` the destination names its delivered objects with, under the row's own
    /// segment of the bucket.
    prefix: &'static str,
    /// The `MetadataExtractionQuery` of a `MetadataExtraction` processor beside the
    /// transformation, for a row whose prefix also names a query key.
    query: Option<&'static str>,
    /// The records the producer puts, in arrival order, each the JSON document the function
    /// reads its partition keys out of.
    records: Vec<&'static str>,
    /// The objects the delivery writes: the directory under the row's segment, with the records
    /// that object holds in arrival order.
    delivered: Vec<(&'static str, Vec<&'static str>)>,
    /// The records the delivery writes to the error output instead, in arrival order.
    failed: Vec<&'static str>,
}

impl Row {
    /// The `Prefix` this row's destination configures.
    fn configured_prefix(&self) -> String {
        format!("{}/{}", self.case, self.prefix)
    }

    /// The `ErrorOutputPrefix` it configures, before expansion.
    fn configured_error_prefix(&self) -> String {
        format!("{}/err/!{{firehose:error-output-type}}/", self.case)
    }

    /// That prefix with the output type of a record whose partition keys could not be
    /// determined expanded.
    fn error_directory(&self) -> String {
        format!("{}/err/{EXTRACTION_FAILED_OUTPUT_TYPE}/", self.case)
    }

    /// The directory each delivered object of this row sits in, under the row's own segment.
    fn delivered_directory(&self, partition: &str) -> String {
        format!("{}/{partition}", self.case)
    }

    /// Every directory this row's delivery writes an object under.
    fn expected_directories(&self) -> BTreeSet<String> {
        let mut directories: BTreeSet<String> = self
            .delivered
            .iter()
            .map(|(partition, _)| self.delivered_directory(partition))
            .collect();
        if !self.failed.is_empty() {
            directories.insert(self.error_directory());
        }
        directories
    }
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one-returned-key-per-record",
            prefix: "tenant=!{partitionKeyFromLambda:tenant}/",
            query: None,
            records: vec![
                r#"{"keys":{"tenant":"acme"},"body":"acme-one"}"#,
                r#"{"keys":{"tenant":"globex"},"body":"globex-one"}"#,
                // A second record of a partition already open joins that object.
                r#"{"keys":{"tenant":"acme"},"body":"acme-two"}"#,
            ],
            delivered: vec![
                (
                    "tenant=acme/",
                    vec![
                        r#"{"keys":{"tenant":"acme"},"body":"acme-one"}"#,
                        r#"{"keys":{"tenant":"acme"},"body":"acme-two"}"#,
                    ],
                ),
                (
                    "tenant=globex/",
                    vec![r#"{"keys":{"tenant":"globex"},"body":"globex-one"}"#],
                ),
            ],
            failed: Vec::new(),
        },
        Row {
            case: "two-returned-keys-name-one-partition",
            prefix: "t=!{partitionKeyFromLambda:tenant}/e=!{partitionKeyFromLambda:event}/",
            query: None,
            records: vec![
                r#"{"keys":{"tenant":"acme","event":"click"},"body":"c"}"#,
                r#"{"keys":{"tenant":"acme","event":"view"},"body":"v"}"#,
            ],
            delivered: vec![
                (
                    "t=acme/e=click/",
                    vec![r#"{"keys":{"tenant":"acme","event":"click"},"body":"c"}"#],
                ),
                (
                    "t=acme/e=view/",
                    vec![r#"{"keys":{"tenant":"acme","event":"view"},"body":"v"}"#],
                ),
            ],
            failed: Vec::new(),
        },
        Row {
            // A key the prefix names no expression for places no object of its own: these two
            // records are one partition, however much the rest of their returned keys differ.
            case: "a-returned-key-the-prefix-does-not-name",
            prefix: "tenant=!{partitionKeyFromLambda:tenant}/",
            query: None,
            records: vec![
                r#"{"keys":{"tenant":"acme","region":"eu"},"body":"eu"}"#,
                r#"{"keys":{"tenant":"acme","region":"us"},"body":"us"}"#,
            ],
            delivered: vec![(
                "tenant=acme/",
                vec![
                    r#"{"keys":{"tenant":"acme","region":"eu"},"body":"eu"}"#,
                    r#"{"keys":{"tenant":"acme","region":"us"},"body":"us"}"#,
                ],
            )],
            failed: Vec::new(),
        },
        Row {
            // A returned value that is not text is carried as the text a prefix holds it as.
            case: "a-returned-key-that-is-not-text",
            prefix: "shard=!{partitionKeyFromLambda:shard}/",
            query: None,
            records: vec![
                r#"{"keys":{"shard":7},"body":"seven"}"#,
                r#"{"keys":{"shard":true},"body":"flag"}"#,
            ],
            delivered: vec![
                (
                    "shard=7/",
                    vec![r#"{"keys":{"shard":7},"body":"seven"}"#],
                ),
                (
                    "shard=true/",
                    vec![r#"{"keys":{"shard":true},"body":"flag"}"#],
                ),
            ],
            failed: Vec::new(),
        },
        Row {
            // The records the transformation returned no usable value for the named key for:
            // one with no metadata at all, and one whose value is not a value a prefix can
            // carry. Neither is delivered under the data prefix.
            case: "records-with-no-usable-returned-key",
            prefix: "tenant=!{partitionKeyFromLambda:tenant}/",
            query: None,
            records: vec![
                r#"{"keys":{"tenant":"acme"},"body":"keyed"}"#,
                r#"{"body":"no-keys-at-all"}"#,
                r#"{"keys":{"tenant":{"nested":true}},"body":"nested-key"}"#,
                r#"{"keys":{"other":"value"},"body":"another-key"}"#,
            ],
            delivered: vec![(
                "tenant=acme/",
                vec![r#"{"keys":{"tenant":"acme"},"body":"keyed"}"#],
            )],
            failed: vec![
                r#"{"body":"no-keys-at-all"}"#,
                r#"{"keys":{"tenant":{"nested":true}},"body":"nested-key"}"#,
                r#"{"keys":{"other":"value"},"body":"another-key"}"#,
            ],
        },
        Row {
            // Both namespaces at once: the query answers its own name and the transformation
            // answers its own, so one prefix carries a key from each.
            case: "a-query-key-beside-a-returned-key",
            prefix: "d=!{partitionKeyFromQuery:dept}/t=!{partitionKeyFromLambda:tenant}/",
            query: Some("{dept:.dept}"),
            records: vec![
                r#"{"dept":"sales","keys":{"tenant":"acme"},"body":"s"}"#,
                r#"{"dept":"eng","keys":{"tenant":"acme"},"body":"e"}"#,
            ],
            delivered: vec![
                (
                    "d=eng/t=acme/",
                    vec![r#"{"dept":"eng","keys":{"tenant":"acme"},"body":"e"}"#],
                ),
                (
                    "d=sales/t=acme/",
                    vec![r#"{"dept":"sales","keys":{"tenant":"acme"},"body":"s"}"#],
                ),
            ],
            failed: Vec::new(),
        },
        Row {
            // The namespaces do not stand in for each other: a prefix asking the QUERY for a
            // name the transformation returned is a prefix nothing derived a value for.
            case: "a-returned-key-does-not-answer-the-query-namespace",
            prefix: "tenant=!{partitionKeyFromQuery:tenant}/",
            query: Some("{dept:.dept}"),
            records: vec![r#"{"dept":"sales","keys":{"tenant":"acme"},"body":"q"}"#],
            delivered: Vec::new(),
            failed: vec![r#"{"dept":"sales","keys":{"tenant":"acme"},"body":"q"}"#],
        },
    ]
}

// ---------------------------------------------------------------------------
// The emulator
// ---------------------------------------------------------------------------

/// Firehose, Lambda and Amazon S3 on ONE shared engine, exactly as the router mounts them.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router }
    }

    /// Dispatch one request as it arrives on the wire, answering its status and body.
    async fn send(
        &self,
        service: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, bytes::Bytes) {
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{HOST}{path}"))
            .header("host", HOST)
            .header("authorization", authorization(service));
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::from(body))
            .expect("the request builds");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, response.body().clone())
    }

    /// One Firehose `awsJson1_1` operation that must succeed.
    async fn firehose_ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, answered) = self
            .send(
                "firehose",
                "POST",
                "/",
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("Firehose_20150804.{operation}")),
                ],
                serde_json::to_vec(&body).expect("the request body serializes"),
            )
            .await;
        let text = String::from_utf8_lossy(&answered).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must succeed, got {status} {text}"
        );
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    /// One Lambda `restJson1` control-plane call, answering its status and JSON body.
    async fn lambda(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("the request body serializes"))
            .unwrap_or_default();
        let (status, answered) = self
            .send(
                "lambda",
                method,
                path,
                &[("content-type", "application/json")],
                payload,
            )
            .await;
        let text = String::from_utf8_lossy(&answered).to_string();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// `PUT /<bucket>` — Amazon S3's `CreateBucket`, so the destination exists.
    async fn create_bucket(&self) {
        let (status, body) = self
            .send(
                "s3",
                "PUT",
                &format!("/{BUCKET}"),
                &[],
                format!(
                    "<CreateBucketConfiguration \
                     xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                     <LocationConstraint>{REGION}</LocationConstraint>\
                     </CreateBucketConfiguration>"
                )
                .into_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "setup: the destination bucket must be created, got {status} {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// Every key the bucket holds under `prefix`, read through `ListObjectsV2`.
    async fn keys_under(&self, case: &str, prefix: &str) -> Vec<String> {
        let (status, body) = self
            .send(
                "s3",
                "GET",
                &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
                &[],
                Vec::new(),
            )
            .await;
        let text = String::from_utf8_lossy(&body).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: listing {prefix:?} must succeed, got {status} {text}"
        );
        let mut keys = keys_of(&text);
        keys.sort();
        keys
    }

    /// The bytes the bucket holds at `key`, read through `GetObject`.
    async fn object(&self, case: &str, key: &str) -> Vec<u8> {
        let (status, body) = self
            .send("s3", "GET", &format!("/{BUCKET}/{key}"), &[], Vec::new())
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: reading {key:?} must succeed, got {status} {}",
            String::from_utf8_lossy(&body)
        );
        body.to_vec()
    }

    /// The objects this row's segment of the bucket holds, by the directory they sit in.
    ///
    /// The directories are read off the KEYS rather than listed with a delimiter, because a
    /// partition directory carries the `=` of the prefix expression it came from.
    async fn directories(&self, row: &Row) -> BTreeMap<String, Vec<String>> {
        let mut held: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for key in self.keys_under(row.case, &format!("{}/", row.case)).await {
            let directory = key
                .rfind('/')
                .map(|at| key[..=at].to_string())
                .unwrap_or_default();
            held.entry(directory).or_default().push(key);
        }
        held
    }

    /// Wait until this row's segment holds an object under every directory the row expects,
    /// and answer them. The wait is for that CONDITION and not for a span, so a slow and a
    /// fast host read the same.
    async fn wait_for_directories(&self, row: &Row) -> BTreeMap<String, Vec<String>> {
        let wanted = row.expected_directories();
        let deadline = Instant::now() + DEADLINE;
        loop {
            let held = self.directories(row).await;
            let seen: BTreeSet<String> = held.keys().cloned().collect();
            if wanted.iter().all(|directory| seen.contains(directory)) {
                return held;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected an object under each of {wanted:?} within {DEADLINE:?}, got \
                 {seen:?}",
                row.case
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A SigV4 `Authorization` header whose credential scope names `service` — the routing key the
/// router claims a request by. Neither the key id nor the signature is a credential: this
/// harness turns request authentication off, so nothing here is verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// Every `<Key>` of a `ListObjectsV2` answer, read with an XML reader rather than by slicing
/// the body.
fn keys_of(document: &str) -> Vec<String> {
    let mut reader = quick_xml::Reader::from_str(document);
    let mut keys = Vec::new();
    let mut inside = false;
    let mut current = String::new();
    loop {
        match reader
            .read_event()
            .unwrap_or_else(|error| panic!("the listing must be well-formed XML: {error}"))
        {
            quick_xml::events::Event::Start(start) => {
                inside = start.name().as_ref() == b"Key";
                current.clear();
            }
            quick_xml::events::Event::Text(text) if inside => {
                current.push_str(&text.xml10_content().unwrap_or_default());
            }
            quick_xml::events::Event::End(end) => {
                if end.name().as_ref() == b"Key" {
                    keys.push(current.clone());
                }
                inside = false;
                current.clear();
            }
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }
    keys
}

/// Create the function every row's processing names, wait until Lambda reports it `Active` and
/// answer the ARN Lambda minted for it.
async fn given_transform(emulator: &Emulator) -> String {
    let (status, created) = emulator
        .lambda(
            "POST",
            "/2015-03-31/functions",
            Some(json!({
                "FunctionName": FUNCTION,
                "Role": EXECUTION_ROLE,
                "Runtime": RUNTIME,
                "Handler": HANDLER,
                "Timeout": FUNCTION_TIMEOUT,
                "Code": {
                    "ZipFile": aws_smithy_types::base64::encode(package(HANDLER_SOURCE)),
                },
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "setup: CreateFunction must succeed, got {status} {created}"
    );
    let function_arn = created
        .get("FunctionArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup: the create must answer a FunctionArn, got {created}"))
        .to_string();

    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, reported) = emulator
            .lambda(
                "GET",
                &format!("/2015-03-31/functions/{FUNCTION}/configuration"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: GetFunctionConfiguration must succeed, got {status} {reported}"
        );
        if reported.get("State").and_then(Value::as_str) == Some("Active") {
            return function_arn;
        }
        assert!(
            Instant::now() < deadline,
            "setup: Lambda never reported {FUNCTION} Active within {DEADLINE:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until Firehose reports `stream` `ACTIVE`, which is when it takes a put: the create
/// leaves it `CREATING` and the clock settles it.
async fn await_active(emulator: &Emulator, stream: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = emulator
            .firehose_ok(
                stream,
                "DescribeDeliveryStream",
                json!({ "DeliveryStreamName": stream }),
            )
            .await;
        if described["DeliveryStreamDescription"]["DeliveryStreamStatus"].as_str()
            == Some("ACTIVE")
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {stream:?}: the stream must become ACTIVE within {DEADLINE:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The destination configuration of `row`: the one bucket, under the row's own prefixes, with
/// dynamic partitioning enabled and the data processing that hands every record to the function
/// — beside the `AppendDelimiterToRecord` processor, so the records of one delivered object are
/// told apart by the new line that processor adds, and beside the `MetadataExtraction` processor
/// for a row whose prefix also names a query key.
fn destination(row: &Row, function_arn: &str) -> Value {
    let mut processors = vec![
        json!({
            "Type": "Lambda",
            "Parameters": [
                { "ParameterName": "LambdaArn", "ParameterValue": function_arn },
            ],
        }),
        json!({ "Type": "AppendDelimiterToRecord" }),
    ];
    if let Some(query) = row.query {
        processors.push(json!({
            "Type": "MetadataExtraction",
            "Parameters": [
                { "ParameterName": "MetadataExtractionQuery", "ParameterValue": query },
                { "ParameterName": "JsonParsingEngine", "ParameterValue": "JQ-1.6" },
            ],
        }));
    }
    json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": BUCKET_ARN,
        "Prefix": row.configured_prefix(),
        "ErrorOutputPrefix": row.configured_error_prefix(),
        // The floors dynamic partitioning raises both hints to: a create carrying less is
        // refused. A buffer the destination TRANSFORMS is held for the span this emulator
        // chooses for one, so the row waits for the delivery and not for that minute.
        "BufferingHints": { "SizeInMBs": 64, "IntervalInSeconds": 60 },
        "CompressionFormat": "UNCOMPRESSED",
        "DynamicPartitioningConfiguration": { "Enabled": true },
        "ProcessingConfiguration": { "Enabled": true, "Processors": processors },
    })
}

/// The error documents an error-output object holds, one per line.
fn error_documents(body: &[u8]) -> Vec<Value> {
    String::from_utf8_lossy(body)
        .lines()
        .map(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap_or_else(|error| panic!("every failed line is a JSON document: {error}"))
        })
        .collect()
}

/// The record one error document carries, decoded from its `rawData`.
fn raw_data(document: &Value) -> String {
    let encoded = document["rawData"]
        .as_str()
        .unwrap_or_else(|| panic!("an error document carries its record as rawData: {document}"));
    String::from_utf8_lossy(
        &aws_smithy_types::base64::decode(encoded)
            .unwrap_or_else(|error| panic!("rawData is base64: {error}")),
    )
    .into_owned()
}

#[tokio::test]
async fn a_lambda_transform_returning_partition_keys_names_the_object_each_record_lands_in() {
    let emulator = Emulator::new();
    emulator.create_bucket().await;
    let function_arn = given_transform(&emulator).await;
    let rows = rows();

    // Every row's stream is created first, so the one clock-owed CREATING -> ACTIVE span covers
    // the whole table.
    for row in &rows {
        emulator
            .firehose_ok(
                row.case,
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": row.case,
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration": destination(row, &function_arn),
                }),
            )
            .await;
    }
    for row in &rows {
        await_active(&emulator, row.case).await;
    }

    // Every row's records are put before any outcome is read, so the rows' delivery windows run
    // beside each other rather than one after the other.
    for row in &rows {
        let entries: Vec<Value> = row
            .records
            .iter()
            .map(|record| json!({ "Data": aws_smithy_types::base64::encode(record) }))
            .collect();
        let answered = emulator
            .firehose_ok(
                row.case,
                "PutRecordBatch",
                json!({ "DeliveryStreamName": row.case, "Records": entries }),
            )
            .await;
        assert_eq!(
            answered["FailedPutCount"].as_i64(),
            Some(0),
            "case {:?}: every record of the batch must be accepted, got {answered}",
            row.case
        );
    }

    for row in &rows {
        let case = row.case;
        let held = emulator.wait_for_directories(row).await;

        // One object per partition, carrying exactly the records whose keys name it, in arrival
        // order.
        for (partition, records) in &row.delivered {
            let directory = row.delivered_directory(partition);
            let keys = held
                .get(&directory)
                .unwrap_or_else(|| panic!("case {case:?}: {directory:?} holds an object"));
            assert_eq!(
                keys.len(),
                1,
                "case {case:?}: one buffer writes one object per partition, got {keys:?} under \
                 {directory:?}"
            );
            let body = emulator.object(case, &keys[0]).await;
            let carried = String::from_utf8_lossy(&body).into_owned();
            assert_eq!(
                carried,
                records.join("\n"),
                "case {case:?}: {directory:?} holds the records whose keys name it, got \
                 {carried:?}"
            );
        }

        // The records the transformation returned no usable key for, under the destination's own
        // error output prefix: each carrying its SOURCE bytes and the code that says its
        // partition keys could not be determined.
        if row.failed.is_empty() {
            continue;
        }
        let directory = row.error_directory();
        let keys = held
            .get(&directory)
            .unwrap_or_else(|| panic!("case {case:?}: {directory:?} holds an object"));
        let mut documents = Vec::new();
        for key in keys {
            documents.extend(error_documents(&emulator.object(case, key).await));
        }
        let carried: Vec<String> = documents.iter().map(raw_data).collect();
        let expected: Vec<String> = row.failed.iter().map(|record| (*record).to_string()).collect();
        assert_eq!(
            carried, expected,
            "case {case:?}: the error output carries each unplaced record's own bytes, got \
             {carried:?}"
        );
        for document in &documents {
            assert_eq!(
                document["errorCode"].as_str(),
                Some(EXTRACTION_FAILED_CODE),
                "case {case:?}: the document names why the record was not placed, got {document}"
            );
        }
    }

    // And what must NOT have been written: no row's segment holds an object anywhere but the
    // directories its records' own keys name — a record is never delivered under a prefix with a
    // partition value invented for it.
    for row in &rows {
        let held = emulator.directories(row).await;
        let seen: BTreeSet<String> = held.keys().cloned().collect();
        assert_eq!(
            seen,
            row.expected_directories(),
            "case {:?}: expected objects under exactly the directories the records' keys name, \
             got {seen:?}",
            row.case
        );
    }
}
