// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of what a streamed write BECOMES: the snapshot the
//! table's channel commits its rows as.
//!
//! The rule under test: **the rows a `PutRows` write accepts are committed to the
//! table by its channel, as an Apache Iceberg snapshot** — so once the commit has
//! fallen due, `GetTableMetadataLocation` reports a metadata file other than the
//! one the table was described by, under the same `metadata/` prefix; the
//! document there has a current snapshot whose summary states `operation`
//! `append`, `total-records` equal to the rows written and `total-data-files`
//! equal to the data objects the writes wrote; and the manifest list that
//! snapshot names, the manifests it names and the data objects those name all
//! stand in the table's warehouse storage and hold exactly the rows written. The
//! table's schema is unchanged by the commit.
//!
//! The rows below span what the rule generalises over: both values of
//! `payloadFormat`, payloads of one row and of several, and a table written to
//! once and one written to twice before its buffer falls due (so the commit
//! carries one data object or two).
//!
//! Nothing here waits for a span: the commit falls due on the clock, so each case
//! polls the control plane for the CONDITION it expects — the records the table
//! holds — until a generous deadline passes.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_s3tables_s3tablebuckets as s3tables;

use crate::harness::{assert_served, served, Emulator, Reply};

const REGION: &str = "us-west-2";
const NAMESPACE: &str = "sensors";
const TABLE: &str = "readings";

/// How long a case keeps looking for the channel's rows to reach the table
/// before it gives up. GENEROUS on purpose: a case polls for the condition and
/// asserts nothing about how long it took, so a loaded host only makes it poll
/// more often.
const COMMIT_DEADLINE: Duration = Duration::from_secs(120);

/// How long a case waits between two polls of the control plane.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The columns the table of this suite declares: one of each type the issue's
/// rows carry, with the required column first.
fn declared_schema() -> Value {
    json!({ "iceberg": { "schema": { "fields": [
        { "name": "reading_id", "type": "long", "required": true },
        { "name": "sensor", "type": "string", "required": false },
        { "name": "celsius", "type": "double", "required": false },
    ]}}})
}

/// One row of the table, as the three values it carries.
fn row_values(index: usize) -> (i64, String, f64) {
    (
        index as i64,
        format!("sensor-{index}"),
        (index as f64) / 2.0 - 3.0,
    )
}

/// `rows` rows as a newline-delimited JSON payload, starting at `first`.
fn json_payload(first: usize, rows: usize) -> Vec<u8> {
    let mut payload = String::new();
    for index in first..first + rows {
        let (reading_id, sensor, celsius) = row_values(index);
        payload.push_str(
            &json!({ "reading_id": reading_id, "sensor": sensor, "celsius": celsius })
                .to_string(),
        );
        payload.push('\n');
    }
    payload.into_bytes()
}

/// The same rows as a single Apache Avro Object Container File, written by the
/// Avro implementation itself.
fn avro_payload(first: usize, rows: usize) -> Vec<u8> {
    use ::apache_avro::types::Value as AvroValue;

    let schema = ::apache_avro::Schema::parse_str(
        &json!({
            "type": "record",
            "name": "reading",
            "fields": [
                { "name": "reading_id", "type": "long" },
                { "name": "sensor", "type": "string" },
                { "name": "celsius", "type": "double" },
            ],
        })
        .to_string(),
    )
    .expect("the writer schema parses");
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    for index in first..first + rows {
        let (reading_id, sensor, celsius) = row_values(index);
        writer
            .append(AvroValue::Record(vec![
                ("reading_id".to_string(), AvroValue::Long(reading_id)),
                ("sensor".to_string(), AvroValue::String(sensor)),
                ("celsius".to_string(), AvroValue::Double(celsius)),
            ]))
            .expect("the writer takes a row of its own schema");
    }
    writer.into_inner().expect("the container file is written")
}

/// A table bucket, a namespace and one Iceberg table to stream into: the
/// bucket's ARN, the table's ARN and the metadata file the create wrote.
async fn create_table(emulator: &Emulator, bucket: &str) -> (String, String, String) {
    let case = "the table a case streams into";
    let bucket_arn = served(
        emulator
            .create_table_bucket(REGION, &json!({ "name": bucket }))
            .await,
        "CreateTableBucket",
        case,
    )
    .text("arn");
    assert_served(
        &emulator
            .create_namespace(REGION, &bucket_arn, &json!({ "namespace": [NAMESPACE] }))
            .await,
        "CreateNamespace",
        case,
    );
    assert_served(
        &emulator
            .create_table(
                REGION,
                &bucket_arn,
                NAMESPACE,
                &json!({
                    "name": TABLE,
                    "format": "ICEBERG",
                    "metadata": declared_schema(),
                }),
            )
            .await,
        "CreateTable",
        case,
    );
    let read = served(
        emulator.get_table(REGION, &bucket_arn, NAMESPACE, TABLE).await,
        "GetTable",
        case,
    );
    (
        bucket_arn,
        read.text("tableARN"),
        read.text("metadataLocation"),
    )
}

/// The `metadataLocation` the control plane reports for the table.
async fn reported_location(emulator: &Emulator, bucket_arn: &str, case: &str) -> String {
    served(
        emulator
            .get_table_metadata_location(REGION, bucket_arn, NAMESPACE, TABLE)
            .await,
        "GetTableMetadataLocation",
        case,
    )
    .text("metadataLocation")
}

/// The table's Iceberg metadata document, as the catalog answers it.
async fn metadata_document(emulator: &Emulator, bucket_arn: &str, case: &str) -> Value {
    let loaded: Reply = served(
        emulator
            .load_table(REGION, bucket_arn, NAMESPACE, TABLE)
            .await,
        "LoadTable",
        case,
    );
    loaded
        .body
        .get("metadata")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the load carries no metadata: {}", loaded.body))
}

/// The document's CURRENT snapshot, and `None` for a table that holds none.
fn current_snapshot(document: &Value) -> Option<Value> {
    let current = document["current-snapshot-id"].as_i64()?;
    document["snapshots"]
        .as_array()?
        .iter()
        .find(|snapshot| snapshot["snapshot-id"].as_i64() == Some(current))
        .cloned()
}

/// How many records the table's current snapshot summarises, and none for a
/// table that holds no snapshot.
fn total_records(document: &Value) -> u64 {
    current_snapshot(document)
        .and_then(|snapshot| {
            snapshot["summary"]["total-records"]
                .as_str()
                .and_then(|total| total.parse().ok())
        })
        .unwrap_or_default()
}

/// Poll the control plane until the table's current snapshot holds `wanted`
/// records, and answer the document it then has.
///
/// `GetTableMetadataLocation` is what MATERIALISES the commit the clock owes, so
/// the poll goes through it; the document is then read through the catalog.
async fn await_committed_records(
    emulator: &Emulator,
    bucket_arn: &str,
    wanted: u64,
    case: &str,
) -> Value {
    let deadline = Instant::now() + COMMIT_DEADLINE;
    loop {
        let _ = reported_location(emulator, bucket_arn, case).await;
        let document = metadata_document(emulator, bucket_arn, case).await;
        let held = total_records(&document);
        if held == wanted {
            return document;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the table's current snapshot to hold {wanted} records, got \
             {held} ({document})"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The bytes of the object standing at `location` in the table's warehouse
/// storage, read out of the store that owns the table's files.
fn warehouse_object(emulator: &Emulator, table_arn: &str, location: &str, case: &str) -> Vec<u8> {
    let state = s3tables::state::service_state(&*emulator.engine)
        .unwrap_or_else(|| panic!("case {case:?}: the S3 Tables store is mounted"));
    let store = state.lock();
    let table = store
        .table_by_arn(table_arn)
        .unwrap_or_else(|| panic!("case {case:?}: the table is resident"));
    // An object stands under a KEY of the table's warehouse; the location a
    // manifest names it by is that key under the warehouse location.
    location
        .strip_prefix(&format!("{}/", table.warehouse_location))
        .and_then(|key| table.warehouse_objects.get(key))
        .unwrap_or_else(|| {
            panic!("case {case:?}: no object stands at {location} in the table's warehouse")
        })
        .body
        .clone()
}

/// The `member` of an Avro record the reader handed back, as text.
fn avro_text(entry: &::apache_avro::types::Value, member: &str) -> Option<String> {
    let ::apache_avro::types::Value::Record(fields) = entry else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == member)
        .and_then(|(_, value)| match value {
            ::apache_avro::types::Value::String(text) => Some(text.clone()),
            _ => None,
        })
}

/// The `data_file` member of a manifest entry, as its own record.
fn manifest_entry_file(entry: &::apache_avro::types::Value) -> Option<::apache_avro::types::Value> {
    let ::apache_avro::types::Value::Record(fields) = entry else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == "data_file")
        .map(|(_, value)| value.clone())
}

/// Every entry of the Avro container `body`.
fn avro_entries(body: &[u8], case: &str) -> Vec<::apache_avro::types::Value> {
    ::apache_avro::Reader::new(body)
        .unwrap_or_else(|error| panic!("case {case:?}: the Avro container reads back: {error}"))
        .map(|entry| {
            entry.unwrap_or_else(|error| panic!("case {case:?}: every entry reads back: {error}"))
        })
        .collect()
}

/// The rows the Parquet object `body` holds, as `(reading_id, sensor, celsius)`
/// keyed by the row's own id.
fn parquet_rows(body: Vec<u8>, case: &str) -> BTreeMap<i64, (Option<String>, Option<f64>)> {
    use ::parquet::file::reader::FileReader;
    use ::parquet::record::Field;

    let reader =
        ::parquet::file::reader::SerializedFileReader::new(::bytes::Bytes::from(body))
            .unwrap_or_else(|error| panic!("case {case:?}: the data object reads back: {error}"));
    let mut held = BTreeMap::new();
    for row in reader
        .get_row_iter(None)
        .unwrap_or_else(|error| panic!("case {case:?}: the rows read back: {error}"))
    {
        let row = row.unwrap_or_else(|error| panic!("case {case:?}: every row reads: {error}"));
        let mut reading_id = None;
        let mut sensor = None;
        let mut celsius = None;
        for (name, field) in row.get_column_iter() {
            match (name.as_str(), field) {
                ("reading_id", Field::Long(held)) => reading_id = Some(*held),
                ("sensor", Field::Str(held)) => sensor = Some(held.clone()),
                ("celsius", Field::Double(held)) => celsius = Some(*held),
                (_, Field::Null) => {}
                (name, other) => panic!(
                    "case {case:?}: the column {name} holds a value of another type: {other:?}"
                ),
            }
        }
        let reading_id = reading_id
            .unwrap_or_else(|| panic!("case {case:?}: every row carries its reading_id"));
        held.insert(reading_id, (sensor, celsius));
    }
    held
}

/// RULE: the rows a write accepts are committed to the table as an append
/// snapshot — a new metadata file, a summary counting the rows and the data
/// objects, and a manifest chain whose data objects hold exactly those rows.
#[tokio::test]
async fn a_streamed_write_commits_a_snapshot_holding_its_rows() {
    let emulator = Emulator::new();

    // (case, the format each write states, the rows each write carries)
    let rows: Vec<(&str, &str, &[usize])> = vec![
        ("one JSON row", "JSON", &[1]),
        ("three JSON rows in one write", "JSON", &[3]),
        ("several Avro rows", "AVRO", &[4]),
        ("two writes before the buffer falls due", "JSON", &[2, 3]),
    ];

    for (index, (case, format, writes)) in rows.into_iter().enumerate() {
        let (bucket_arn, table_arn, first_location) =
            create_table(&emulator, &format!("streamed-commit-{index}")).await;

        // A table nothing has written to holds no snapshot at all.
        let before = metadata_document(&emulator, &bucket_arn, case).await;
        assert!(
            current_snapshot(&before).is_none(),
            "case {case:?}: a table nothing streamed into holds no snapshot, got {before}"
        );
        let schema_before = before["current-schema-id"].clone();

        let mut written = 0usize;
        for count in writes {
            let payload = match format {
                "JSON" => json_payload(written, *count),
                _ => avro_payload(written, *count),
            };
            let accepted = served(
                emulator
                    .put_rows(
                        REGION,
                        &[("tableArn", table_arn.clone())],
                        format,
                        payload,
                    )
                    .await,
                "PutRows",
                case,
            );
            assert_eq!(
                accepted.body["acceptedRows"].as_i64(),
                Some(*count as i64),
                "case {case:?}: expected the payload's own row count, got {body}",
                body = accepted.body
            );
            written += count;
        }

        // The commit: the table's current snapshot holds every row written.
        let document = await_committed_records(&emulator, &bucket_arn, written as u64, case).await;
        let location = reported_location(&emulator, &bucket_arn, case).await;
        assert_ne!(
            location, first_location,
            "case {case:?}: the commit must move the table off the metadata file the create wrote"
        );
        let prefix = first_location
            .rsplit_once('/')
            .map(|(prefix, _)| prefix.to_string())
            .unwrap_or_default();
        assert!(
            location.starts_with(&format!("{prefix}/")),
            "case {case:?}: expected the new metadata file beside the first one under \
             {prefix:?}, got {location:?}"
        );
        assert_eq!(
            document["current-schema-id"], schema_before,
            "case {case:?}: the commit must leave the table's schema alone, got {document}"
        );

        let snapshot = current_snapshot(&document)
            .unwrap_or_else(|| panic!("case {case:?}: the commit leaves a current snapshot"));
        assert_eq!(
            snapshot["summary"]["operation"].as_str(),
            Some("append"),
            "case {case:?}: expected an append snapshot, got {snapshot}"
        );
        assert_eq!(
            snapshot["summary"]["total-data-files"].as_str(),
            Some(writes.len().to_string().as_str()),
            "case {case:?}: expected one data object per write, got {snapshot}"
        );

        // The chain a reader walks: the snapshot's manifest list, the manifests
        // it names, and the data objects those name.
        let manifest_list = snapshot["manifest-list"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the snapshot names a manifest list"))
            .to_string();
        let listed = avro_entries(
            &warehouse_object(&emulator, &table_arn, &manifest_list, case),
            case,
        );
        assert!(
            !listed.is_empty(),
            "case {case:?}: expected the manifest list to name at least one manifest"
        );
        let mut held: BTreeMap<i64, (Option<String>, Option<f64>)> = BTreeMap::new();
        let mut data_objects = 0usize;
        for entry in &listed {
            let manifest = avro_text(entry, "manifest_path")
                .unwrap_or_else(|| panic!("case {case:?}: every list entry names a manifest"));
            for file in avro_entries(
                &warehouse_object(&emulator, &table_arn, &manifest, case),
                case,
            ) {
                let data_file = manifest_entry_file(&file)
                    .unwrap_or_else(|| panic!("case {case:?}: every entry names a data file"));
                let path = avro_text(&data_file, "file_path")
                    .unwrap_or_else(|| panic!("case {case:?}: every data file has a path"));
                assert_eq!(
                    avro_text(&data_file, "file_format"),
                    Some("PARQUET".to_string()),
                    "case {case:?}: expected the format the data objects are stored in"
                );
                data_objects += 1;
                held.extend(parquet_rows(
                    warehouse_object(&emulator, &table_arn, &path, case),
                    case,
                ));
            }
        }
        assert_eq!(
            data_objects,
            writes.len(),
            "case {case:?}: expected the manifests to name one data object per write, got \
             {data_objects}"
        );

        // And those objects hold exactly the rows the writes wrote.
        let expected: BTreeMap<i64, (Option<String>, Option<f64>)> = (0..written)
            .map(|index| {
                let (reading_id, sensor, celsius) = row_values(index);
                (reading_id, (Some(sensor), Some(celsius)))
            })
            .collect();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the data objects to hold exactly the rows written"
        );
    }
}
