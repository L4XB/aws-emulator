// SPDX-License-Identifier: CC0-1.0

//! The OBJECTS of an Amazon S3 Tables table's warehouse, written and read through
//! this API — and the two things that warehouse refuses.
//!
//! The rule under test: **the storage a table reports as its `warehouseLocation`
//! is really there for as long as the table is, and it serves the object DATA
//! plane: a write under it stores the bytes and answers the entity tag of them, a
//! head and a get of the same address answer those bytes, that tag, that length
//! and that media type, and an address it holds nothing at is an absent KEY and
//! not an absent bucket. What it does NOT serve is reaching past one address: a
//! request that would ENUMERATE what stands there is refused `MethodNotAllowed`
//! (HTTP 405, "The specified method is not allowed against this resource.") and
//! one that would REMOVE an object `AccessDenied` (HTTP 403, "Access Denied"),
//! after which the object is still readable and unchanged.**
//!
//! Two services have to agree for that to hold — S3 Tables owns the tables and
//! their warehouses, this service serves the objects standing in them — so both
//! are mounted on one engine here and every call is made over its own wire.
//!
//! The rows differ along what the rule generalises over: where the key stands
//! (under a data prefix, under a deeper partition prefix, at the root of the
//! warehouse), the bytes stored (JSON text, bytes outside ASCII including a NUL,
//! an empty body, several kilobytes), the media type the write names (one it
//! states, and none at all), and the schema the table was created with.
//!
//! What a table's own metadata document holds, and that a HEAD of it reports what
//! a GET does, is the neighbouring suite's rule
//! ([`super::table_bucket_file_reads`]); what this one asserts about that
//! document is that it stands under the warehouse it describes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{send_bytes_signed, Answer};

/// The Region both endpoints of this suite are addressed as.
const REGION: &str = "us-east-1";

/// The credential scope that routes a request to Amazon S3 Tables. Neither the
/// key id nor the signature is a credential: this harness turns request
/// authentication off, exactly as the emulator runs unless started with it on.
const TABLES_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/s3tables/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// And the one that routes it to Amazon S3.
const S3_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/s3/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The media type a write that names none stores the object under: "binary/octet-stream",
/// the default S3 documents for an upload carrying no `Content-Type`
/// ([`service_com_amazonaws_s3_amazons3::state::DEFAULT_CONTENT_TYPE`]).
const DEFAULT_CONTENT_TYPE: &str = "binary/octet-stream";

/// One row of the table below.
struct Row {
    case: &'static str,
    /// Where the table stands: the namespace and the table's name.
    namespace: &'static str,
    table: &'static str,
    /// The columns the create declares, as `(name, Iceberg primitive type,
    /// required)`.
    ///
    /// Source: the primitive type names the `SchemaField$type` member takes
    /// ("S3 Tables supports all Apache Iceberg primitive types",
    /// `smithy_query(query="shape", shape="SchemaField")`).
    fields: &'static [(&'static str, &'static str, bool)],
    /// The key the row writes under the warehouse.
    key: &'static str,
    /// The bytes it writes there.
    body: Vec<u8>,
    /// The media type the write names, and none for a write that names one at
    /// all.
    content_type: Option<&'static str>,
    /// What a read of the object then reports as its media type.
    expected_content_type: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a JSON data file under the warehouse's data prefix",
            namespace: "inventory",
            table: "stock",
            fields: &[("sku", "string", true), ("qty", "int", false)],
            key: "data/stock-batch-1.json",
            body: b"{\"sku\": \"A-1\", \"qty\": 3}\n".to_vec(),
            content_type: Some("application/json"),
            expected_content_type: "application/json",
        },
        Row {
            case: "a binary data file under a deeper partition prefix, with no media type",
            namespace: "events",
            table: "clicks",
            fields: &[("at", "timestamp", true), ("page", "string", false)],
            key: "data/day=2026-12-16/part-00000-5f.parquet",
            body: vec![0x50, 0x41, 0x52, 0x31, 0x00, 0xff, 0xfe, 0x01, 0x00, 0x7f],
            content_type: None,
            expected_content_type: DEFAULT_CONTENT_TYPE,
        },
        Row {
            case: "an empty object at the root of the warehouse",
            namespace: "ledger",
            table: "entries",
            fields: &[
                ("entry_id", "long", true),
                ("amount", "decimal(12, 2)", false),
                ("booked", "boolean", false),
            ],
            key: "_SUCCESS",
            body: Vec::new(),
            content_type: Some("text/plain"),
            expected_content_type: "text/plain",
        },
        Row {
            case: "a body of several kilobytes",
            namespace: "metrics",
            table: "rollups",
            fields: &[("bucket_at", "timestamptz", true)],
            key: "data/bulk-0.csv",
            body: "bucket_at,count\n2026-12-16T00:00:00Z,1\n"
                .repeat(256)
                .into_bytes(),
            content_type: Some("text/csv"),
            expected_content_type: "text/csv",
        },
    ]
}

/// Both services mounted on ONE engine, reached exactly the way the production
/// router reaches them: this suite's rule spans the two, so neither is stood up
/// on a store of its own.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_s3tables_s3tablebuckets::EmulatedService::new(engine),
    );
    router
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

/// Call one Amazon S3 object operation, path-style against the Regional endpoint.
async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Answer {
    send_bytes_signed(
        router,
        S3_AUTHORIZATION,
        method,
        &format!("s3.{REGION}.amazonaws.com"),
        uri,
        headers,
        body,
    )
    .await
}

/// Where one row's table keeps its files, as the control plane published it.
struct Warehouse {
    /// The bucket name the warehouse location addresses.
    bucket: String,
    /// The location itself, as `GetTable` reported it.
    location: String,
    /// The key of the table's current metadata document under that location.
    metadata_key: String,
}

/// Create the table bucket, the namespace and the table one row describes, and
/// answer where `GetTable` says the table's files stand.
///
/// Every step is a real call over the service's own wire, so what the S3 calls
/// below address is a table this emulator really created.
async fn created_table(router: &MultiServiceRouter, row: &Row, index: usize) -> Warehouse {
    let case = row.case;
    let created = tables(
        router,
        "PUT",
        "/buckets",
        &json!({ "name": format!("warehouse-objects-{index}") }).to_string(),
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected the table bucket to be created, got {status} {body}",
        status = created.status,
        body = String::from_utf8_lossy(&created.body)
    );
    let arn = member(&created, "arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateTableBucket answers the bucket's ARN"));

    let namespaced = tables(
        router,
        "PUT",
        &format!("/namespaces/{}", label(&arn)),
        &json!({ "namespace": [row.namespace] }).to_string(),
    )
    .await;
    assert_eq!(
        namespaced.status,
        200,
        "case {case:?}: expected the namespace to be created, got {status} {body}",
        status = namespaced.status,
        body = String::from_utf8_lossy(&namespaced.body)
    );

    let fields: Vec<Value> = row
        .fields
        .iter()
        .map(|(name, declared, required)| {
            json!({ "name": name, "type": declared, "required": required })
        })
        .collect();
    let table = tables(
        router,
        "PUT",
        &format!("/tables/{}/{}", label(&arn), label(row.namespace)),
        &json!({
            "name": row.table,
            "format": "ICEBERG",
            "metadata": { "iceberg": { "schema": { "fields": fields } } },
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        table.status,
        200,
        "case {case:?}: expected the table to be created, got {status} {body}",
        status = table.status,
        body = String::from_utf8_lossy(&table.body)
    );

    let read = tables(
        router,
        "GET",
        &format!(
            "/get-table?tableBucketARN={}&namespace={}&name={}",
            label(&arn),
            label(row.namespace),
            label(row.table)
        ),
        "",
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected GetTable to answer, got {status} {body}",
        status = read.status,
        body = String::from_utf8_lossy(&read.body)
    );
    let location = member(&read, "warehouseLocation")
        .unwrap_or_else(|| panic!("case {case:?}: GetTable answers a warehouseLocation"));
    let metadata_location = member(&read, "metadataLocation").unwrap_or_else(|| {
        panic!("case {case:?}: a table created with metadata carries a metadataLocation")
    });
    let bucket = location
        .strip_prefix("s3://")
        .unwrap_or_else(|| panic!("case {case:?}: {location:?} is not an S3 URI"))
        .to_string();
    assert!(
        bucket.ends_with("--table-s3") && !bucket.contains('/'),
        "case {case:?}: expected the warehouse to be one bucket named for the table, got \
         {location:?}"
    );
    let metadata_key = metadata_location
        .strip_prefix(&format!("{location}/"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: {metadata_location:?} does not stand under {location:?}")
        })
        .to_string();
    assert!(
        metadata_key.starts_with("metadata/") && metadata_key.ends_with(".metadata.json"),
        "case {case:?}: expected the metadata document under the warehouse's metadata prefix, \
         got {metadata_location:?}"
    );
    Warehouse {
        bucket,
        location,
        metadata_key,
    }
}

/// One string member of a restJson1 answer.
fn member(answer: &Answer, name: &str) -> Option<String> {
    serde_json::from_slice::<Value>(&answer.body)
        .ok()?
        .get(name)?
        .as_str()
        .map(str::to_string)
}

/// `PUT /<bucket>/<key>` — the write a client stages a table's file with.
async fn put_object(
    router: &MultiServiceRouter,
    warehouse: &Warehouse,
    key: &str,
    body: &[u8],
    content_type: Option<&str>,
) -> Answer {
    let headers: Vec<(&str, &str)> = content_type
        .map(|media| vec![("content-type", media)])
        .unwrap_or_default();
    s3(
        router,
        "PUT",
        &format!("/{}/{key}", warehouse.bucket),
        &headers,
        body,
    )
    .await
}

/// A read of one address of the warehouse, by either method.
async fn read_object(
    router: &MultiServiceRouter,
    warehouse: &Warehouse,
    method: &str,
    key: &str,
) -> Answer {
    s3(
        router,
        method,
        &format!("/{}/{key}", warehouse.bucket),
        &[],
        &[],
    )
    .await
}

/// Whether `etag` is an entity tag: a quoted lowercase hexadecimal digest, which
/// is what this service answers for an object's bytes. The VALUE is the digest of
/// the bytes, which the suite that owns the tag asserts
/// ([`super::table_bucket_file_reads`]); what matters here is that one tag
/// describes one body and that every read of it reports the same tag.
fn is_entity_tag(etag: &str) -> bool {
    let inner = etag
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_default();
    inner.len() == 32 && inner.chars().all(|digit| digit.is_ascii_hexdigit())
}

#[tokio::test]
async fn a_tables_warehouse_stores_an_object_write_and_reads_it_back() {
    let router = router();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let warehouse = created_table(&router, &row, index).await;

        // The write: 200, with the entity tag of the bytes it stored.
        let written = put_object(
            &router,
            &warehouse,
            row.key,
            &row.body,
            row.content_type,
        )
        .await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: expected the write under {location} to be stored, got {status} \
             {body}",
            location = warehouse.location,
            status = written.status,
            body = String::from_utf8_lossy(&written.body)
        );
        let etag = written.header("etag").unwrap_or_default();
        assert!(
            is_entity_tag(&etag),
            "case {case:?}: expected the write to answer an entity tag, got {etag:?}"
        );

        // A HEAD of the same address reports the facts of the stored object and
        // no document.
        let headed = read_object(&router, &warehouse, "HEAD", row.key).await;
        assert_eq!(
            headed.status,
            200,
            "case {case:?}: expected a HEAD of the written object to be answered, got {status}",
            status = headed.status
        );
        assert_eq!(
            headed.header("etag").as_deref(),
            Some(etag.as_str()),
            "case {case:?}: expected the HEAD to report the write's tag {etag:?}, got {actual:?}",
            actual = headed.header("etag")
        );
        assert_eq!(
            headed.header("content-length"),
            Some(row.body.len().to_string()),
            "case {case:?}: expected the length of the stored bytes, got {actual:?}",
            actual = headed.header("content-length")
        );
        assert_eq!(
            headed.header("content-type").as_deref(),
            Some(row.expected_content_type),
            "case {case:?}: expected the stored media type, got {actual:?}",
            actual = headed.header("content-type")
        );

        // And a GET answers the bytes themselves.
        let got = read_object(&router, &warehouse, "GET", row.key).await;
        assert_eq!(
            got.status,
            200,
            "case {case:?}: expected a GET of the written object to be answered, got {status} \
             {body}",
            status = got.status,
            body = String::from_utf8_lossy(&got.body)
        );
        assert_eq!(
            got.body.as_ref(),
            row.body.as_slice(),
            "case {case:?}: expected the bytes the write stored, got {len} bytes",
            len = got.body.len()
        );
        assert_eq!(
            got.header("etag").as_deref(),
            Some(etag.as_str()),
            "case {case:?}: expected the GET to report the write's tag {etag:?}, got {actual:?}",
            actual = got.header("etag")
        );

        // The table's own metadata document stands under the same warehouse, and
        // describes the table the create made.
        let metadata = read_object(&router, &warehouse, "GET", &warehouse.metadata_key).await;
        assert_eq!(
            metadata.status,
            200,
            "case {case:?}: expected the metadata document at {key}, got {status} {body}",
            key = warehouse.metadata_key,
            status = metadata.status,
            body = String::from_utf8_lossy(&metadata.body)
        );
        let document: Value = serde_json::from_slice(&metadata.body).unwrap_or_else(|error| {
            panic!("case {case:?}: the metadata object is a JSON document: {error}")
        });
        assert_eq!(
            document["location"].as_str(),
            Some(warehouse.location.as_str()),
            "case {case:?}: expected the document to name its own warehouse, got {document}"
        );
        let declared: Vec<String> = document["schemas"][0]["fields"]
            .as_array()
            .map(|fields| {
                fields
                    .iter()
                    .filter_map(|field| field["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<String> = row
            .fields
            .iter()
            .map(|(name, _, _)| (*name).to_string())
            .collect();
        assert_eq!(
            declared, expected,
            "case {case:?}: expected the created schema's columns, got {declared:?}"
        );

        // An address the warehouse holds nothing at is an absent KEY: the storage
        // itself is there.
        let absent = read_object(&router, &warehouse, "GET", "data/never-written.json").await;
        assert_eq!(
            (absent.status, absent.error_code()),
            (404, "NoSuchKey".to_string()),
            "case {case:?}: expected an unwritten key to be absent rather than the bucket, got \
             {status} {body}",
            status = absent.status,
            body = String::from_utf8_lossy(&absent.body)
        );

        // A second write of the same address replaces the whole object: an object
        // write names the whole object, so the read afterwards answers the new
        // bytes under a tag of their own.
        let replacement = b"replaced by the second write\n".to_vec();
        let rewritten = put_object(&router, &warehouse, row.key, &replacement, None).await;
        assert_eq!(
            rewritten.status,
            200,
            "case {case:?}: expected the second write to be stored, got {status} {body}",
            status = rewritten.status,
            body = String::from_utf8_lossy(&rewritten.body)
        );
        let after = read_object(&router, &warehouse, "GET", row.key).await;
        assert_eq!(
            after.body.as_ref(),
            replacement.as_slice(),
            "case {case:?}: expected the bytes the second write stored, got {body:?}",
            body = String::from_utf8_lossy(&after.body)
        );
        assert_eq!(
            after.header("etag"),
            rewritten.header("etag"),
            "case {case:?}: expected the read to report the second write's tag {expected:?}, got \
             {actual:?}",
            expected = rewritten.header("etag"),
            actual = after.header("etag")
        );
    }
}

#[tokio::test]
async fn a_tables_warehouse_refuses_listing_and_object_removal() {
    let router = router();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let warehouse = created_table(&router, &row, index).await;
        let written = put_object(
            &router,
            &warehouse,
            row.key,
            &row.body,
            row.content_type,
        )
        .await;
        assert_eq!(
            written.status,
            200,
            "case {case:?}: expected the write to be stored before the refusals, got {status} \
             {body}",
            status = written.status,
            body = String::from_utf8_lossy(&written.body)
        );
        let etag = written.header("etag").unwrap_or_default();

        // Every request that would ENUMERATE what stands in the warehouse is
        // refused the METHOD, whichever listing asks.
        for (listing, query) in [
            ("ListObjectsV2", "?list-type=2"),
            ("ListObjects", ""),
            ("ListObjectVersions", "?versions"),
        ] {
            let listed = s3(
                &router,
                "GET",
                &format!("/{}{query}", warehouse.bucket),
                &[],
                &[],
            )
            .await;
            assert_eq!(
                (
                    listed.status,
                    listed.error_code(),
                    listed.error_message().as_str()
                ),
                (
                    405,
                    "MethodNotAllowed".to_string(),
                    "The specified method is not allowed against this resource."
                ),
                "case {case:?}: expected {listing} on the warehouse to be refused the method, got \
                 {status} {body}",
                status = listed.status,
                body = String::from_utf8_lossy(&listed.body)
            );
        }

        // And every request that would REMOVE an object from it is refused the
        // ACTION. A single-object delete is refused outright.
        let deleted = s3(
            &router,
            "DELETE",
            &format!("/{}/{key}", warehouse.bucket, key = row.key),
            &[],
            &[],
        )
        .await;
        assert_eq!(
            (
                deleted.status,
                deleted.error_code(),
                deleted.error_message().as_str()
            ),
            (403, "AccessDenied".to_string(), "Access Denied"),
            "case {case:?}: expected the delete to be refused the action, got {status} {body}",
            status = deleted.status,
            body = String::from_utf8_lossy(&deleted.body)
        );

        // A BATCH delete reports the same refusal for each key it names, since
        // "for each key, Amazon S3 performs a delete operation and returns the
        // result of that delete, success or failure, in the response".
        let batch = s3(
            &router,
            "POST",
            &format!("/{}?delete", warehouse.bucket),
            &[("content-type", "application/xml")],
            format!(
                "<Delete xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                 <Object><Key>{key}</Key></Object></Delete>",
                key = row.key
            )
            .as_bytes(),
        )
        .await;
        assert_eq!(
            (batch.status, batch.error_code()),
            (200, "AccessDenied".to_string()),
            "case {case:?}: expected the batch delete to report the refusal per key, got {status} \
             {body}",
            status = batch.status,
            body = String::from_utf8_lossy(&batch.body)
        );
        assert_eq!(
            batch.elements("Key"),
            vec![row.key.to_string()],
            "case {case:?}: expected the refusal to name the key it was asked for, got {body}",
            body = String::from_utf8_lossy(&batch.body)
        );

        // The object is still there, unchanged, after both refusals.
        for method in ["HEAD", "GET"] {
            let still = read_object(&router, &warehouse, method, row.key).await;
            assert_eq!(
                (still.status, still.header("etag").as_deref()),
                (200, Some(etag.as_str())),
                "case {case:?}: expected the object still readable under {etag:?} after the \
                 refused deletes, got {status} {actual:?}",
                status = still.status,
                actual = still.header("etag")
            );
            if method == "GET" {
                assert_eq!(
                    still.body.as_ref(),
                    row.body.as_slice(),
                    "case {case:?}: expected the stored bytes unchanged, got {len} bytes",
                    len = still.body.len()
                );
            }
        }
    }
}
