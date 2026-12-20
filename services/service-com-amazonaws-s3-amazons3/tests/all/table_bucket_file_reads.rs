// SPDX-License-Identifier: CC0-1.0

//! The FILES of an Amazon S3 Tables table, read through this API.
//!
//! The rule under test: **a table bucket keeps its tables' files in Amazon S3,
//! so the object a table's `metadataLocation` names is READ through this
//! service — it answers the table's current Iceberg metadata document, as JSON,
//! with the entity tag of those bytes, and it answers the same facts to a HEAD
//! of the same address as to a GET of it.** The document is the one the service
//! that owns the table holds, so what a client reads back after following the
//! pointer describes the data the table really holds.
//!
//! The rows differ along what the rule generalises over: how much data the table
//! holds, how many commits have been made to it (which is which metadata file
//! the table is currently described by), and the columns its schema declares.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use md5::{Digest as _, Md5};
use service_com_amazonaws_s3tables_s3tablebuckets::state as tables_store;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router_with_engine, send_bytes, send_bytes_signed, Answer};

/// The Region the table bucket of every row stands in.
const REGION: &str = "us-east-1";

/// How far in the past each seeded migration was accepted, so every state the
/// clock owes it — and the data commit its success stands for — is already due
/// at the first read of it. Nothing sleeps.
const ACCEPTED_AGO: Duration = Duration::from_secs(600);

/// One row of the table below.
///
/// `pub(crate)`, with [`migrated_table`], so the suite that streams rows into such
/// a table seeds its table through the same one constructor.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    /// The table bucket the table stands in, and the table's coordinates in it.
    pub(crate) bucket: &'static str,
    pub(crate) namespace: &'static str,
    pub(crate) table: &'static str,
    /// The columns the source table declared, as `(name, the type the catalog
    /// records)`.
    pub(crate) columns: &'static [(&'static str, &'static str)],
    /// The records and the planned objects each migration of the table moved: one
    /// entry per migration, so a row with two of them is a table a sync has
    /// committed to as well.
    pub(crate) commits: &'static [(u64, u64)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a table one migration committed data to",
            bucket: "table-files-started",
            namespace: "inventory",
            table: "parts",
            columns: &[("item_id", "bigint"), ("label", "string")],
            commits: &[(3, 1)],
        },
        Row {
            case: "a table a sync has committed to as well",
            bucket: "table-files-synced",
            namespace: "inventory",
            table: "parts",
            columns: &[("item_id", "bigint"), ("label", "string")],
            commits: &[(3, 1), (5, 2)],
        },
        Row {
            case: "a table of one column holding a great many records",
            bucket: "table-files-wide",
            namespace: "events",
            table: "clicks",
            columns: &[("at", "timestamp")],
            commits: &[(1_000_000, 12)],
        },
    ]
}

/// Seed the S3 Tables store with a table bucket holding `namespace`, a table a
/// migration created in it, and one migration per entry of `commits` — each
/// accepted far enough back that the clock has already run it to success and
/// committed its data. Answer where the table's metadata document stands and the
/// document the Iceberg catalog holds for it.
pub(crate) fn migrated_table(
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
) -> (String, ::serde_json::Value) {
    let tables = tables_store::service_state(&**engine).expect("the S3 Tables store is mounted");
    let accepted = SystemTime::now() - ACCEPTED_AGO;
    let mut table_arn = String::new();
    for (position, (records, planned)) in row.commits.iter().enumerate() {
        let mut store = tables.lock();
        if position == 0 {
            let bucket_arn = store
                .ensure_service_managed_namespace(REGION, row.bucket, row.namespace, accepted)
                .expect("the table bucket and its namespace are created");
            table_arn = store
                .create_migration_table(
                    &bucket_arn,
                    row.namespace,
                    row.table,
                    None,
                    None,
                    BTreeMap::new(),
                    accepted,
                )
                .expect("the namespace was just created");
        }
        let id = store.mint_migration_id();
        store.record_migration(tables_store::Migration {
            id,
            migration_type: if position == 0 {
                tables_store::MigrationType::Start
            } else {
                tables_store::MigrationType::Sync
            },
            table_bucket_arn: tables_store::table_bucket_arn(REGION, row.bucket),
            namespace: row.namespace.to_string(),
            name: row.table.to_string(),
            table_arn: table_arn.clone(),
            role_arn: format!(
                "arn:aws:iam::{}:role/s3tables-migration",
                ::engine::emulator_account_id()
            ),
            review_migration_plan: false,
            source: tables_store::MigrationSource::GlueTable(
                tables_store::GlueTableSourceRecord {
                    catalog_id: ::engine::emulator_account_id().to_string(),
                    database_name: row.namespace.to_string(),
                    table_name: row.table.to_string(),
                },
            ),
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
                scanned: *planned,
                planned: *planned,
                partitions: 0,
                records: *records,
            }),
            source_columns: row
                .columns
                .iter()
                .map(|(name, declared)| tables_store::SourceTableColumn {
                    name: (*name).to_string(),
                    data_type: (*declared).to_string(),
                })
                .collect(),
            // No object of the source is named here: this suite arranges the
            // counts a commit is made from, not the objects a migration's own
            // report carries a row for.
            scanned_objects: Vec::new(),
            attempted_data_migration: false,
            committed_at: None,
            report_objects: tables_store::WrittenReports::default(),
        });
        // The states the clock owes, and the data commit each success stands
        // for, materialised exactly as a read of the migration materialises them.
        store.advance_migrations_due(SystemTime::now());
    }
    let store = tables.lock();
    let table = store
        .table_by_arn(&table_arn)
        .expect("the migration created the table");
    let location = table
        .metadata_location
        .clone()
        .expect("a migration that committed data leaves a metadata document");
    let document = table
        .iceberg
        .as_ref()
        .expect("the committed table carries its metadata")
        .document();
    (location, document)
}

/// The bucket and the key the `s3://` location `location` names.
///
/// `pub(crate)`, like the two readers below it: the suite that streams rows into
/// such a table reads its objects through the same helpers rather than standing
/// up a second reading of a warehouse location.
pub(crate) fn bucket_and_key(location: &str) -> (String, String) {
    let under = location
        .strip_prefix("s3://")
        .unwrap_or_else(|| panic!("a table's metadata location is an S3 URI, got {location:?}"));
    let (bucket, key) = under
        .split_once('/')
        .unwrap_or_else(|| panic!("a table's metadata location names an object, got {location:?}"));
    (bucket.to_string(), key.to_string())
}

/// Read the object `key` of `bucket` the way a client that followed a table's
/// metadata pointer reads it: with the credential every request of this harness
/// presents.
pub(crate) async fn read_object(
    router: &MultiServiceRouter,
    method: &str,
    bucket: &str,
    key: &str,
) -> Answer {
    send_bytes(router, method, &format!("/{bucket}/{key}"), &[], &[]).await
}

/// The same read made by a caller presenting NO credential at all — the
/// anonymous caller, which is what the empty `Authorization` header stands for
/// ([`service_com_amazonaws_s3_amazons3::state::request_is_anonymous`]).
pub(crate) async fn read_object_anonymously(
    router: &MultiServiceRouter,
    method: &str,
    bucket: &str,
    key: &str,
) -> Answer {
    send_bytes_signed(
        router,
        "",
        method,
        "s3.us-east-1.amazonaws.com",
        &format!("/{bucket}/{key}"),
        &[],
        &[],
    )
    .await
}

#[tokio::test]
async fn a_tables_metadata_document_is_read_through_the_object_store() {
    let (router, engine) = router_with_engine();
    for row in rows() {
        let case = row.case;
        let (location, document) = migrated_table(&engine, &row);
        let (bucket, key) = bucket_and_key(&location);

        let answer = read_object(&router, "GET", &bucket, &key).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the table's metadata document at {location}, got {status} \
             {body}",
            status = answer.status,
            body = String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.header("content-type").as_deref(),
            Some("application/json"),
            "case {case:?}: expected the metadata document served as JSON, got {headers:?}",
            headers = answer.headers
        );
        let served: ::serde_json::Value = ::serde_json::from_slice(&answer.body)
            .unwrap_or_else(|error| panic!("case {case:?}: the object is a JSON document: {error}"));
        assert_eq!(
            served, document,
            "case {case:?}: expected the document the table's own catalog holds, got {served}"
        );
        // The records the document reports are the records every migration of the
        // table committed, and the bytes carry the entity tag of their own digest.
        let (records, _) = row.commits.last().copied().unwrap_or_default();
        let current = served["current-snapshot-id"].as_i64().unwrap_or_default();
        let total = served["snapshots"]
            .as_array()
            .and_then(|snapshots| {
                snapshots
                    .iter()
                    .find(|snapshot| snapshot["snapshot-id"].as_i64() == Some(current))
            })
            .and_then(|snapshot| snapshot["summary"]["total-records"].as_str())
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            total,
            records.to_string(),
            "case {case:?}: expected the table's current snapshot to hold {records} records, got \
             {served}"
        );
        assert_eq!(
            answer.header("etag"),
            Some(format!("\"{}\"", hex::encode(Md5::digest(&answer.body)))),
            "case {case:?}: expected the entity tag of the document's own bytes, got {headers:?}",
            headers = answer.headers
        );
        assert_eq!(
            answer.header("content-length"),
            Some(answer.body.len().to_string()),
            "case {case:?}: expected the length of the document, got {headers:?}",
            headers = answer.headers
        );

        // A HEAD of the same address answers the same facts about it, with no
        // document.
        let headed = read_object(&router, "HEAD", &bucket, &key).await;
        assert_eq!(
            headed.status, 200,
            "case {case:?}: expected a HEAD of {location} to be answered, got {status}",
            status = headed.status
        );
        for header in ["etag", "content-type", "content-length"] {
            assert_eq!(
                headed.header(header),
                answer.header(header),
                "case {case:?}: expected a HEAD to report the same {header} as a GET, got \
                 {headers:?}",
                headers = headed.headers
            );
        }
        assert!(
            headed.body.is_empty(),
            "case {case:?}: expected no document on a HEAD, got {body}",
            body = String::from_utf8_lossy(&headed.body)
        );

        // A table bucket's storage is never public: a caller presenting no
        // credential at all speaks for nobody, so neither method answers it
        // anything about the file.
        for method in ["GET", "HEAD"] {
            let anonymous = read_object_anonymously(&router, method, &bucket, &key).await;
            assert_eq!(
                anonymous.status,
                403,
                "case {case:?}: expected an unsigned {method} of {location} to be refused, got \
                 {status} {body}",
                status = anonymous.status,
                body = String::from_utf8_lossy(&anonymous.body)
            );
            assert_eq!(
                anonymous.error_code(),
                "AccessDenied",
                "case {case:?}: expected S3's authorization code on an unsigned {method}, got \
                 {body}",
                body = String::from_utf8_lossy(&anonymous.body)
            );
            assert!(
                !String::from_utf8_lossy(&anonymous.body).contains("table-uuid"),
                "case {case:?}: expected nothing of the document in the refusal, got {body}",
                body = String::from_utf8_lossy(&anonymous.body)
            );
        }
    }
}
