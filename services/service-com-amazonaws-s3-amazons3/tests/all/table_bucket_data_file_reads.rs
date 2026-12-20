// SPDX-License-Identifier: CC0-1.0

//! The DATA FILES and manifests of an Amazon S3 Tables table, read through this
//! API.
//!
//! The rule under test: **every object a commit of such a table wrote stands in
//! the table bucket's storage and is READ through this service** — the manifest
//! list the table's current snapshot names, the manifests that list names and the
//! data objects holding the table's rows, each answered with the media type the
//! service that owns the table stored it under and with the entity tag of its own
//! bytes, and none of them to a caller presenting no credential at all. A reader
//! that follows `GetTableMetadataLocation` therefore reaches the rows, object by
//! object, instead of a pointer chain that ends in an object that is not there.
//!
//! The rows differ along what the rule generalises over: the KIND of object the
//! address names (a manifest list, a manifest, a data object), which is what
//! decides the media type it is served under.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use md5::{Digest as _, Md5};
use service_com_amazonaws_s3tables_s3tablebuckets::state as tables_store;

use super::bucket_lifecycle::router_with_engine;
use super::table_bucket_file_reads::{
    bucket_and_key, migrated_table, read_object, read_object_anonymously, Row,
};

/// How far in the past the streamed write was made, so the commit its channel
/// owes is already due at the first read of the table. Nothing sleeps.
const WRITTEN_AGO: Duration = Duration::from_secs(600);

/// The table this suite streams rows into: one a migration created, so its
/// Iceberg metadata document is the one that service's own commit wrote.
fn streamed_table() -> Row {
    Row {
        case: "a table a streamed write committed rows to",
        bucket: "table-files-streamed",
        namespace: "inventory",
        table: "parts",
        columns: &[("item_id", "bigint"), ("label", "string")],
        commits: &[(3, 1)],
    }
}

/// The rows this suite streams into the table, as the cells of each row for the
/// table's columns.
fn streamed_rows() -> Vec<Vec<tables_store::Cell>> {
    vec![
        vec![
            tables_store::Cell::Int64(1),
            tables_store::Cell::Text("bolt".to_string()),
        ],
        vec![
            tables_store::Cell::Int64(2),
            tables_store::Cell::Text("washer".to_string()),
        ],
    ]
}

/// What a streamed write and the commit of the table's channel left behind: where
/// the table's current snapshot stands, and the objects it reaches.
struct Committed {
    /// The manifest list the table's current snapshot names.
    manifest_list: String,
    /// The manifests that list names.
    manifests: Vec<String>,
    /// The data objects the write wrote, which those manifests name.
    data_files: Vec<String>,
}

/// Stream [`streamed_rows`] into the table `row` names and let the commit its
/// channel owes fall due, exactly as a `PutRows` write and a later read of the
/// table do: the write encodes the rows into one data object in the table's
/// warehouse storage and buffers it, and the commit writes the manifest and the
/// manifest list that reach it.
async fn streamed_commit(
    engine: &::std::sync::Arc<engine::InMemoryEngine>,
    row: &Row,
) -> (String, Committed) {
    let tables = tables_store::service_state(&**engine).expect("the S3 Tables store is mounted");
    let written = SystemTime::now() - WRITTEN_AGO;
    let table_arn = {
        let store = tables.lock();
        store
            .tables_by_arn
            .iter()
            .find(|(_, location)| {
                location.namespace == row.namespace && location.name == row.table
            })
            .map(|(arn, _)| arn.clone())
            .expect("the migration created the table")
    };
    // The object the write encodes its rows into, written with no store guard
    // held: encoding is the one stretch of work a write does.
    let (data_file_id, warehouse, columns, table_name) = {
        let mut store = tables.lock();
        let data_file_id = store.mint_metadata_id();
        let table = store
            .table_by_arn(&table_arn)
            .expect("the table is resident");
        let columns = table
            .iceberg
            .as_ref()
            .and_then(tables_store::IcebergTableMetadata::current_schema)
            .and_then(tables_store::data_file_columns)
            .expect("the migrated table declares columns a data file is written against");
        (
            data_file_id,
            table.warehouse_location.clone(),
            columns,
            table.name.clone(),
        )
    };
    let rows = streamed_rows();
    let body = tables_store::data_file_body(&table_name, &columns, &rows)
        .await
        .expect("the rows are written as a data object");
    let data_file = {
        let mut store = tables.lock();
        let key = tables_store::data_file_key(&data_file_id);
        let location = tables_store::warehouse_object_location(&warehouse, &key);
        let size_bytes = body.len() as u64;
        let stored = store.put_warehouse_object(
            &warehouse,
            &key,
            tables_store::WarehouseObject {
                body,
                content_type: tables_store::DATA_FILE_CONTENT_TYPE.to_string(),
                written_at: written,
            },
            tables_store::COMMITTED_WAREHOUSE_BUDGET,
        );
        assert_eq!(
            stored,
            tables_store::WarehouseWrite::Stored,
            "the data object the write encodes must be stored, got {stored:?}"
        );
        let table = store
            .table_by_arn_mut(&table_arn)
            .expect("the table is resident");
        let channel = table.channel.get_or_insert_with(|| {
            tables_store::Channel::opened(tables_store::DEFAULT_CHANNEL_ID.to_string(), written)
        });
        channel.record_data_file(
            tables_store::PendingDataFile {
                location: location.clone(),
                records: rows.len() as u64,
                size_bytes,
            },
            written,
        );
        location
    };
    // The commit the clock owes, materialised exactly as a read of the table
    // materialises it.
    tables
        .lock()
        .commit_due_channel_rows(&table_arn, SystemTime::now(), false);

    let store = tables.lock();
    let table = store
        .table_by_arn(&table_arn)
        .expect("the table is resident");
    let metadata = table
        .iceberg
        .as_ref()
        .expect("the committed table carries its metadata");
    let snapshot = metadata
        .current_snapshot()
        .expect("the commit leaves a current snapshot");
    let manifests: Vec<String> = table
        .manifests
        .iter()
        .map(|entry| entry.manifest_path.clone())
        .collect();
    (
        table_arn.clone(),
        Committed {
            manifest_list: snapshot.manifest_list.clone(),
            manifests,
            data_files: vec![data_file],
        },
    )
}

#[tokio::test]
async fn the_objects_a_commit_wrote_are_read_through_the_object_store() {
    let (router, engine) = router_with_engine();
    let row = streamed_table();
    let (_, _) = migrated_table(&engine, &row);
    let (table_arn, committed) = streamed_commit(&engine, &row).await;
    assert!(
        !committed.manifests.is_empty() && !committed.data_files.is_empty(),
        "the commit must leave a manifest and a data object to read, got {manifests:?} and \
         {files:?}",
        manifests = committed.manifests,
        files = committed.data_files
    );

    // (the case, the objects of that kind, the media type they are served under)
    let mut cases: Vec<(&str, Vec<String>, &str)> = vec![
        (
            "the manifest list the current snapshot names",
            vec![committed.manifest_list.clone()],
            tables_store::MANIFEST_CONTENT_TYPE,
        ),
        (
            "the manifests that list names",
            committed.manifests.clone(),
            tables_store::MANIFEST_CONTENT_TYPE,
        ),
        (
            "the data objects those manifests name",
            committed.data_files.clone(),
            tables_store::DATA_FILE_CONTENT_TYPE,
        ),
    ];
    // Every object the chain reaches, read object by object.
    let mut served: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (case, locations, content_type) in cases.drain(..) {
        for location in locations {
            let (bucket, key) = bucket_and_key(&location);
            let answer = read_object(&router, "GET", &bucket, &key).await;
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected the object at {location}, got {status} {body}",
                status = answer.status,
                body = String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                answer.header("content-type").as_deref(),
                Some(content_type),
                "case {case:?}: expected {content_type} at {location}, got {headers:?}",
                headers = answer.headers
            );
            assert_eq!(
                answer.header("etag"),
                Some(format!("\"{}\"", hex::encode(Md5::digest(&answer.body)))),
                "case {case:?}: expected the entity tag of the object's own bytes at {location}"
            );
            assert!(
                !answer.body.is_empty(),
                "case {case:?}: expected the object's bytes at {location}"
            );

            // A HEAD of the same address answers the same facts, with no body.
            let headed = read_object(&router, "HEAD", &bucket, &key).await;
            assert_eq!(
                headed.header("content-type"),
                answer.header("content-type"),
                "case {case:?}: expected a HEAD to report the same media type at {location}"
            );

            // A table bucket's storage is never public.
            let anonymous = read_object_anonymously(&router, "GET", &bucket, &key).await;
            assert_eq!(
                anonymous.status,
                403,
                "case {case:?}: expected an unsigned read of {location} to be refused, got \
                 {status}",
                status = anonymous.status
            );
            served.insert(location, answer.body.to_vec());
        }
    }

    // Every object a reader reached carries the bytes the service that owns the
    // table holds for it: the read answers the object, not a rendering of it.
    let tables =
        tables_store::service_state(&*engine).expect("the S3 Tables store is mounted");
    for (location, body) in &served {
        let store = tables.lock();
        let table = store
            .table_by_arn(&table_arn)
            .expect("the table is resident");
        let held = location
            .strip_prefix(&format!("{}/", table.warehouse_location))
            .and_then(|key| table.warehouse_objects.get(key))
            .unwrap_or_else(|| panic!("the object at {location} stands in the warehouse"))
            .body
            .clone();
        assert_eq!(
            body, &held,
            "expected the bytes the table's storage holds for {location}"
        );
    }

    // And nothing in the table's storage answers for an object no commit wrote.
    let absent = tables_store::warehouse_object_location(
        &tables_store::warehouse_location("0000"),
        &tables_store::data_file_key("never-written"),
    );
    let (bucket, key) = bucket_and_key(&absent);
    let answer = read_object(&router, "GET", &bucket, &key).await;
    assert_ne!(
        answer.status, 200,
        "expected no object for an address no commit of {table_arn} wrote, got {body}",
        body = String::from_utf8_lossy(&answer.body)
    );
}
