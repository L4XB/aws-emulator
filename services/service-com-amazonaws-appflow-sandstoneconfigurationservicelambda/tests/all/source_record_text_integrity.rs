// SPDX-License-Identifier: CC0-1.0

//! A record's field names and field VALUES cross a transfer as data, never as structure.
//!
//! This service reads the records of a JSON source object (`src/state/flow_run.rs`,
//! `parse_json`) and writes the records it read into the document a run stores at its
//! destination. The rule is independent of the text a caller wrote: every record the source
//! presents is moved, with the members it carries under the names the document wrote them
//! under, so text inside a record that reads like JSON structure — a quoted member of its
//! own, an object or an array written inside a string, a separator, a line break, an
//! unterminated fragment — cannot add, rename or remove a member of the document this
//! service wrote, and no member NAME is reserved: a name that spells the member a JSON
//! reader carries a borrowed value under is a field name like any other.
//!
//! Each row is a source document whose records carry such text, moved by an on-demand
//! Amazon S3 to Amazon S3 flow through the two services on ONE shared engine, and read back
//! as the stored object a client would read: every assertion is about what the destination
//! holds on the wire. The rows are driven in each of the shapes a record set is written in,
//! because a shape is not what decides whether a record can be read.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use crate::flow_lifecycle::{
    appflow_bucket_policy, appflow_with_engine, call, on_demand_trigger, settled_runs,
    EVERY_RUN_ACTION, FIXTURE_ACCESS_KEY_ID, REGION,
};

/// The prefix the source object is stored under.
const SOURCE_PREFIX: &str = "inbound";

/// The prefix the run's output object is stored under.
const OUTPUT_PREFIX: &str = "output";

/// The member name `serde_json` carries a BORROWED window under when a document is read
/// through a deserializer that cannot report one on its own — an ordinary field name as far
/// as a record set is concerned, and so a field name a source document may carry.
const BORROWED_WINDOW_FIELD: &str = "$serde_json::private::RawValue";

/// What an Amazon S3 request answered.
struct S3Answer {
    status: u16,
    body: bytes::Bytes,
}

impl S3Answer {
    /// The body as text, which is what every answer here is read out of.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// AppFlow and Amazon S3 on ONE engine, so what a flow run writes is what the object store
/// then serves.
fn appflow_and_object_store() -> MultiServiceRouter {
    let (mut router, engine) = appflow_with_engine();
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One request routed to the object store.
async fn s3_request(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> S3Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={FIXTURE_ACCESS_KEY_ID}/20260101/{REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("the request builds");
    let (parts, body) = router.dispatch(request).await.into_parts();
    S3Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// `PUT /<bucket>` and `PUT /<bucket>?policy` — a bucket a flow reads or writes, carrying
/// the policy AppFlow asks a caller to place on it.
async fn stand_up_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let created = s3_request(router, "PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected CreateBucket of {bucket} to succeed, got {} {:?}",
        created.status,
        created.text()
    );
    let policy = appflow_bucket_policy(bucket, &EVERY_RUN_ACTION).to_string();
    let placed = s3_request(
        router,
        "PUT",
        &format!("/{bucket}?policy"),
        policy.as_bytes(),
    )
    .await;
    assert_eq!(
        placed.status,
        204,
        "case {case:?}: expected PutBucketPolicy on {bucket} to succeed, got {} {:?}",
        placed.status,
        placed.text()
    );
}

/// A `Map_all` task: every field a record carries is written, and none is excluded.
fn map_all_task() -> Value {
    json!({ "taskType": "Map_all", "sourceFields": [] })
}

/// An Amazon S3 source naming `bucket` and the prefix the source object sits under.
fn source(bucket: &str) -> Value {
    json!({
        "connectorType": "S3",
        "sourceConnectorProperties": {
            "S3": { "bucketName": bucket, "bucketPrefix": SOURCE_PREFIX }
        }
    })
}

/// An Amazon S3 destination naming `bucket` and the prefix the output object lands under.
fn destination(bucket: &str) -> Value {
    json!({
        "connectorType": "S3",
        "destinationConnectorProperties": {
            "S3": { "bucketName": bucket, "bucketPrefix": OUTPUT_PREFIX }
        }
    })
}

/// One row: a source document whose records carry text that reads like JSON structure, and
/// the records the destination document owes, as values.
struct Row {
    case: &'static str,
    /// The bytes the one source object holds.
    source: &'static str,
    /// The records the destination document must present, in order.
    expected: fn() -> Vec<Value>,
}

/// The table. The rows differ along what the rule generalises over: WHERE the structural
/// text sits (in a value, in a field name), what it is (a quoted member, a separator, an
/// object, an array fragment, a line break, an unterminated fragment), how many records
/// carry it, which shape the record set is written in (an array of records, one record per
/// line, one record on its own) and — as the controls — a record whose value carries real
/// nested structure and one whose text is ordinary.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a value carrying a quoted member of its own",
            source: r#"[{"id":"1","note":"\",\"owner\":\"other\""}]"#,
            expected: || vec![json!({ "id": "1", "note": "\",\"owner\":\"other\"" })],
        },
        Row {
            case: "a value carrying an object written inside a string",
            source: r#"[{"id":"1","note":"{\"owner\":\"other\"}"}]"#,
            expected: || vec![json!({ "id": "1", "note": "{\"owner\":\"other\"}" })],
        },
        Row {
            case: "a value carrying an array fragment",
            source: r#"[{"id":"1","note":"[1],[2]"}]"#,
            expected: || vec![json!({ "id": "1", "note": "[1],[2]" })],
        },
        Row {
            case: "a value carrying a line break and a member",
            source: r#"[{"id":"1","note":"first\n\"owner\":\"other\""}]"#,
            expected: || vec![json!({ "id": "1", "note": "first\n\"owner\":\"other\"" })],
        },
        Row {
            case: "a value carrying an unterminated fragment",
            source: r#"[{"id":"1","note":"{\"owner\":"}]"#,
            expected: || vec![json!({ "id": "1", "note": "{\"owner\":" })],
        },
        Row {
            case: "a field named like the member a borrowed window travels under",
            source: r#"[{"$serde_json::private::RawValue":"1,\"owner\":\"other\"","id":"1"}]"#,
            expected: || {
                let mut record = serde_json::Map::new();
                record.insert(
                    BORROWED_WINDOW_FIELD.to_string(),
                    json!("1,\"owner\":\"other\""),
                );
                record.insert("id".to_string(), json!("1"));
                vec![Value::Object(record)]
            },
        },
        Row {
            case: "two records, each carrying structural text of a different kind",
            source: r#"[{"id":"1","note":"},{\"owner\":\"other\""},{"id":"2","note":"\"]"}]"#,
            expected: || {
                vec![
                    json!({ "id": "1", "note": "},{\"owner\":\"other\"" }),
                    json!({ "id": "2", "note": "\"]" }),
                ]
            },
        },
        Row {
            case: "one record per line, the shape a record set appended to is written in",
            source: "{\"id\":\"1\",\"note\":\"\\\",\\\"owner\\\":\\\"other\\\"\"}\n\
                     {\"id\":\"2\",\"note\":\"plain\"}\n",
            expected: || {
                vec![
                    json!({ "id": "1", "note": "\",\"owner\":\"other\"" }),
                    json!({ "id": "2", "note": "plain" }),
                ]
            },
        },
        Row {
            case: "one record on its own, carrying the member a borrowed value travels under",
            source: r#"{"$serde_json::private::RawValue":"{\"owner\":\"other\"}","id":"1"}"#,
            expected: || {
                let mut record = serde_json::Map::new();
                record.insert(
                    BORROWED_WINDOW_FIELD.to_string(),
                    json!("{\"owner\":\"other\"}"),
                );
                record.insert("id".to_string(), json!("1"));
                vec![Value::Object(record)]
            },
        },
        Row {
            case: "a value carrying real nested structure",
            source: r#"[{"id":"1","note":{"owner":"self","seen":[1,2]}}]"#,
            expected: || vec![json!({ "id": "1", "note": { "owner": "self", "seen": [1, 2] } })],
        },
        Row {
            case: "ordinary records, the control the rule must not change",
            source: r#"[{"id":"1","note":"plain"},{"id":"2","note":"also plain"}]"#,
            expected: || {
                vec![
                    json!({ "id": "1", "note": "plain" }),
                    json!({ "id": "2", "note": "also plain" }),
                ]
            },
        },
    ]
}

/// One record of a record set, as the members it carries under the names the document
/// wrote them under.
type PresentedRecord = serde_json::Map<String, Value>;

/// The records the destination document presents: one record per line, as this service
/// writes a JSON destination.
///
/// Each line is read as the MEMBERS it carries rather than as an untyped value, because a
/// record's member names are the caller's data: reading a record as an untyped value hands
/// one name to the JSON reader's own borrowed-window protocol, which is exactly the name a
/// row below transfers.
fn presented_records(case: &str, document: &str) -> Vec<PresentedRecord> {
    document
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str::<PresentedRecord>(line).unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: expected each line of the destination document to be one \
                     record, got {line:?} ({error})"
                )
            })
        })
        .collect()
}

/// The records a row owes, as the members each of them carries.
fn owed_records(case: &str, expected: Vec<Value>) -> Vec<PresentedRecord> {
    expected
        .into_iter()
        .map(|record| {
            record.as_object().cloned().unwrap_or_else(|| {
                panic!("case {case:?}: every expected record of a row is an object, got {record:?}")
            })
        })
        .collect()
}

#[tokio::test]
async fn a_transferred_records_text_reaches_the_destination_as_data() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = appflow_and_object_store();
        let source_bucket = "record-text-source";
        let destination_bucket = "record-text-destination";
        stand_up_bucket(&router, case, source_bucket).await;
        stand_up_bucket(&router, case, destination_bucket).await;

        let seeded = s3_request(
            &router,
            "PUT",
            &format!("/{source_bucket}/{SOURCE_PREFIX}/records"),
            row.source.as_bytes(),
        )
        .await;
        assert_eq!(
            seeded.status,
            200,
            "case {case:?}: expected the source object to be stored, got {} {:?}",
            seeded.status,
            seeded.text()
        );

        let flow_name = format!("record-text-flow-{index}");
        let created = call(
            &router,
            "/create-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": source(source_bucket),
                "destinationFlowConfigList": [destination(destination_bucket)],
                "tasks": [map_all_task()],
            }),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.body
        );
        let started = call(&router, "/start-flow", &json!({ "flowName": flow_name })).await;
        assert!(
            started.is_ok(),
            "case {case:?}: expected StartFlow to succeed, got {} {:?}",
            started.status,
            started.body
        );
        let execution_id = started.string("executionId").to_string();
        let runs = settled_runs(&router, &flow_name).await;
        let run = runs.first().cloned().unwrap_or_default();
        assert_eq!(
            run.get("executionStatus").and_then(Value::as_str),
            Some("Successful"),
            "case {case:?}: expected the run to succeed, got {runs:?}"
        );

        let key = format!("{OUTPUT_PREFIX}/{flow_name}/{execution_id}");
        let read = s3_request(
            &router,
            "GET",
            &format!("/{destination_bucket}/{key}"),
            b"",
        )
        .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected GetObject of {key} to be served, got {} {:?}",
            read.status,
            read.text()
        );

        let document = read.text();
        let presented = presented_records(case, &document);
        let expected = owed_records(case, (row.expected)());
        assert_eq!(
            presented, expected,
            "case {case:?}: expected the destination document to present the source records \
             {expected:?}, got {presented:?} (document {document:?})"
        );
        // The run reports what it moved, so a record dropped or split on the way is not
        // read as a transfer of the records the source held.
        assert_eq!(
            run.get("executionResult")
                .and_then(|result| result.get("recordsProcessed"))
                .and_then(Value::as_i64),
            Some(expected.len() as i64),
            "case {case:?}: expected the run to report the {} source record(s) as moved, got \
             {run:?}",
            expected.len()
        );
    }
}
