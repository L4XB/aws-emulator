// SPDX-License-Identifier: CC0-1.0

//! The WALK a reader of an Amazon S3 Tables table makes over this API: from the
//! pointer the control plane publishes, down to the rows.
//!
//! The rule under test: **every address a committed table's Iceberg metadata
//! names is an address the table bucket's storage answers a read with** — the
//! metadata document at `GetTableMetadataLocation$metadataLocation`, the manifest
//! list that document's current snapshot names, each manifest that list names and
//! each data object those manifests name — so a reader holding nothing but the
//! control-plane pointer and the object API reaches the rows the commit put in the
//! table, and never a key the service's own metadata told it to read and the
//! storage holds nothing at.
//!
//! The neighbouring suites read such objects at addresses taken out of the store
//! ([`super::table_bucket_data_file_reads`]) and read the metadata document alone
//! ([`super::table_bucket_file_reads`]); this one takes every address from the
//! BYTES the previous read answered, the way an Iceberg reader does — the snapshot
//! out of the served document, the manifests out of the served Avro object
//! container, the data objects out of the served manifests and the rows out of the
//! served Parquet object — so nothing it asserts is an address this test chose.
//!
//! The rows differ along what the rule generalises over: WHICH commit put the data
//! in the table (a streamed write's channel, a succeeded migration), how many
//! commits or source objects it covered, and therefore how many data objects the
//! chain reaches.
//!
//! Two services have to agree for the rule to hold — S3 Tables owns the tables,
//! their commits and their warehouses, this service serves the objects standing in
//! them — so both are mounted on one engine and every control-plane call is made
//! over its own wire.
//!
//! Nothing here waits for a span: a streamed write's commit falls due on the clock,
//! so the case polls the control plane for the CONDITION it expects until a
//! generous deadline passes, and asserts nothing about how long it took.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_s3tables_s3tablebuckets::state as tables_store;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{send_bytes_signed, Answer};
use super::table_bucket_file_reads::{bucket_and_key, read_object};

/// The Region both endpoints of this suite are addressed as.
const REGION: &str = "us-east-1";

/// The credential scope that routes a request to Amazon S3 Tables. Neither the key
/// id nor the signature is a credential: this harness turns request authentication
/// off, exactly as the emulator runs unless started with it on.
const TABLES_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/s3tables/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// How long a case keeps looking for the commit its streamed writes owe before it
/// gives up. GENEROUS on purpose: the case polls for the condition and asserts
/// nothing about how long it took, so a loaded host only makes it poll more often.
const COMMIT_DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits between two polls of the control plane.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How far in the past a seeded migration was accepted, so every state the clock
/// owes it — up to and including its success and the data commit that success
/// stands for — is already due at the first read. Nothing sleeps.
const ACCEPTED_AGO: Duration = Duration::from_secs(600);

/// Where every table of this suite stands in its bucket.
const NAMESPACE: &str = "inventory";
/// See [`NAMESPACE`].
const TABLE: &str = "parts";

/// The columns a table streamed into declares, as `CreateTable` states them.
///
/// Source for the type names: the primitive type names `SchemaField$type` takes
/// ("S3 Tables supports all Apache Iceberg primitive types",
/// `smithy_query(query="shape", shape="SchemaField")`).
const ICEBERG_COLUMNS: [(&str, &str); 2] = [("row_id", "long"), ("label", "string")];

/// The same columns as the Data Catalog declares them for a migration's source
/// table: Hive's `bigint` is Iceberg's `long`, and `string` is spelled alike.
const SOURCE_COLUMNS: [(&str, &str); 2] = [("row_id", "bigint"), ("label", "string")];

/// The values the row `index` of a table of this suite holds: the id the row
/// carries and the label beside it.
fn row_values(index: usize) -> (i64, String) {
    (i64::try_from(index + 1).unwrap_or(i64::MAX), format!("row-{index}"))
}

/// The rows a table holding `rows` of them must answer back, keyed by each row's
/// own id.
fn expected_rows(rows: usize) -> BTreeMap<i64, String> {
    (0..rows).map(row_values).collect()
}

/// WHICH commit put the data in the table a case walks.
enum Commit {
    /// Rows streamed into the table's channel with `PutRows`, one entry per write,
    /// which that channel commits once the clock makes the commit due.
    Streamed(&'static [usize]),
    /// The objects a succeeded migration moved into the table it created, one entry
    /// per planned source object.
    Migrated(&'static [usize]),
}

/// One row of the table below.
struct Case {
    case: &'static str,
    /// The table bucket this case's table stands in.
    bucket: &'static str,
    /// What put the data in it.
    commit: Commit,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "one streamed write of three rows",
            bucket: "chain-walk-streamed-one",
            commit: Commit::Streamed(&[3]),
        },
        Case {
            case: "two streamed writes before the buffer falls due",
            bucket: "chain-walk-streamed-two",
            commit: Commit::Streamed(&[2, 3]),
        },
        Case {
            case: "a migration of one source object holding three rows",
            bucket: "chain-walk-migrated-one",
            commit: Commit::Migrated(&[3]),
        },
        Case {
            case: "a migration of two source objects",
            bucket: "chain-walk-migrated-two",
            commit: Commit::Migrated(&[2, 1]),
        },
    ]
}

/// Both services mounted on ONE engine, reached exactly the way the production
/// router reaches them, together with that engine — so a case can stand a
/// migration's record up in the store that service really reads.
fn router_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_s3tables_s3tablebuckets::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// A value as ONE path segment or query value: its `:` and `/` travel
/// percent-encoded, or the request addresses a different route.
fn label(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// Call one Amazon S3 Tables operation, on the method and URI its own `@http`
/// binding declares.
async fn tables(router: &MultiServiceRouter, method: &str, uri: &str, body: &str) -> Answer {
    send_bytes_signed(
        router,
        TABLES_AUTHORIZATION,
        method,
        &format!("s3tables.{REGION}.amazonaws.com"),
        uri,
        &[("content-type", "application/json")],
        body.as_bytes(),
    )
    .await
}

/// One string member of a restJson1 answer.
fn member(answer: &Answer, name: &str) -> Option<String> {
    serde_json::from_slice::<Value>(&answer.body)
        .ok()?
        .get(name)?
        .as_str()
        .map(str::to_string)
}

/// Fail the case unless `answer` is the 200 the operation `operation` serves.
fn served(answer: Answer, operation: &str, case: &str) -> Answer {
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected {operation} to be served, got {status} {body}",
        status = answer.status,
        body = String::from_utf8_lossy(&answer.body)
    );
    answer
}

/// Create the table bucket `bucket` holding [`NAMESPACE`], over the control
/// plane's own wire, and answer its ARN.
async fn create_bucket(router: &MultiServiceRouter, bucket: &str, case: &str) -> String {
    let created = served(
        tables(router, "PUT", "/buckets", &json!({ "name": bucket }).to_string()).await,
        "CreateTableBucket",
        case,
    );
    let bucket_arn = member(&created, "arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateTableBucket answers the bucket's ARN"));
    served(
        tables(
            router,
            "PUT",
            &format!("/namespaces/{}", label(&bucket_arn)),
            &json!({ "namespace": [NAMESPACE] }).to_string(),
        )
        .await,
        "CreateNamespace",
        case,
    );
    bucket_arn
}

/// Create the table bucket, the namespace and one Iceberg table, then stream
/// `writes` writes of rows into the table's default channel with `PutRows` —
/// answering the bucket's ARN and the metadata file the create wrote.
async fn streamed_table(
    router: &MultiServiceRouter,
    bucket: &str,
    writes: &[usize],
    case: &str,
) -> (String, String) {
    let bucket_arn = create_bucket(router, bucket, case).await;
    let fields: Vec<Value> = ICEBERG_COLUMNS
        .iter()
        .map(|(name, declared)| json!({ "name": name, "type": declared, "required": false }))
        .collect();
    served(
        tables(
            router,
            "PUT",
            &format!("/tables/{}/{}", label(&bucket_arn), label(NAMESPACE)),
            &json!({
                "name": TABLE,
                "format": "ICEBERG",
                "metadata": { "iceberg": { "schema": { "fields": fields } } },
            })
            .to_string(),
        )
        .await,
        "CreateTable",
        case,
    );
    let read = served(
        tables(
            router,
            "GET",
            &format!(
                "/get-table?tableBucketARN={}&namespace={}&name={}",
                label(&bucket_arn),
                label(NAMESPACE),
                label(TABLE)
            ),
            "",
        )
        .await,
        "GetTable",
        case,
    );
    let table_arn = member(&read, "tableARN")
        .unwrap_or_else(|| panic!("case {case:?}: GetTable answers the table's ARN"));
    let created_location = member(&read, "metadataLocation").unwrap_or_else(|| {
        panic!("case {case:?}: a table created with metadata carries a metadataLocation")
    });

    let mut written = 0usize;
    for count in writes {
        let mut payload = String::new();
        for index in written..written + count {
            let (row_id, label) = row_values(index);
            payload.push_str(&json!({ "row_id": row_id, "label": label }).to_string());
            payload.push('\n');
        }
        let accepted = send_bytes_signed(
            router,
            TABLES_AUTHORIZATION,
            "POST",
            &format!("s3tables.{REGION}.amazonaws.com"),
            &format!("/tables/rows?tableArn={}", label(&table_arn)),
            &[
                ("content-type", "application/octet-stream"),
                ("x-amz-payload-format", "JSON"),
            ],
            payload.as_bytes(),
        )
        .await;
        let accepted = served(accepted, "PutRows", case);
        assert_eq!(
            serde_json::from_slice::<Value>(&accepted.body)
                .ok()
                .and_then(|body| body["acceptedRows"].as_u64()),
            Some(*count as u64),
            "case {case:?}: expected the payload's own row count accepted, got {body}",
            body = String::from_utf8_lossy(&accepted.body)
        );
        written += count;
    }
    (bucket_arn, created_location)
}

/// Stand up, in the S3 Tables store, the table bucket and the record a migration
/// of `objects` leaves behind — each planned source object a real Apache Parquet
/// object holding its share of the rows — and answer the bucket's ARN.
///
/// The record is the one `StartTableMigration` writes, accepted far enough back
/// that the clock has already run it to success, so the commit a read of the table
/// materialises is the one that migration owes.
async fn migrated_table(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    bucket: &str,
    objects: &[usize],
    case: &str,
) -> String {
    let bucket_arn = create_bucket(router, bucket, case).await;
    let columns: Vec<tables_store::DataColumn> = ICEBERG_COLUMNS
        .iter()
        .map(|(name, declared)| tables_store::DataColumn {
            name: (*name).to_string(),
            column_type: tables_store::DataColumnType::of(declared)
                .unwrap_or_else(|| panic!("case {case:?}: {declared} names a leaf of a data object")),
        })
        .collect();
    // The objects a scan of such a source found, with the bytes of each: written by
    // the format's own implementation, so what the migration moves is a real data
    // file and the rows read back are the ones it was written with.
    let mut scanned = Vec::with_capacity(objects.len());
    let mut written = 0usize;
    for (position, records) in objects.iter().enumerate() {
        let rows: Vec<Vec<tables_store::Cell>> = (written..written + records)
            .map(|index| {
                let (row_id, label) = row_values(index);
                vec![
                    tables_store::Cell::Int64(row_id),
                    tables_store::Cell::Text(label),
                ]
            })
            .collect();
        let body = tables_store::data_file_body(TABLE, &columns, &rows)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the source object is written as Parquet"));
        scanned.push(tables_store::ScannedSourceObject {
            key: format!("part-{position:05}.parquet"),
            planned: true,
            records: u64::try_from(*records).unwrap_or_default(),
            data: Some(body),
        });
        written += records;
    }

    let tables = tables_store::service_state(&**engine).expect("the S3 Tables store is mounted");
    let mut store = tables.lock();
    let accepted = SystemTime::now() - ACCEPTED_AGO;
    let table_arn = store
        .create_migration_table(
            &bucket_arn,
            NAMESPACE,
            TABLE,
            None,
            None,
            BTreeMap::new(),
            accepted,
        )
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the bucket and the namespace were just created: {error:?}")
        });
    let id = store.mint_migration_id();
    store.record_migration(tables_store::Migration {
        id,
        migration_type: tables_store::MigrationType::Start,
        table_bucket_arn: bucket_arn.clone(),
        namespace: NAMESPACE.to_string(),
        name: TABLE.to_string(),
        table_arn,
        role_arn: format!(
            "arn:aws:iam::{}:role/s3tables-migration",
            ::engine::emulator_account_id()
        ),
        review_migration_plan: false,
        source: tables_store::MigrationSource::GlueTable(tables_store::GlueTableSourceRecord {
            catalog_id: ::engine::emulator_account_id().to_string(),
            database_name: NAMESPACE.to_string(),
            table_name: TABLE.to_string(),
        }),
        data_migration: tables_store::DataMigration::default(),
        reports: tables_store::MigrationReports {
            bucket: "arn:aws:s3:::s3tables-migration-reports".to_string(),
            table_compatibility_prefix: None,
            object_compatibility_prefix: None,
            object_migration_prefix: None,
        },
        created_at: accepted,
        state: tables_store::MigrationState::New,
        state_updated_at: accepted,
        has_valid_plan: None,
        sequence: 0,
        source_objects: Some(tables_store::SourceObjects {
            scanned: u64::try_from(objects.len()).unwrap_or_default(),
            planned: u64::try_from(objects.len()).unwrap_or_default(),
            partitions: 0,
            records: u64::try_from(written).unwrap_or_default(),
        }),
        source_columns: SOURCE_COLUMNS
            .iter()
            .map(|(name, declared)| tables_store::SourceTableColumn {
                name: (*name).to_string(),
                data_type: (*declared).to_string(),
            })
            .collect(),
        scanned_objects: scanned,
        attempted_data_migration: false,
        committed_at: None,
        report_objects: tables_store::WrittenReports::default(),
    });
    bucket_arn
}

/// Poll `GetTableMetadataLocation` until it reports a metadata file other than
/// `superseded`, and answer where that file stands.
///
/// That operation is also what MATERIALISES the commit the clock owes — a
/// streamed write's channel and a migration's success alike — so the poll is the
/// reader's own first call and not a back door into the store.
async fn await_metadata_location(
    router: &MultiServiceRouter,
    bucket_arn: &str,
    superseded: Option<&str>,
    case: &str,
) -> String {
    let deadline = Instant::now() + COMMIT_DEADLINE;
    loop {
        let answer = served(
            tables(
                router,
                "GET",
                &format!(
                    "/tables/{}/{}/{}/metadata-location",
                    label(bucket_arn),
                    label(NAMESPACE),
                    label(TABLE)
                ),
                "",
            )
            .await,
            "GetTableMetadataLocation",
            case,
        );
        let reported = member(&answer, "metadataLocation");
        if let Some(location) = reported
            .clone()
            .filter(|location| Some(location.as_str()) != superseded)
        {
            return location;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the commit to move the table off {superseded:?}, got \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Read the object the `s3://` location `location` names through this service,
/// failing the case unless the storage answers it — which is the rule under
/// test — and answer its bytes beside the media type it was served under.
async fn walked_object(
    router: &MultiServiceRouter,
    location: &str,
    what: &str,
    case: &str,
) -> (Vec<u8>, String) {
    let (bucket, key) = bucket_and_key(location);
    let answer = read_object(router, "GET", &bucket, &key).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected the {what} the table's metadata names at {location} to be \
         served, got {status} {body}",
        status = answer.status,
        body = String::from_utf8_lossy(&answer.body)
    );
    (
        answer.body.to_vec(),
        answer.header("content-type").unwrap_or_default(),
    )
}

/// The `member` of an Avro record the reader handed back, whatever it holds.
fn avro_member(
    entry: &::apache_avro::types::Value,
    member: &str,
) -> Option<::apache_avro::types::Value> {
    let ::apache_avro::types::Value::Record(fields) = entry else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == member)
        .map(|(_, value)| value.clone())
}

/// The same member as text.
fn avro_text(entry: &::apache_avro::types::Value, member: &str) -> Option<String> {
    match avro_member(entry, member)? {
        ::apache_avro::types::Value::String(text) => Some(text),
        _ => None,
    }
}

/// Every entry of the Avro object container `body`.
///
/// The first four bytes of such a container are its own magic, which is what makes
/// the served object a container an Iceberg reader opens rather than bytes that
/// merely stand at the address.
fn avro_entries(body: &[u8], what: &str, case: &str) -> Vec<::apache_avro::types::Value> {
    assert_eq!(
        body.get(..4),
        Some(b"Obj\x01".as_slice()),
        "case {case:?}: expected the {what} to be an Avro object container, got {head:?}",
        head = body.get(..4)
    );
    ::apache_avro::Reader::new(body)
        .unwrap_or_else(|error| panic!("case {case:?}: the {what} reads back: {error}"))
        .map(|entry| {
            entry.unwrap_or_else(|error| panic!("case {case:?}: every entry of the {what}: {error}"))
        })
        .collect()
}

/// The rows the Parquet object `body` holds, as the label each of them carries
/// keyed by its own id.
fn parquet_rows(body: Vec<u8>, case: &str) -> BTreeMap<i64, String> {
    use ::parquet::file::reader::FileReader;
    use ::parquet::record::Field;

    let reader = ::parquet::file::reader::SerializedFileReader::new(::bytes::Bytes::from(body))
        .unwrap_or_else(|error| panic!("case {case:?}: the data object reads back: {error}"));
    let mut held = BTreeMap::new();
    for row in reader
        .get_row_iter(None)
        .unwrap_or_else(|error| panic!("case {case:?}: the rows read back: {error}"))
    {
        let row = row.unwrap_or_else(|error| panic!("case {case:?}: every row reads: {error}"));
        let mut row_id = None;
        let mut label = None;
        for (name, field) in row.get_column_iter() {
            match (name.as_str(), field) {
                ("row_id", Field::Long(held)) => row_id = Some(*held),
                ("label", Field::Str(held)) => label = Some(held.clone()),
                (_, Field::Null) => {}
                (name, other) => panic!(
                    "case {case:?}: the column {name} holds a value of another type: {other:?}"
                ),
            }
        }
        let row_id = row_id.unwrap_or_else(|| panic!("case {case:?}: every row carries its id"));
        held.insert(row_id, label.unwrap_or_default());
    }
    held
}

/// The CURRENT snapshot of the metadata document `document`.
fn current_snapshot(document: &Value, case: &str) -> Value {
    let current = document["current-snapshot-id"].as_i64().unwrap_or_else(|| {
        panic!("case {case:?}: the committed table states a current snapshot: {document}")
    });
    document["snapshots"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|snapshot| snapshot["snapshot-id"].as_i64() == Some(current))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the current snapshot stands among the snapshots: {document}")
        })
}

/// RULE: every address a committed table's Iceberg metadata names is one the table
/// bucket's storage answers a read with, so a reader that follows the published
/// pointer — document, manifest list, manifests, data objects — reaches the rows
/// the commit put in the table.
#[tokio::test]
async fn a_reader_walks_a_committed_tables_chain_through_the_object_store() {
    let (router, engine) = router_with_engine();
    for case in cases() {
        let Case {
            case,
            bucket,
            commit,
        } = case;
        // What the commit is expected to have left: the rows the table then holds
        // and the data objects they stand in.
        let (bucket_arn, superseded, rows, data_objects) = match commit {
            Commit::Streamed(writes) => {
                let (bucket_arn, created) = streamed_table(&router, bucket, writes, case).await;
                (
                    bucket_arn,
                    Some(created),
                    writes.iter().sum::<usize>(),
                    writes.len(),
                )
            }
            Commit::Migrated(objects) => {
                let bucket_arn =
                    migrated_table(&router, &engine, bucket, objects, case).await;
                (
                    bucket_arn,
                    None,
                    objects.iter().sum::<usize>(),
                    objects.len(),
                )
            }
        };

        // The one pointer the control plane publishes, and the document it names,
        // read through this service.
        let location =
            await_metadata_location(&router, &bucket_arn, superseded.as_deref(), case).await;
        let (body, content_type) = walked_object(&router, &location, "metadata document", case).await;
        assert_eq!(
            content_type, "application/json",
            "case {case:?}: expected the metadata document served as JSON, got {content_type:?}"
        );
        let document: Value = serde_json::from_slice(&body)
            .unwrap_or_else(|error| panic!("case {case:?}: the document is JSON: {error}"));
        let snapshot = current_snapshot(&document, case);
        assert_eq!(
            snapshot["summary"]["total-records"].as_str(),
            Some(rows.to_string().as_str()),
            "case {case:?}: expected the snapshot to summarise every committed row, got {snapshot}"
        );

        // The manifest list that snapshot names, and the manifests it names.
        let manifest_list = snapshot["manifest-list"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the snapshot names a manifest list"))
            .to_string();
        let (body, content_type) =
            walked_object(&router, &manifest_list, "manifest list", case).await;
        assert_eq!(
            content_type, tables_store::MANIFEST_CONTENT_TYPE,
            "case {case:?}: expected the manifest list served as an Avro container, got \
             {content_type:?}"
        );
        let listed = avro_entries(&body, "manifest list", case);
        assert!(
            !listed.is_empty(),
            "case {case:?}: expected the manifest list to name at least one manifest"
        );

        // The data objects those manifests name, and the rows they hold.
        let mut walked = 0usize;
        let mut held: BTreeMap<i64, String> = BTreeMap::new();
        for entry in &listed {
            let manifest = avro_text(entry, "manifest_path")
                .unwrap_or_else(|| panic!("case {case:?}: every list entry names a manifest"));
            let (body, content_type) = walked_object(&router, &manifest, "manifest", case).await;
            assert_eq!(
                content_type,
                tables_store::MANIFEST_CONTENT_TYPE,
                "case {case:?}: expected the manifest served as an Avro container, got \
                 {content_type:?}"
            );
            for file in avro_entries(&body, "manifest", case) {
                let data_file = avro_member(&file, "data_file")
                    .unwrap_or_else(|| panic!("case {case:?}: every entry names a data file"));
                let path = avro_text(&data_file, "file_path")
                    .unwrap_or_else(|| panic!("case {case:?}: every data file has a path"));
                let (body, content_type) =
                    walked_object(&router, &path, "data object", case).await;
                assert_eq!(
                    content_type,
                    tables_store::DATA_FILE_CONTENT_TYPE,
                    "case {case:?}: expected the data object served as Parquet, got \
                     {content_type:?}"
                );
                walked += 1;
                held.extend(parquet_rows(body, case));
            }
        }
        assert_eq!(
            walked, data_objects,
            "case {case:?}: expected the chain to reach {data_objects} data objects, got {walked}"
        );
        assert_eq!(
            held,
            expected_rows(rows),
            "case {case:?}: expected the data objects to hold exactly the rows committed"
        );
    }
}
