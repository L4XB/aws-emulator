// SPDX-License-Identifier: CC0-1.0

//! What a mapping on an Amazon Kinesis data stream RETRIES when records arrive in the shard
//! WHILE it is retrying a batch its function errors on, end to end over the wire with Kinesis,
//! Amazon DynamoDB and IAM mounted beside Lambda on ONE engine.
//!
//! The RULE asserted over the table below: a batch an event source mapping is retrying holds
//! exactly the records the attempt that failed was made with — "Discard records after the
//! specified number of retries" (`MaximumRetryAttempts`) bounds the attempts at THAT batch, so
//! every attempt carries the same records and the records that reached the shard behind them
//! since are no part of it. Giving the batch up therefore reads the shard on from past ITS
//! records alone, so each record written behind it is still delivered, exactly once and in
//! shard order.
//!
//! The records behind the batch are written by the HANDLER itself, on the first attempt and
//! before it refuses the batch: they are in the shard before the attempt that follows reads it,
//! whatever the mapping's own cadence, so the row establishes its ordering by an effect rather
//! than by a clock.
//!
//! Every attempt is observable because the handler appends one entry per invocation to an item
//! of an audit table before it decides whether to refuse the batch: the entry carries the
//! records it was handed and whether it processed them, so the list is the whole delivery
//! history in order — a retry that absorbed the records written behind the batch leaves a
//! longer entry than the first attempt did, and a mapping that gave those records up with the
//! batch never records them at all.
//!
//! The rows differ along what the rule generalises over: how many retries the mapping allows
//! (one, two), where the record the handler refuses sits in the batch (its head, between
//! healthy siblings), and how many records arrive behind it while it is being retried (one,
//! three).
//!
//! Nothing here waits a span of its own: every wait looks again until what it waits for is
//! there or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_stream_event_source_delivery::{dynamodb, given_table, KEY};
use crate::event_source_mapping_role_access::{allow, given_role, logs_only, KINESIS_READS};
use crate::kinesis_event_source_delivery::{
    get_mapping, given_stream, kinesis, lambda, LOOK_AGAIN, MAPPINGS_URI,
};
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The runtime every function below is created with, and the module and attribute its package
/// exposes its handler as.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long one invocation of this handler is given, as the function's own `Timeout`: well past
/// what an interpreted run needs, because what is under test is the delivery and not how fast
/// an interpreter gets through a handler.
const FUNCTION_TIMEOUT: u64 = 30;

/// The `StartingPosition` that reads the records already sitting in the stream: "Required for
/// Amazon Kinesis and Amazon DynamoDB Stream event sources"
/// (`CreateEventSourceMappingInput$StartingPosition`).
const TRIM_HORIZON: &str = "TRIM_HORIZON";

/// The `BatchSize` every mapping below reads with, well above the records any row puts in the
/// shard — so nothing bounds a batch here but the records that were there when it was read.
const BATCH_SIZE: i64 = 10;

/// The `MaximumRecordAgeInSeconds` every mapping below states — a finite age inside the range
/// the member admits (`-1..604800`), far above the span a row takes, so no record of a row ages
/// out of its batch: what is under test is which records a retry carries.
const MAXIMUM_RECORD_AGE: i64 = 3_600;

/// The `MaximumBatchingWindowInSeconds` every mapping below states: the stream default, which
/// asks for no wait before a batch is handed over.
const BATCHING_WINDOW: i64 = 0;

/// The key the audit item is held under, and the attribute the handler appends its entries to.
/// Neither is read by this emulator: both are the handler's own, passed to it through its
/// environment.
const AUDIT_KEY: &str = "log";
/// See [`AUDIT_KEY`].
const ENTRIES_ATTRIBUTE: &str = "entries";

/// The marker a record carries to be one the handler refuses. Nothing in the emulator reads it:
/// it is read by the handler, out of the record's own data.
const POISON: &str = "poison";

/// The record every row writes LAST, once the records behind the discarded batch have been
/// processed: its own delivery is what proves the ones before it were delivered exactly once,
/// because one shard hands its records over in order.
const SENTINEL: &str = "sentinel-ok";

/// How long a row waits for work the clock owes — a stream and a table settling, a mapping
/// settling, every attempt at a batch being spent, the batch being discarded and the records
/// behind it being delivered.
///
/// A ceiling on PATIENCE, never a span anything counts on: every wait looks again until what it
/// waits for is there or this deadline passes.
const BUDGET: Duration = Duration::from_secs(120);

/// One row: how many retries the mapping allows, which records the batch it gives up on holds,
/// and which records reach the shard behind it while it is being retried.
struct Row {
    case: &'static str,
    /// A name no other row uses, short enough for `FunctionName` and `RoleName`.
    name: &'static str,
    /// The `MaximumRetryAttempts` the mapping states.
    retries: i64,
    /// The data of each record put on the stream BEFORE the mapping is created, in order: one
    /// of them carries [`POISON`], which is what the handler refuses the batch for.
    batch: &'static [&'static str],
    /// The data of each record the HANDLER writes behind that batch, on its first attempt at
    /// it, so those records sit in the shard while the batch is retried.
    behind: &'static [&'static str],
}

impl Row {
    /// How many attempts the batch gets: the first one plus the retries the mapping states.
    fn attempts(&self) -> usize {
        usize::try_from(self.retries).unwrap_or_default() + 1
    }

    /// The whole delivery history the handler must have recorded: every attempt at the batch,
    /// each carrying the SAME records and refused, then ONE delivery of the records that
    /// arrived behind it, then the sentinel behind those — and nothing else, so no retry
    /// absorbed a record written behind the batch and none of those records was given up with
    /// it or delivered twice.
    fn expected_entries(&self) -> Vec<(Vec<String>, bool)> {
        let handed: Vec<String> = self.batch.iter().map(|data| (*data).to_string()).collect();
        let mut expected: Vec<(Vec<String>, bool)> = Vec::new();
        for _ in 0..self.attempts() {
            expected.push((handed.clone(), false));
        }
        expected.push((
            self.behind.iter().map(|data| (*data).to_string()).collect(),
            true,
        ));
        expected.push((vec![SENTINEL.to_string()], true));
        expected
    }
}

/// The rows: each retry count the rule is stated over, each place the refused record can sit in
/// the batch, and one and several records arriving behind it.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one retry, the refused record between healthy siblings, one record behind",
            name: "mid",
            retries: 1,
            batch: &["head-ok", "mid-poison", "tail-ok"],
            behind: &["behind-mid"],
        },
        Row {
            case: "two retries, the refused record at the head, three records behind",
            name: "head",
            retries: 2,
            batch: &["head-poison", "second-ok"],
            behind: &["behind-head-1", "behind-head-2", "behind-head-3"],
        },
    ]
}

/// Lambda, Kinesis, DynamoDB and IAM over ONE shared engine, as `core/router/src/lib.rs`
/// mounts them: the records are put where a client puts them, the role Lambda reads the stream
/// as is the one IAM holds, and the handler's own SDK calls are dispatched back into this same
/// router — so the audit item this suite reads is the item the handler wrote and the records it
/// writes behind the batch reach the shard the mapping polls.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One DynamoDB call that must be served. The credential this harness signs with is the
/// account's own, so these are the audit table OWNER's reads and writes rather than the
/// function's.
async fn dynamodb_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answered) = dynamodb(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DynamoDB {operation} answered {status} {answered}"
    );
    answered
}

/// The audit table the handler appends its entries to, seeded with the one item it updates and
/// an empty list in it; answers the ARN DynamoDB persisted for the table.
async fn given_audit_table(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    given_table(router, case, name, None).await;
    let described = dynamodb_ok(router, case, "DescribeTable", &json!({ "TableName": name })).await;
    let arn = described["Table"]["TableArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no TableArn in {described}"))
        .to_string();
    dynamodb_ok(
        router,
        case,
        "PutItem",
        &json!({
            "TableName": name,
            "Item": { KEY: { "S": AUDIT_KEY }, ENTRIES_ATTRIBUTE: { "L": [] } },
        }),
    )
    .await;
    arn
}

/// The handler every row runs: for each invocation it reads the data of every record of the
/// batch it was handed and appends ONE entry naming those records and whether it processed them
/// to the audit item through the SDK the runtime supplies; the FIRST invocation that is about to
/// refuse a batch also puts the row's own records behind it on the stream, so they sit in the
/// shard while the batch is retried; and only then does it raise for a batch holding the marker.
fn handler_source() -> String {
    format!(
        r#"
import base64
import json
import os

import boto3

TABLE = os.environ["AUDIT_TABLE"]
LOG_KEY = os.environ["AUDIT_KEY"]
MARKER = os.environ["POISON_MARKER"]
STREAM = os.environ["BEHIND_STREAM"]
BEHIND = json.loads(os.environ["BEHIND_RECORDS"])
ITEMS = boto3.client("dynamodb")
STREAMS = boto3.client("kinesis")


def lambda_handler(event, context):
    handed = []
    refused = False
    for record in event["Records"]:
        if record["eventSource"] != "aws:kinesis":
            raise ValueError("eventSource is " + repr(record["eventSource"]))
        text = base64.b64decode(record["kinesis"]["data"]).decode()
        handed.append({{"S": text}})
        if MARKER in text:
            refused = True
    entry = {{"M": {{"batch": {{"L": handed}}, "ok": {{"BOOL": not refused}}}}}}
    recorded = ITEMS.update_item(
        TableName=TABLE,
        Key={{"{KEY}": {{"S": LOG_KEY}}}},
        UpdateExpression="SET {ENTRIES_ATTRIBUTE} = list_append({ENTRIES_ATTRIBUTE}, :entry)",
        ExpressionAttributeValues={{":entry": {{"L": [entry]}}}},
        ReturnValues="UPDATED_NEW",
    )
    attempt = len(recorded["Attributes"]["{ENTRIES_ATTRIBUTE}"]["L"])
    if refused and attempt == 1:
        for text in BEHIND:
            STREAMS.put_record(
                StreamName=STREAM,
                Data=text.encode("utf-8"),
                PartitionKey=text,
            )
    if refused:
        raise RuntimeError("the handler cannot process " + json.dumps(handed))
    return {{"processed": len(handed)}}
"#
    )
}

/// A function whose package RUNS [`handler_source`], running as `role_arn` and told through its
/// environment which item to append its entries to and which records to put behind the batch it
/// refuses, waited out to `Active`.
async fn given_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    table: &str,
    stream: &str,
    behind: &[&str],
) {
    let (status, created) = lambda(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Environment": {
                "Variables": {
                    "AUDIT_TABLE": table,
                    "AUDIT_KEY": AUDIT_KEY,
                    "POISON_MARKER": POISON,
                    "BEHIND_STREAM": stream,
                    "BEHIND_RECORDS": json!(behind).to_string(),
                },
            },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&handler_source())),
            },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateFunction answered {status} {created}"
    );
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, read) = lambda(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetFunctionConfiguration answered {status} {read}"
        );
        if read["State"] == json!("Active") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the function never became Active: {read}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Put one record per entry of `data` on the stream `stream` names, as ONE `PutRecords` call.
async fn put_records(router: &MultiServiceRouter, case: &str, stream: &str, data: &[&str]) {
    let records: Vec<Value> = data
        .iter()
        .map(|text| {
            json!({
                "Data": base64::engine::general_purpose::STANDARD.encode(text.as_bytes()),
                "PartitionKey": *text,
            })
        })
        .collect();
    let (status, written) = kinesis(
        router,
        "PutRecords",
        &json!({ "StreamName": stream, "Records": records }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRecords answered {status} {written}"
    );
    assert_eq!(
        written["FailedRecordCount"],
        json!(0),
        "case {case:?}: every record must be placed, got {written}"
    );
}

/// The entries the handler has appended to the audit item so far, in order: the records one
/// invocation was handed, and whether that invocation processed them.
async fn recorded_attempts(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
) -> Vec<(Vec<String>, bool)> {
    let read = dynamodb_ok(
        router,
        case,
        "GetItem",
        &json!({
            "TableName": table,
            "Key": { KEY: { "S": AUDIT_KEY } },
            "ConsistentRead": true,
        }),
    )
    .await;
    read["Item"][ENTRIES_ATTRIBUTE]["L"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            let handed: Vec<String> = entry["M"]["batch"]["L"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|value| value["S"].as_str().map(str::to_string))
                .collect();
            let processed = entry["M"]["ok"]["BOOL"].as_bool().unwrap_or(false);
            (handed, processed)
        })
        .collect()
}

/// Wait until the handler has recorded at least `wanted` attempts, answering everything it has
/// recorded — more than `wanted` when more arrived, which is what makes "exactly this many"
/// assertable.
async fn awaited_attempts(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    wanted: usize,
    waiting_for: &str,
) -> Vec<(Vec<String>, bool)> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let recorded = recorded_attempts(router, case, table).await;
        if recorded.len() >= wanted {
            return recorded;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {waiting_for} ({wanted} recorded attempts), got {recorded:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The mapping of `function` onto `stream_arn`, with the row's retry budget and the record age
/// beside it; answers its UUID.
async fn given_mapping(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    stream_arn: &str,
    retries: i64,
) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        MAPPINGS_URI,
        &json!({
            "FunctionName": function,
            "EventSourceArn": stream_arn,
            "StartingPosition": TRIM_HORIZON,
            "BatchSize": BATCH_SIZE,
            "MaximumBatchingWindowInSeconds": BATCHING_WINDOW,
            "BisectBatchOnFunctionError": false,
            "MaximumRetryAttempts": retries,
            "MaximumRecordAgeInSeconds": MAXIMUM_RECORD_AGE,
            "Enabled": true,
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: CreateEventSourceMapping answered {status} {created}"
    );
    let uuid = created["UUID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no UUID in {created}"))
        .to_string();
    // The bounds the mapping was created with are the bounds it reports: a mapping that read
    // them back differently would be bounded by something other than what the row asked for.
    let read = get_mapping(router, case, &uuid).await;
    for (member, expected) in [
        ("MaximumRetryAttempts", json!(retries)),
        ("MaximumRecordAgeInSeconds", json!(MAXIMUM_RECORD_AGE)),
        ("BisectBatchOnFunctionError", json!(false)),
        ("BatchSize", json!(BATCH_SIZE)),
    ] {
        assert_eq!(
            read[member], expected,
            "case {case:?}: expected {member} {expected}, got {read}"
        );
    }
    uuid
}

/// RULE: every attempt a mapping on a Kinesis data stream makes at one batch carries the SAME
/// records — the records the shard held when that batch was read — so a record that reaches the
/// shard while the batch is being retried joins no attempt at it, is not given up with it, and
/// is delivered exactly once, in shard order, once the batch has been discarded.
#[tokio::test]
async fn a_retried_batch_carries_the_records_of_the_attempt_that_failed() {
    for row in rows() {
        let case = row.case;
        let router = emulator();
        let stream = format!("held-stream-{}", row.name);
        let table = format!("held-audit-{}", row.name);
        let function = format!("held-fn-{}", row.name);

        let stream_arn = given_stream(&router, case, &stream, 1).await;
        let table_arn = given_audit_table(&router, case, &table).await;
        // Lambda reads the stream acting as the function's execution role, and the handler
        // appends its entries and puts the records behind the batch as itself: the role carries
        // each of those grants and nothing wider, as a client that wires this pipeline gives it.
        let role = given_role(
            &router,
            case,
            &format!("held-role-{}", row.name),
            Some(json!([
                logs_only(),
                allow("kinesis", &KINESIS_READS, &stream_arn),
                allow("kinesis", &["PutRecord"], &stream_arn),
                allow("dynamodb", &["UpdateItem"], &table_arn),
            ])),
        )
        .await;
        given_function(
            &router, case, &function, &role, &table, &stream, row.behind,
        )
        .await;

        // The batch goes in BEFORE the mapping exists, so the mapping's first read from
        // TRIM_HORIZON takes exactly these records as one batch; the records behind it are put
        // by the handler itself, during the first attempt at that batch.
        put_records(&router, case, &stream, row.batch).await;
        let uuid = given_mapping(&router, case, &function, &stream_arn, row.retries).await;

        // Every attempt the budget allows, and no more: each one was handed the same records —
        // the ones the batch was read with, never the ones that arrived behind it — and refused
        // them.
        let spent = awaited_attempts(
            &router,
            case,
            &table,
            row.attempts(),
            "every attempt the mapping's retry budget allows",
        )
        .await;
        let handed: Vec<String> = row.batch.iter().map(|data| (*data).to_string()).collect();
        for (index, (records, processed)) in spent.iter().take(row.attempts()).enumerate() {
            assert_eq!(
                (records.clone(), *processed),
                (handed.clone(), false),
                "case {case:?}: attempt {} must be the same batch, refused, got \
                 {records:?}/{processed}",
                index + 1
            );
        }

        // The records that arrived behind the discarded batch are delivered, and the sentinel
        // written once they have been is delivered behind them — which is what makes the one
        // delivery of each of them the only one.
        awaited_attempts(
            &router,
            case,
            &table,
            row.attempts() + 1,
            "the records written behind the batch to be delivered once it was discarded",
        )
        .await;
        put_records(&router, case, &stream, &[SENTINEL]).await;
        let history = awaited_attempts(
            &router,
            case,
            &table,
            row.attempts() + 2,
            "the sentinel written behind those records to be delivered",
        )
        .await;
        assert_eq!(
            history,
            row.expected_entries(),
            "case {case:?}: expected exactly the attempts at the batch that was read, each with \
             its own records, then one delivery of the records written behind it, got {history:?}"
        );

        // The mapping is still the one the row created, reading the same stream.
        let read = get_mapping(&router, case, &uuid).await;
        assert_eq!(
            read["EventSourceArn"],
            json!(stream_arn),
            "case {case:?}: the mapping must still name the stream it was created for, got {read}"
        );
    }
}
