// SPDX-License-Identifier: CC0-1.0

//! The OBJECTS a succeeded table migration leaves in its destination table's
//! warehouse storage, and the walk a reader of that table makes over them.
//!
//! The rule under test: **a commit that puts data in a table materialises, in
//! that table's warehouse storage, every object the metadata document it writes
//! refers to — the manifest list the current snapshot names, the manifests that
//! list names, and the data objects those manifests name — so a reader that
//! follows `GetTableMetadataLocation` to the document, the document to the
//! snapshot's manifest list, that list to its manifests and those to their data
//! objects reaches the rows, and no location the document names is one nothing
//! stands at.** For a MIGRATION the data objects are the source's own: a source
//! table's "data is stored as Parquet" (`GlueTableSource`), which is the format a
//! table's data files are written in, so the data file the destination table
//! holds for a planned source object is that object, standing under the table's
//! `data/` prefix at the source object's own key — which is also why migrating
//! the same source object again replaces that file rather than adding a second
//! copy of its rows.
//!
//! The rows span what the rule generalises over: how many planned objects the
//! migration moved, how many records each of them holds (including none), how
//! deep under the source table's location they stood, an object the plan does not
//! cover, and a planned object whose bytes the scan kept nothing of.
//!
//! What the SOURCE holds is read where those objects stand, by the scan a start
//! or a sync performs ([`s3tables::state::scanned_source`]); the cases below
//! stand the migration's record up with the objects a scan of such a source kept,
//! so the commit the clock owes is exercised without a Data Catalog and an object
//! store in the harness. Every expectation is a fact about those objects — the
//! bytes a Parquet writer wrote and the rows it was given — and none is a value
//! this emulator invented.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_s3tables_s3tablebuckets as s3tables;

use super::harness::{
    await_migration_state, migration_role_arn, served, Emulator, MIGRATION_REPORT_BUCKET,
};

use s3tables::state::{
    service_state, Cell, DataColumn, DataColumnType, DataMigration, GlueTableSourceRecord,
    Migration, MigrationReports, MigrationSource, MigrationState, MigrationType,
    ScannedSourceObject, SourceObjects, SourceTableColumn, WrittenReports,
};

/// The Region every case is addressed in.
const REGION: &str = "us-east-1";

/// How far in the past a seeded migration was accepted, so that every state the
/// clock owes it — up to and including its success, and the data commit that
/// success stands for — is already due at the first read. Nothing sleeps.
const STARTED_AGO: Duration = Duration::from_secs(600);

/// The columns every source table of this suite declares, as the Data Catalog
/// declares them: the name and the Hive type beside it.
const SOURCE_COLUMNS: [(&str, &str); 2] = [("id", "int"), ("label", "string")];

/// The namespace every destination table of this suite is created in, and the
/// table's own name.
const NAMESPACE: &str = "inventory";
/// See [`NAMESPACE`].
const TABLE: &str = "parts";

/// One object standing under a source table's location.
struct SourceObject {
    /// The object's key, relative to the source table's own location.
    key: &'static str,
    /// Whether the migration's plan covers it.
    planned: bool,
    /// How many records it holds.
    records: usize,
    /// Whether the scan of the source kept the object's bytes to write into the
    /// destination table — false for an object that is no data file of the
    /// destination's own format, or that stands past the bytes one scan keeps.
    kept: bool,
}

/// One row of the table below.
struct Case {
    case: &'static str,
    /// The table bucket this case migrates into.
    bucket: &'static str,
    /// The objects standing under its source table's location.
    objects: &'static [SourceObject],
}

/// The rows: they differ along how many planned objects the migration moved, the
/// records each holds, where it stood under the source location, and whether the
/// plan covers it and the scan kept it.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "one planned object holding three records",
            bucket: "migration-objects-one",
            objects: &[SourceObject {
                key: "part-00000.parquet",
                planned: true,
                records: 3,
                kept: true,
            }],
        },
        Case {
            case: "several planned objects, one of them under a partition prefix and one \
                   holding no record",
            bucket: "migration-objects-several",
            objects: &[
                SourceObject {
                    key: "part-00000.parquet",
                    planned: true,
                    records: 2,
                    kept: true,
                },
                SourceObject {
                    key: "dt=2026-01-01/part-00000.parquet",
                    planned: true,
                    records: 4,
                    kept: true,
                },
                SourceObject {
                    key: "nested/part-00001.parquet",
                    planned: true,
                    records: 0,
                    kept: true,
                },
            ],
        },
        Case {
            case: "a marker the plan covers none of, beside one planned object",
            bucket: "migration-objects-marker",
            objects: &[
                SourceObject {
                    key: "_SUCCESS",
                    planned: false,
                    records: 0,
                    kept: false,
                },
                SourceObject {
                    key: "part-00000.parquet",
                    planned: true,
                    records: 1,
                    kept: true,
                },
            ],
        },
        Case {
            case: "a planned object whose bytes the scan kept nothing of",
            bucket: "migration-objects-unkept",
            objects: &[SourceObject {
                key: "part-00000.parquet",
                planned: true,
                records: 5,
                kept: false,
            }],
        },
    ]
}

/// The values the row `index` of the source object `object` holds: the label the
/// row carries and the id beside it.
///
/// The label names the object the row stands in, so no two source objects hold a
/// row the other also holds and a row read back names where it came from.
fn row_values(object: &str, index: usize) -> (String, i32) {
    (
        format!("{object}#{index}"),
        i32::try_from(index + 1).unwrap_or(i32::MAX),
    )
}

/// The columns a data object of this suite is written with, as the table's
/// metadata states them.
fn data_columns() -> Vec<DataColumn> {
    SOURCE_COLUMNS
        .iter()
        .map(|(name, declared)| DataColumn {
            name: (*name).to_string(),
            column_type: DataColumnType::of(declared)
                .unwrap_or_else(|| panic!("{declared} names a leaf of a data object")),
        })
        .collect()
}

/// The bytes of the Apache Parquet object standing at `key` of a source table,
/// holding `records` rows — written by the format's own implementation, so what
/// the migration moves is a real data file and the rows read back below are the
/// ones this object was written with.
async fn source_object_body(key: &str, records: usize) -> Vec<u8> {
    let rows: Vec<Vec<Cell>> = (0..records)
        .map(|index| {
            let (label, id) = row_values(key, index);
            vec![Cell::Int32(id), Cell::Text(label)]
        })
        .collect();
    s3tables::state::data_file_body("rows", &data_columns(), &rows)
        .await
        .unwrap_or_else(|| panic!("the source object {key} is written as a Parquet file"))
}

/// Create the table bucket `bucket` holding [`NAMESPACE`], and answer its ARN.
async fn create_bucket(emulator: &Emulator, bucket: &str) -> String {
    let created = served(
        emulator
            .create_table_bucket(REGION, &serde_json::json!({ "name": bucket }))
            .await,
        "CreateTableBucket",
        bucket,
    );
    let bucket_arn = created.text("arn");
    served(
        emulator
            .create_namespace(
                REGION,
                &bucket_arn,
                &serde_json::json!({ "namespace": [NAMESPACE] }),
            )
            .await,
        "CreateNamespace",
        NAMESPACE,
    );
    bucket_arn
}

/// The objects a scan of a source holding `objects` found there, with the bytes
/// of each one it kept.
async fn scanned_objects(objects: &[SourceObject]) -> Vec<ScannedSourceObject> {
    let mut scanned = Vec::with_capacity(objects.len());
    for object in objects {
        let body = source_object_body(object.key, object.records).await;
        scanned.push(ScannedSourceObject {
            key: object.key.to_string(),
            planned: object.planned,
            records: u64::try_from(object.records).unwrap_or_default(),
            data: object.kept.then_some(body),
        });
    }
    scanned
}

/// What a scan counted over `objects`: every object it found, the ones the plan
/// covers, and the records those hold.
fn source_objects(objects: &[SourceObject]) -> SourceObjects {
    SourceObjects {
        scanned: u64::try_from(objects.len()).unwrap_or_default(),
        planned: objects.iter().filter(|object| object.planned).count() as u64,
        partitions: 0,
        records: objects
            .iter()
            .filter(|object| object.planned)
            .map(|object| u64::try_from(object.records).unwrap_or_default())
            .sum(),
    }
}

/// Stand up the record a migration of `objects` into [`NAMESPACE`]/[`TABLE`]
/// leaves behind, with the destination table it creates, and answer
/// `(migrationId, tableARN)`.
///
/// The record is the one `StartTableMigration` writes — accepted in the state the
/// model documents, with what its scan of the source found — dated far enough
/// back that every state the clock owes it is already due.
fn seed_migration(
    emulator: &Emulator,
    bucket_arn: &str,
    objects: &[SourceObject],
    scanned: Vec<ScannedSourceObject>,
    migration_type: MigrationType,
    destination: Option<&str>,
) -> (String, String) {
    let state = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
    let mut store = state.lock();
    let accepted = SystemTime::now() - STARTED_AGO;
    // A sync migrates into the table the earlier migration created; a start
    // creates it.
    let table_arn = match destination {
        Some(table_arn) => table_arn.to_string(),
        None => store
            .create_migration_table(
                bucket_arn,
                NAMESPACE,
                TABLE,
                None,
                None,
                BTreeMap::new(),
                accepted,
            )
            .expect("the bucket and the namespace were just created"),
    };
    let id = store.mint_migration_id();
    let migration_id = store.record_migration(Migration {
        id,
        migration_type,
        table_bucket_arn: bucket_arn.to_string(),
        namespace: NAMESPACE.to_string(),
        name: TABLE.to_string(),
        table_arn: table_arn.clone(),
        role_arn: migration_role_arn(),
        review_migration_plan: false,
        source: MigrationSource::GlueTable(GlueTableSourceRecord {
            catalog_id: "000000000000".to_string(),
            database_name: NAMESPACE.to_string(),
            table_name: TABLE.to_string(),
        }),
        data_migration: DataMigration::default(),
        reports: MigrationReports {
            bucket: MIGRATION_REPORT_BUCKET.to_string(),
            table_compatibility_prefix: None,
            object_compatibility_prefix: None,
            object_migration_prefix: None,
        },
        created_at: accepted,
        state: MigrationState::New,
        state_updated_at: accepted,
        has_valid_plan: None,
        sequence: 0,
        source_objects: Some(source_objects(objects)),
        source_columns: SOURCE_COLUMNS
            .iter()
            .map(|(name, declared)| SourceTableColumn {
                name: (*name).to_string(),
                data_type: (*declared).to_string(),
            })
            .collect(),
        scanned_objects: scanned,
        attempted_data_migration: false,
        committed_at: None,
        report_objects: WrittenReports::default(),
    });
    (migration_id, table_arn)
}

/// The bytes of the object standing at `location` in the table's warehouse
/// storage, read out of the store that owns the table's files, and `None` for a
/// location nothing stands at.
fn warehouse_object(emulator: &Emulator, table_arn: &str, location: &str) -> Option<Vec<u8>> {
    let state = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
    let store = state.lock();
    let table = store.table_by_arn(table_arn).expect("the table is resident");
    // An object stands under a KEY of the table's warehouse; the location the
    // metadata names it by is that key under the warehouse location.
    location
        .strip_prefix(&format!("{}/", table.warehouse_location))
        .and_then(|key| table.warehouse_objects.get(key))
        .map(|object| object.body.clone())
}

/// The same, failing the case when nothing stands there — which is the rule's own
/// assertion: a location the table's metadata names is a location the storage
/// answers for.
fn served_object(emulator: &Emulator, table_arn: &str, location: &str, case: &str) -> Vec<u8> {
    warehouse_object(emulator, table_arn, location).unwrap_or_else(|| {
        panic!("case {case:?}: expected an object to stand at {location}, the table's warehouse \
                storage holds none")
    })
}

/// The warehouse location of the table `table_arn`.
fn warehouse_location(emulator: &Emulator, table_arn: &str) -> String {
    let state = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
    let store = state.lock();
    store
        .table_by_arn(table_arn)
        .expect("the table is resident")
        .warehouse_location
        .clone()
}

/// The `member` of an Avro record the reader handed back, as text.
fn avro_text(entry: &::apache_avro::types::Value, member: &str) -> Option<String> {
    avro_member(entry, member).and_then(|value| match value {
        ::apache_avro::types::Value::String(text) => Some(text),
        _ => None,
    })
}

/// The `member` of an Avro record, whatever it holds.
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

/// Every entry of the Avro container `body`.
fn avro_entries(body: &[u8], case: &str) -> Vec<::apache_avro::types::Value> {
    ::apache_avro::Reader::new(body)
        .unwrap_or_else(|error| panic!("case {case:?}: the Avro container reads back: {error}"))
        .map(|entry| {
            entry.unwrap_or_else(|error| panic!("case {case:?}: every entry reads back: {error}"))
        })
        .collect()
}

/// The rows the Parquet object `body` holds, as the id each of them carries,
/// keyed by its label.
fn parquet_rows(body: Vec<u8>, case: &str) -> BTreeMap<String, i32> {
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
        let mut id = None;
        let mut label = None;
        for (name, field) in row.get_column_iter() {
            match (name.as_str(), field) {
                ("id", Field::Int(held)) => id = Some(*held),
                ("label", Field::Str(held)) => label = Some(held.clone()),
                (_, Field::Null) => {}
                (name, other) => panic!(
                    "case {case:?}: the column {name} holds a value of another type: {other:?}"
                ),
            }
        }
        let label = label.unwrap_or_else(|| panic!("case {case:?}: every row carries its label"));
        held.insert(label, id.unwrap_or_default());
    }
    held
}

/// The snapshot the table's metadata document states as its current one, read
/// through the Iceberg catalog's own table endpoint.
async fn current_snapshot(emulator: &Emulator, bucket_arn: &str, case: &str) -> serde_json::Value {
    let loaded = served(
        emulator.load_table(REGION, bucket_arn, NAMESPACE, TABLE).await,
        "LoadTable",
        case,
    );
    let document = loaded.body["metadata"].clone();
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

/// Walk the chain the table's current snapshot opens — its manifest list, the
/// manifests that list names and the data objects those name — and answer the
/// locations of the data objects beside the rows they hold.
///
/// Every location walked is asserted to stand in the table's warehouse storage,
/// which is the rule under test.
async fn walked_data_objects(
    emulator: &Emulator,
    bucket_arn: &str,
    table_arn: &str,
    case: &str,
) -> (Vec<(String, i64)>, BTreeMap<String, i32>) {
    let snapshot = current_snapshot(emulator, bucket_arn, case).await;
    let manifest_list = snapshot["manifest-list"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the snapshot names a manifest list: {snapshot}"))
        .to_string();
    let listed = avro_entries(
        &served_object(emulator, table_arn, &manifest_list, case),
        case,
    );
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected the migration's commit to name one manifest, got {actual}",
        actual = listed.len()
    );
    let mut files: Vec<(String, i64)> = Vec::new();
    let mut rows: BTreeMap<String, i32> = BTreeMap::new();
    for entry in &listed {
        let manifest = avro_text(entry, "manifest_path")
            .unwrap_or_else(|| panic!("case {case:?}: every list entry names a manifest"));
        for held in avro_entries(&served_object(emulator, table_arn, &manifest, case), case) {
            let data_file = avro_member(&held, "data_file")
                .unwrap_or_else(|| panic!("case {case:?}: every manifest entry names a data file"));
            let path = avro_text(&data_file, "file_path")
                .unwrap_or_else(|| panic!("case {case:?}: every data file has a path"));
            assert_eq!(
                avro_text(&data_file, "file_format"),
                Some("PARQUET".to_string()),
                "case {case:?}: expected the format a table's data objects are stored in, got \
                 {data_file:?}"
            );
            let records = match avro_member(&data_file, "record_count") {
                Some(::apache_avro::types::Value::Long(records)) => records,
                other => panic!("case {case:?}: the entry of {path} states no record count: {other:?}"),
            };
            rows.extend(parquet_rows(
                served_object(emulator, table_arn, &path, case),
                case,
            ));
            files.push((path, records));
        }
    }
    (files, rows)
}

#[tokio::test]
async fn a_succeeded_migration_leaves_the_objects_its_metadata_names() {
    let emulator = Emulator::new();
    for case in cases() {
        let Case {
            case: name,
            bucket,
            objects,
        } = case;
        let bucket_arn = create_bucket(&emulator, bucket).await;
        let scanned = scanned_objects(objects).await;
        let (migration_id, table_arn) = seed_migration(
            &emulator,
            &bucket_arn,
            objects,
            scanned.clone(),
            MigrationType::Start,
            None,
        );
        await_migration_state(&emulator, REGION, &migration_id, "succeeded", name).await;

        // The control plane reports where the table's metadata document stands,
        // and the document that location names is served from the table's own
        // record.
        let located = served(
            emulator
                .get_table_metadata_location(REGION, &bucket_arn, NAMESPACE, TABLE)
                .await,
            "GetTableMetadataLocation",
            name,
        );
        let metadata_location = located.optional_text("metadataLocation").unwrap_or_else(|| {
            panic!(
                "case {name:?}: expected a metadataLocation for the migrated table, got {body}",
                body = located.body
            )
        });
        assert!(
            metadata_location.starts_with(&format!("{}/", located.text("warehouseLocation"))),
            "case {name:?}: expected the metadata file under the table's warehouse, got \
             {metadata_location:?}"
        );

        // The chain that document opens: every object it names stands in the
        // table's warehouse storage.
        let (files, rows) = walked_data_objects(&emulator, &bucket_arn, &table_arn, name).await;

        // One data object per planned source object the scan kept, standing at
        // that object's own key under the table's data prefix, with the records
        // that object held.
        let warehouse = warehouse_location(&emulator, &table_arn);
        let migrated: Vec<&SourceObject> = objects
            .iter()
            .filter(|object| object.planned && object.kept)
            .collect();
        let expected_files: Vec<(String, i64)> = migrated
            .iter()
            .map(|object| {
                (
                    format!("{warehouse}/data/{key}", key = object.key),
                    i64::try_from(object.records).unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(
            files, expected_files,
            "case {name:?}: expected one data object per migrated source object, each at that \
             object's own key with its own records, got {files:?}"
        );

        // And those objects hold exactly the rows the source objects held — the
        // bytes of the source object itself.
        let mut expected_rows: BTreeMap<String, i32> = BTreeMap::new();
        for object in &migrated {
            for index in 0..object.records {
                let (label, id) = row_values(object.key, index);
                expected_rows.insert(label, id);
            }
            let stored = served_object(
                &emulator,
                &table_arn,
                &format!("{warehouse}/data/{key}", key = object.key),
                name,
            );
            let source = scanned
                .iter()
                .find(|held| held.key == object.key)
                .and_then(|held| held.data.clone())
                .unwrap_or_else(|| panic!("case {name:?}: the scan kept {}", object.key));
            assert_eq!(
                stored, source,
                "case {name:?}: expected the data object of {key} to be the source object's own \
                 bytes",
                key = object.key
            );
        }
        assert_eq!(
            rows, expected_rows,
            "case {name:?}: expected the data objects to hold exactly the records of the source \
             objects the migration moved"
        );

        // Nothing stands for an object the migration did not move.
        for object in objects
            .iter()
            .filter(|object| !(object.planned && object.kept))
        {
            let location = format!("{warehouse}/data/{key}", key = object.key);
            assert_eq!(
                warehouse_object(&emulator, &table_arn, &location),
                None,
                "case {name:?}: expected no data object for {key}, which the migration did not \
                 move",
                key = object.key
            );
        }
    }
}

/// The source as a sync of it finds it: the object the start migrated, holding
/// the same records, beside one that arrived after it.
const SYNCED_SOURCE: [SourceObject; 2] = [
    SourceObject {
        key: "part-00000.parquet",
        planned: true,
        records: 3,
        kept: true,
    },
    SourceObject {
        key: "part-00001.parquet",
        planned: true,
        records: 2,
        kept: true,
    },
];

#[tokio::test]
async fn a_sync_leaves_one_data_object_per_source_object() {
    let emulator = Emulator::new();
    let case = "a sync of a source the start already migrated an object of";
    let bucket_arn = create_bucket(&emulator, "migration-objects-synced").await;
    let started = &SYNCED_SOURCE[..1];
    let (start_id, table_arn) = seed_migration(
        &emulator,
        &bucket_arn,
        started,
        scanned_objects(started).await,
        MigrationType::Start,
        None,
    );
    await_migration_state(&emulator, REGION, &start_id, "succeeded", case).await;
    let (first, _) = walked_data_objects(&emulator, &bucket_arn, &table_arn, case).await;
    assert_eq!(
        first.len(),
        1,
        "case {case:?}: expected the start's one data object, got {first:?}"
    );

    // The sync migrates the source as it then stands, "including objects that
    // earlier migrations migrated" (`MigrationStats`): the object the start moved
    // is one data object of the table still, not two.
    let synced = &SYNCED_SOURCE[..];
    let (sync_id, _) = seed_migration(
        &emulator,
        &bucket_arn,
        synced,
        scanned_objects(synced).await,
        MigrationType::Sync,
        Some(&table_arn),
    );
    await_migration_state(&emulator, REGION, &sync_id, "succeeded", case).await;
    let (files, rows) = walked_data_objects(&emulator, &bucket_arn, &table_arn, case).await;
    let warehouse = warehouse_location(&emulator, &table_arn);
    let expected_files: Vec<(String, i64)> = synced
        .iter()
        .map(|object| {
            (
                format!("{warehouse}/data/{key}", key = object.key),
                i64::try_from(object.records).unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        files, expected_files,
        "case {case:?}: expected one data object per source object the sync migrated, got {files:?}"
    );
    let mut expected_rows: BTreeMap<String, i32> = BTreeMap::new();
    for object in synced {
        for index in 0..object.records {
            let (label, id) = row_values(object.key, index);
            expected_rows.insert(label, id);
        }
    }
    assert_eq!(
        rows, expected_rows,
        "case {case:?}: expected the table's data objects to hold the records of every object the \
         sync migrated"
    );
}
