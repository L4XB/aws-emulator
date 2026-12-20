// SPDX-License-Identifier: CC0-1.0

//! The Iceberg SCHEMA UPDATE an open-table-format `UpdateTable` commits, and the location a
//! create of such a table has to be able to write its first metadata file at — both driven over
//! the wire with Glue and Amazon S3 mounted on one shared engine.
//!
//! The rules under test:
//!
//! * An `UpdateTable` carrying an `UpdateOpenTableFormatInput` COMMITS the state its updates
//!   define onto the addressed table's Iceberg metadata: the updated document is written as a
//!   NEW metadata file under the table's own location, the file the table stood in is left
//!   exactly as it was, the catalog's `metadata_location` points at the new one and the stored
//!   columns follow the schema the update carried. Each further update commits another file
//!   beside the ones before it, and every one of them is still readable.
//! * The same request against a table that is no open-table-format table is REFUSED
//!   (`InvalidInputException`) and writes no metadata at all: no object under the table's
//!   location, and the stored table left as it was.
//! * A `CreateTable` for an Iceberg table has to write that table's first metadata file, so one
//!   whose location names a bucket the object store does not hold is refused and registers NO
//!   table.
//!
//! The suites are TABLES whose rows differ along what the rules generalise over: the action an
//! update names, how many fields its schema declares, how many updates are committed in
//! sequence, and — for the refusals — what the location names.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::ICEBERG_METADATA_LOCATION_PARAMETER;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, error_code, ok, s3_client};

/// The database every table here is created in.
const DATABASE: &str = "iceberg_update_db";

/// The bucket every table here is located in.
const BUCKET: &str = "iceberg-update-bucket";

/// An emulator with Glue AND Amazon S3 mounted on one shared engine: a table's metadata file is
/// an object of the one store this emulator holds, so the store has to be there for a create or
/// a commit to reach anything.
fn emulator_with_s3() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// Create the bucket the tables are located in.
async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    s3_client(router)
        .create_bucket()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the bucket {bucket} must be created: {error:?}"));
}

/// An `s3://bucket/key` location split into its two parts.
fn split(uri: &str) -> (String, String) {
    let rest = uri
        .strip_prefix("s3://")
        .unwrap_or_else(|| panic!("the location {uri} must be an s3:// URI"));
    let (bucket, key) = rest
        .split_once('/')
        .unwrap_or_else(|| panic!("the location {uri} must name a key"));
    (bucket.to_string(), key.to_string())
}

/// The JSON document stored at `uri`, read back through Amazon S3's own `GetObject` — the read
/// an Iceberg client makes of a `metadata_location`.
async fn stored_document(router: &MultiServiceRouter, case: &str, uri: &str) -> Value {
    let (bucket, key) = split(uri);
    let read = s3_client(router)
        .get_object()
        .bucket(&bucket)
        .key(&key)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the object {uri} the catalog points at must exist: {error:?}")
        });
    let body = read
        .body
        .collect()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the object {uri} must be read: {error}"))
        .to_vec();
    serde_json::from_slice(&body).unwrap_or_else(|error| {
        panic!("case {case:?}: the metadata object at {uri} must be JSON, got {error}")
    })
}

/// Every key the bucket holds under `prefix`.
async fn keys_under(router: &MultiServiceRouter, prefix: &str) -> Vec<String> {
    let listed = s3_client(router)
        .list_objects_v2()
        .bucket(BUCKET)
        .prefix(prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the listing under {prefix} must succeed: {error:?}"));
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// The table `GetTable` reports, which must be served.
async fn stored_table(router: &MultiServiceRouter, case: &str, table: &str) -> Value {
    let (status, read) = call(
        router,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": table }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetTable on {table} must succeed, got {read}"
    );
    read["Table"].clone()
}

/// One field of an Iceberg schema an update carries, as the request states it.
fn schema_field(id: i64, name: &str, declared: &str) -> Value {
    json!({ "Id": id, "Name": name, "Type": declared, "Required": false })
}

/// The `UpdateOpenTableFormatInput` one update submits: the schema it carries, under the action
/// it names, at the table's own location.
fn update_input(action: Option<&str>, location: &str, fields: &[Value]) -> Value {
    let mut update = json!({
        "Location": location,
        "Schema": { "Type": "struct", "SchemaId": 0, "Fields": fields },
    });
    if let Some(action) = action {
        update["Action"] = json!(action);
    }
    json!({
        "UpdateIcebergInput": {
            "UpdateIcebergTableInput": { "Updates": [update] }
        }
    })
}

/// One row of the commit table: the action an update names and the schemas it commits, one per
/// update made in sequence.
struct Commit {
    case: &'static str,
    /// `IcebergTableUpdate$Action`, or `None` to leave the member out.
    action: Option<&'static str>,
    /// One entry per update: the `(name, declared Iceberg type)` fields its schema declares.
    schemas: Vec<Vec<(&'static str, &'static str)>>,
}

/// The commit rows.
fn commits() -> Vec<Commit> {
    vec![
        Commit {
            case: "one add-schema update adding a column",
            action: Some("add-schema"),
            schemas: vec![vec![("id", "string"), ("amount", "long")]],
        },
        Commit {
            case: "an update naming no action at all",
            action: None,
            schemas: vec![vec![("id", "string"), ("city", "string")]],
        },
        Commit {
            case: "two updates committed one after the other",
            action: Some("add-schema"),
            schemas: vec![
                vec![("id", "string"), ("amount", "long")],
                vec![
                    ("id", "string"),
                    ("amount", "long"),
                    ("recorded", "timestamp"),
                ],
            ],
        },
        Commit {
            case: "an update that drops a column from the schema",
            action: Some("add-schema"),
            schemas: vec![vec![("id", "string")]],
        },
    ]
}

/// Create the Iceberg table `table` at `location`, declaring one `id` column.
async fn create_iceberg_table(router: &MultiServiceRouter, table: &str, location: &str) {
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": table,
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": {
                    "Columns": [{ "Name": "id", "Type": "string" }],
                    "Location": location,
                },
            },
            "OpenTableFormatInput": { "IcebergInput": { "MetadataOperation": "CREATE" } },
        }),
    )
    .await;
}

/// The suite's one test, which drives the three rules in turn.
///
/// One test rather than three: each rule stands up its own emulator and takes a handful of
/// calls, so running them in sequence costs the same and adds one unit of concurrency to this
/// crate's test binary rather than three.
#[tokio::test]
async fn an_open_table_format_update_commits_a_successor_metadata_file() {
    a_schema_update_writes_a_successor_and_leaves_the_files_before_it_intact().await;
    a_schema_update_on_a_table_in_no_open_format_is_refused_and_writes_nothing().await;
    an_iceberg_create_at_a_location_in_a_missing_bucket_registers_no_table().await;
}

/// RULE: a schema update commits a NEW metadata file under the table's location, leaves every
/// file before it intact and repoints the catalog — whose columns then follow the schema the
/// update carried.
async fn a_schema_update_writes_a_successor_and_leaves_the_files_before_it_intact() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;

    for (ordinal, row) in commits().iter().enumerate() {
        let case = row.case;
        let table = format!("committed_{ordinal}");
        let location = format!("s3://{BUCKET}/iceberg/{table}");
        create_iceberg_table(&router, &table, &location).await;
        let created = stored_table(&router, case, &table).await;
        let first = created["Parameters"][ICEBERG_METADATA_LOCATION_PARAMETER]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must mint a metadata location"))
            .to_string();
        let first_document = stored_document(&router, case, &first).await;
        let created_version = created["VersionId"].as_str().unwrap_or_default().to_string();

        let mut held = vec![first.clone()];
        for (step, schema) in row.schemas.iter().enumerate() {
            let fields: Vec<Value> = schema
                .iter()
                .enumerate()
                .map(|(position, (name, declared))| {
                    schema_field(position as i64 + 1, name, declared)
                })
                .collect();
            let (status, answered) = call(
                &router,
                "UpdateTable",
                &json!({
                    "DatabaseName": DATABASE,
                    "Name": table,
                    "UpdateOpenTableFormatInput": update_input(row.action, &location, &fields),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?} step {step}: the commit must be served, got {answered}"
            );

            let updated = stored_table(&router, case, &table).await;
            let committed = updated["Parameters"][ICEBERG_METADATA_LOCATION_PARAMETER]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?} step {step}: the table must point at a metadata file")
                })
                .to_string();
            assert!(
                !held.contains(&committed),
                "case {case:?} step {step}: the commit must write a NEW file, got {committed}"
            );
            assert!(
                committed.starts_with(&format!("{location}/metadata/")),
                "case {case:?} step {step}: the file belongs under the table's own location, got \
                 {committed}"
            );
            held.push(committed.clone());

            // The document the commit wrote: the schema the update carried is the table's
            // current one, the schemas before it are still declared, and the file the table
            // stood in is recorded in the metadata log.
            let document = stored_document(&router, case, &committed).await;
            let schemas = document["schemas"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                schemas.len(),
                step + 2,
                "case {case:?} step {step}: every schema the table has stood under is declared, \
                 got {document}"
            );
            let current = document["current-schema-id"].as_i64().unwrap_or_default();
            let declared: Vec<String> = schemas
                .iter()
                .find(|schema| schema["schema-id"].as_i64() == Some(current))
                .and_then(|schema| schema["fields"].as_array().cloned())
                .unwrap_or_default()
                .iter()
                .map(|field| field["name"].as_str().unwrap_or_default().to_string())
                .collect();
            let expected: Vec<String> = schema
                .iter()
                .map(|(name, _declared)| (*name).to_string())
                .collect();
            assert_eq!(
                declared, expected,
                "case {case:?} step {step}: the current schema is the one the update carried, \
                 got {document}"
            );
            let logged: Vec<String> = document["metadata-log"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|entry| entry["metadata-file"].as_str().unwrap_or_default().to_string())
                .collect();
            assert!(
                logged.contains(&held[held.len() - 2]),
                "case {case:?} step {step}: the file the table stood in is logged, got {document}"
            );

            // The catalog's own columns follow the committed schema, and the write advanced the
            // table's version.
            let columns: Vec<String> = updated["StorageDescriptor"]["Columns"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|column| column["Name"].as_str().unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                columns, expected,
                "case {case:?} step {step}: the catalog's columns follow the committed schema, \
                 got {updated}"
            );
            assert_ne!(
                updated["VersionId"].as_str().unwrap_or_default(),
                created_version,
                "case {case:?} step {step}: a served write advances the table's VersionId, got \
                 {updated}"
            );
        }

        // Every file the table has stood in is still there, and the FIRST one still holds
        // exactly the document the create wrote.
        let listed = keys_under(&router, &format!("iceberg/{table}/metadata/")).await;
        assert_eq!(
            listed.len(),
            held.len(),
            "case {case:?}: the table's metadata directory holds one file per commit, got \
             {listed:?}"
        );
        assert_eq!(
            stored_document(&router, case, &first).await,
            first_document,
            "case {case:?}: the file the table was created in is left exactly as it was"
        );
    }
}

/// RULE: the same request against a table in no open table format is refused and writes no
/// metadata at all; so is one whose open-table-format input states no update to apply.
async fn a_schema_update_on_a_table_in_no_open_format_is_refused_and_writes_nothing() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;

    // An open-table-format update of an ICEBERG table that states no update to apply: the
    // wrapper names no format, or the format's list is empty. Refused before anything is
    // read or written, so the table keeps the metadata file its create minted.
    let iceberg_table = "stated_nothing";
    let iceberg_location = format!("s3://{BUCKET}/iceberg/{iceberg_table}");
    create_iceberg_table(&router, iceberg_table, &iceberg_location).await;
    let before = stored_table(&router, "an update stating nothing", iceberg_table).await;
    let stating_nothing: &[(&str, Value)] = &[
        (
            "a wrapper naming no open table format at all",
            json!({}),
        ),
        (
            "a format whose update list is empty",
            json!({ "UpdateIcebergInput": { "UpdateIcebergTableInput": { "Updates": [] } } }),
        ),
    ];
    for (case, open_table_format) in stating_nothing {
        let (status, refused) = call(
            &router,
            "UpdateTable",
            &json!({
                "DatabaseName": DATABASE,
                "Name": iceberg_table,
                "UpdateOpenTableFormatInput": open_table_format,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "InvalidInputException",
            "case {case:?}: expected InvalidInputException, got {refused}"
        );
        assert_eq!(
            stored_table(&router, case, iceberg_table).await,
            before,
            "case {case:?}: a refused update leaves the stored table exactly as it was"
        );
    }

    // (case, the table's name, the parameters it carries)
    let rows: &[(&str, &str, Value)] = &[
        ("a Hive table", "hive_table", json!({})),
        (
            "a table whose parameters name another table format",
            "delta_table",
            json!({ "table_type": "DELTA" }),
        ),
    ];
    for (case, table, parameters) in rows {
        let location = format!("s3://{BUCKET}/hive/{table}");
        ok(
            &router,
            "CreateTable",
            &json!({
                "DatabaseName": DATABASE,
                "TableInput": {
                    "Name": table,
                    "TableType": "EXTERNAL_TABLE",
                    "Parameters": parameters,
                    "StorageDescriptor": {
                        "Columns": [{ "Name": "id", "Type": "string" }],
                        "Location": location,
                    },
                },
            }),
        )
        .await;
        let before = stored_table(&router, case, table).await;

        let (status, refused) = call(
            &router,
            "UpdateTable",
            &json!({
                "DatabaseName": DATABASE,
                "Name": table,
                "UpdateOpenTableFormatInput": update_input(
                    Some("add-schema"),
                    &location,
                    &[schema_field(1, "id", "string"), schema_field(2, "amount", "long")],
                ),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "InvalidInputException",
            "case {case:?}: expected InvalidInputException, got {refused}"
        );
        assert_eq!(
            keys_under(&router, &format!("hive/{table}/")).await,
            Vec::<String>::new(),
            "case {case:?}: a refused update writes no metadata at all"
        );
        assert_eq!(
            stored_table(&router, case, table).await,
            before,
            "case {case:?}: a refused update leaves the stored table exactly as it was"
        );
    }
}

/// RULE: an Iceberg create has to write the table's first metadata file, so a location naming a
/// bucket the object store does not hold registers no table.
async fn an_iceberg_create_at_a_location_in_a_missing_bucket_registers_no_table() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;

    // (case, the table's name, the location its create names, whether the create is served)
    let rows: &[(&str, &str, String, bool)] = &[
        (
            "a bucket the object store holds",
            "in_a_held_bucket",
            format!("s3://{BUCKET}/iceberg/held"),
            true,
        ),
        (
            "a bucket nothing has created",
            "in_a_missing_bucket",
            "s3://iceberg-update-missing-bucket/iceberg/absent".to_string(),
            false,
        ),
        (
            "another bucket nothing has created, at the bucket's root",
            "at_a_missing_root",
            "s3://iceberg-update-also-missing/table".to_string(),
            false,
        ),
        (
            "a location that names no Amazon S3 bucket at all",
            "at_no_bucket",
            "/tmp/iceberg/local".to_string(),
            false,
        ),
    ];
    for (case, table, location, served) in rows {
        let (status, answered) = call(
            &router,
            "CreateTable",
            &json!({
                "DatabaseName": DATABASE,
                "TableInput": {
                    "Name": table,
                    "TableType": "EXTERNAL_TABLE",
                    "StorageDescriptor": {
                        "Columns": [{ "Name": "id", "Type": "string" }],
                        "Location": location,
                    },
                },
                "OpenTableFormatInput": { "IcebergInput": { "MetadataOperation": "CREATE" } },
            }),
        )
        .await;
        let (read_status, read) = call(
            &router,
            "GetTable",
            &json!({ "DatabaseName": DATABASE, "Name": table }),
        )
        .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the create must be served, got {answered}"
            );
            assert_eq!(
                read_status, 200,
                "case {case:?}: the create must register the table, got {read}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: the create must be refused, got {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidInputException",
            "case {case:?}: expected InvalidInputException, got {answered}"
        );
        assert_eq!(
            read_status, 400,
            "case {case:?}: a refused create registers no table, got {read}"
        );
        assert_eq!(
            error_code(&read),
            "EntityNotFoundException",
            "case {case:?}: a refused create registers no table, got {read}"
        );
    }
}
