// SPDX-License-Identifier: CC0-1.0

//! How a delivered Amazon S3 object FRAMES the records it holds, driven over the wire.
//!
//! The rule under test: the delimiter an `AppendDelimiterToRecord` processor asks for goes
//! BETWEEN the records of one object and never after the last one — "If you want to add a new
//! line delimiter between records in objects that are delivered to Amazon S3, choose
//! `AppendDelimiterToRecord` as a processor type" (`Processor`) — so an object ends with its
//! last record's own bytes and a consumer that splits the body on the delimiter reads exactly
//! the records that were delivered, with no empty element after them. A destination that
//! declares no such processor frames nothing: its records are concatenated as they were put.
//!
//! The same framing wherever a buffer becomes an object: the one object of a plain
//! destination, and each partition's object where the destination partitions dynamically and
//! de-aggregates each record into sub-records of its own.
//!
//! Driven on the shared Firehose-and-Amazon-S3 harness of `destination_delivery`: the
//! Firehose calls as `POST /` with `X-Amz-Target`, the delivered objects read as the
//! path-style Amazon S3 requests a client sends.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::ROLE_ARN;
use crate::destination_delivery::{partitioned_buffering, Emulator};

/// How long a delivery is waited for before a case fails. It bounds nothing a case measures —
/// every wait here is on the CONDITION — it only stops a wait that would never end.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);

/// How often the destination is polled while waiting for a delivery.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The delimiter `AppendDelimiterToRecord` adds: the new line that processor exists to add,
/// and the one `PutRecordBatch` names as the way "to disambiguate the data blobs at the
/// destination".
const DELIMITER: &str = "\n";

/// One framing case: the records a producer puts and whether the destination's processing
/// declares the delimiter processor.
struct FramingRow {
    case: &'static str,
    /// Whether an `AppendDelimiterToRecord` processor is declared.
    delimited: bool,
    /// The records put, in order.
    records: Vec<&'static str>,
}

/// The framing cases.
///
/// The rows differ along what the rule generalises over: HOW MANY records one buffer holds
/// (one, two, several), what the records themselves look like (JSON documents, plain text,
/// text that already carries the delimiter inside it), and whether the destination asks for
/// the delimiter at all — the control row, where the records are concatenated untouched.
fn framing_rows() -> Vec<FramingRow> {
    vec![
        FramingRow {
            case: "one record, so the object carries no delimiter at all",
            delimited: true,
            records: vec![r#"{"seq":0}"#],
        },
        FramingRow {
            case: "two records, the pair the delimiter separates",
            delimited: true,
            records: vec![r#"{"seq":0}"#, r#"{"seq":1}"#],
        },
        FramingRow {
            case: "four records of differing length",
            delimited: true,
            records: vec!["a", "bb", "ccc", r#"{"seq":3,"tag":"last"}"#],
        },
        FramingRow {
            case: "a record that already carries the delimiter inside it",
            delimited: true,
            records: vec!["head\nmiddle", "tail"],
        },
        FramingRow {
            case: "the control: a destination that asks for no delimiter",
            delimited: false,
            records: vec![r#"{"seq":0}"#, r#"{"seq":1}"#],
        },
    ]
}

/// The destination every row of the table delivers to: the plain Amazon S3 location, asking
/// for the shortest buffer `BufferingHints` admits so the object is written without the case
/// driving a clock, with the delimiter processor where the row asks for it.
fn framing_destination(bucket: &str, prefix: &str, delimited: bool) -> Value {
    let mut config = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": format!("arn:aws:s3:::{bucket}"),
        "Prefix": prefix,
        "CompressionFormat": "UNCOMPRESSED",
        "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 0 },
    });
    if delimited {
        config["ProcessingConfiguration"] = json!({
            "Enabled": true,
            "Processors": [{ "Type": "AppendDelimiterToRecord" }],
        });
    }
    config
}

/// The one object delivered under `prefix`, waited for by looking again until it is there.
async fn delivered_object(emulator: &Emulator, case: &str, bucket: &str, prefix: &str) -> Vec<u8> {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    let key = loop {
        let keys = emulator.keys_under(bucket, prefix).await;
        if let Some(key) = keys.first() {
            break key.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected an object under {prefix:?}, got {keys:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    emulator.object(bucket, &key).await
}

/// RULE: the delimiter separates the records of a delivered object rather than terminating
/// each one, so the body is the records joined by it and splitting that body on it yields
/// exactly the records delivered — never an empty element.
#[tokio::test]
async fn a_delivered_object_carries_its_records_with_the_delimiter_only_between_them() {
    let emulator = Emulator::new();
    let bucket = "record-framing-bucket";
    emulator.create_bucket(bucket).await;

    let rows = framing_rows();
    let mut legs: Vec<(String, String)> = Vec::new();
    for (ordinal, row) in rows.iter().enumerate() {
        let stream = format!("record-framing-{ordinal}");
        let prefix = format!("framing-{ordinal}/");
        emulator
            .firehose_ok(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": stream,
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration":
                        framing_destination(bucket, &prefix, row.delimited),
                }),
            )
            .await;
        legs.push((stream, prefix));
    }
    // A create leaves the stream CREATING and the clock settles it, so each stream is polled
    // for the status that takes a put rather than waited on for a fixed time.
    for (stream, _) in &legs {
        emulator.await_active(stream).await;
    }

    for ((stream, _), row) in legs.iter().zip(&rows) {
        let records: Vec<Vec<u8>> = row
            .records
            .iter()
            .map(|record| record.as_bytes().to_vec())
            .collect();
        let (status, answered) = emulator.put_batch(stream, &records).await;
        assert_eq!(
            status, 200,
            "case {:?}: the batch must be accepted, got {answered:?}",
            row.case
        );
    }

    for ((_, prefix), row) in legs.iter().zip(&rows) {
        let case = row.case;
        let body = delivered_object(&emulator, case, bucket, prefix).await;
        let read = String::from_utf8_lossy(&body).into_owned();
        let separator = if row.delimited { DELIMITER } else { "" };
        let expected = row.records.join(separator);
        assert_eq!(
            read, expected,
            "case {case:?}: expected the object to hold {expected:?}, got {read:?}"
        );
        if !row.delimited {
            continue;
        }
        // What a consumer of a delimited object does: split it on the delimiter. A row whose
        // records carry the delimiter themselves splits into more pieces than it put — but
        // never into an EMPTY one, which is what a trailing delimiter would leave behind.
        let pieces: Vec<&str> = read.split(DELIMITER).collect();
        assert!(
            pieces.iter().all(|piece| !piece.is_empty()),
            "case {case:?}: splitting the object on the delimiter must yield no empty record, \
             got {pieces:?}"
        );
        assert!(
            !read.ends_with(DELIMITER),
            "case {case:?}: the object must end with its last record's own bytes, got {read:?}"
        );
    }
}

/// RULE, where the buffer becomes one object PER PARTITION: the same framing, so each
/// partition's object holds exactly the sub-records routed to it, separated by the delimiter
/// and with nothing after the last one.
///
/// Its own test because it needs the destination to partition dynamically and de-aggregate
/// each record: that is where one put becomes several objects, each framed on its own.
#[tokio::test]
async fn each_partition_of_a_de_aggregated_put_is_framed_the_same_way() {
    let emulator = Emulator::new();
    let bucket = "record-framing-partitioned-bucket";
    emulator.create_bucket(bucket).await;

    let stream = "record-framing-partitioned";
    let leg = "routed/";
    emulator
        .firehose_ok(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": format!("arn:aws:s3:::{bucket}"),
                    "Prefix": format!("{leg}!{{partitionKeyFromQuery:team}}/"),
                    "ErrorOutputPrefix": format!("{leg}err/!{{firehose:error-output-type}}/"),
                    "BufferingHints": partitioned_buffering(),
                    "CompressionFormat": "UNCOMPRESSED",
                    "DynamicPartitioningConfiguration": { "Enabled": true },
                    "ProcessingConfiguration": {
                        "Enabled": true,
                        "Processors": [
                            {
                                "Type": "RecordDeAggregation",
                                "Parameters": [
                                    { "ParameterName": "SubRecordType", "ParameterValue": "JSON" },
                                ],
                            },
                            {
                                "Type": "MetadataExtraction",
                                "Parameters": [
                                    {
                                        "ParameterName": "MetadataExtractionQuery",
                                        "ParameterValue": "{team:.team}",
                                    },
                                    {
                                        "ParameterName": "JsonParsingEngine",
                                        "ParameterValue": "JQ-1.6",
                                    },
                                ],
                            },
                            { "Type": "AppendDelimiterToRecord" },
                        ],
                    },
                },
            }),
        )
        .await;
    emulator.await_active(stream).await;

    // One put whose record packs three sub-records: two of one team and one of another, so
    // one partition's object holds a pair the delimiter separates and the other a single
    // record carrying no delimiter at all.
    let case = "one aggregated put across two partitions";
    let red_one = r#"{"team":"red","seq":0}"#;
    let red_two = r#"{"team":"red","seq":1}"#;
    let green = r#"{"team":"green","seq":2}"#;
    let (status, answered) = emulator
        .put_record(stream, format!("{red_one}{red_two}{green}").as_bytes())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the put must be accepted, got {answered:?}"
    );
    // The destination partitions dynamically, so it asks for the buffering interval that
    // requires; the case drives that buffer's clock rather than waiting the minute out.
    emulator.bring_partitioned_buffers_due();

    for (partition, expected) in [("red/", vec![red_one, red_two]), ("green/", vec![green])] {
        let prefix = format!("{leg}{partition}");
        let body = delivered_object(&emulator, case, bucket, &prefix).await;
        let read = String::from_utf8_lossy(&body).into_owned();
        let want = expected.join(DELIMITER);
        assert_eq!(
            read, want,
            "case {case:?}: expected {partition:?} to hold {want:?}, got {read:?}"
        );
        let pieces: Vec<&str> = read.split(DELIMITER).collect();
        assert_eq!(
            pieces, expected,
            "case {case:?}: splitting {partition:?} on the delimiter must yield exactly its \
             sub-records, got {pieces:?}"
        );
    }
}
