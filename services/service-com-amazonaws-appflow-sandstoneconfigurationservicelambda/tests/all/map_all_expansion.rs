// SPDX-License-Identifier: CC0-1.0

//! The `Map_all` task AppFlow EXPANDS against the schema it discovers at a flow's source,
//! driven over the wire.
//!
//! **The rule under test.** A `Map_all` task says "map every source field" without naming one,
//! so AppFlow discovers the source connector's schema and stores, beside the declared task, one
//! `Map` task per discovered field — that field as its `sourceFields`, the same name as its
//! `destinationField` — and one trailing `Filter` task projecting those fields. A field the
//! task's `EXCLUDE_SOURCE_FIELDS_LIST` names is not transferred and so is in neither. The
//! declared `Map_all` is kept exactly as it was declared, `taskProperties` and all, and
//! `DescribeFlow` reports the whole list — so a client reads WHICH fields the flow moves and to
//! which destination field.
//!
//! What the definition already states is kept rather than stated twice: a field a declared `Map`
//! renames keeps that mapping, and a definition carrying a projection of its own gets no second
//! one — which is what lets a `DescribeFlow` answer be handed straight back to `UpdateFlow`.
//! Where no schema can be discovered — a source holding nothing yet, or a connector this
//! emulator reaches no endpoint of — nothing is added.
//!
//! The rows differ along what the rule generalises over: the source file type (CSV, whose header
//! row names its fields, and JSON, whose records do), whether the source declares that type at
//! all, how many fields there are, their names and the ORDER the source presents them in, how
//! many source files carry them, whether the task excludes a field, what else the definition
//! declares, and whether a schema can be discovered at all.
//!
//! Both services are mounted on the ONE shared engine the router mounts them on: the AppFlow
//! calls go in as the `restJson1` requests a client sends, the source writes as the path-style
//! Amazon S3 requests a client sends.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{
    appflow_bucket_policy, appflow_with_engine, call, map_task, on_demand_trigger,
    salesforce_source, Answer, EVERY_RUN_ACTION, FIXTURE_ACCESS_KEY_ID, REGION,
};

/// The buckets these cases transfer between, stood up with the bucket policy AppFlow asks a
/// caller to place on a location it reads or writes — so a flow naming them can be created at
/// all.
const SOURCE_BUCKET: &str = "map-all-source";
const DESTINATION_BUCKET: &str = "map-all-destination";

/// The prefix the source files sit under, which every source configuration here names.
const SOURCE_PREFIX: &str = "inbound";

/// The task types the expansion is read as.
const MAP_ALL: &str = "Map_all";
const MAP: &str = "Map";
const FILTER: &str = "Filter";

/// AppFlow and Amazon S3 on ONE engine, the fixture buckets already granted.
fn appflow_and_object_store() -> MultiServiceRouter {
    let (mut router, engine) = appflow_with_engine();
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One request addressed to the object store, path-style, answering its status and body.
async fn s3_request(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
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
    let (parts, answered) = router.dispatch(request).await.into_parts();
    (
        parts.status.as_u16(),
        String::from_utf8_lossy(&answered).to_string(),
    )
}

/// `PUT /<bucket>` and the policy AppFlow asks a caller to place on a bucket it uses.
async fn stand_up_bucket(case: &str, router: &MultiServiceRouter, bucket: &str) {
    let (status, body) = s3_request(router, "PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBucket of {bucket} to succeed, got {status} {body:?}"
    );
    let policy = appflow_bucket_policy(bucket, &EVERY_RUN_ACTION).to_string();
    let (status, body) = s3_request(
        router,
        "PUT",
        &format!("/{bucket}?policy"),
        policy.as_bytes(),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected PutBucketPolicy on {bucket} to succeed, got {status} {body:?}"
    );
}

/// AppFlow and Amazon S3 on one engine, with the two buckets these cases name stood up.
async fn emulator(case: &str) -> MultiServiceRouter {
    let router = appflow_and_object_store();
    stand_up_bucket(case, &router, SOURCE_BUCKET).await;
    stand_up_bucket(case, &router, DESTINATION_BUCKET).await;
    router
}

/// `PUT /<bucket>/<key>` — Amazon S3's `PutObject`, as a client sends it.
async fn put_object(case: &str, router: &MultiServiceRouter, bucket: &str, key: &str, body: &str) {
    let (status, answered) =
        s3_request(router, "PUT", &format!("/{bucket}/{key}"), body.as_bytes()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {bucket}/{key} to be stored, got {status} {answered:?}"
    );
}

/// The Amazon S3 destination these cases write to.
fn s3_destination() -> Value {
    json!({
        "connectorType": "S3",
        "destinationConnectorProperties": {
            "S3": { "bucketName": DESTINATION_BUCKET, "bucketPrefix": "outbound" }
        }
    })
}

/// The Amazon S3 source these cases read, with the input file type the row declares (`None` for
/// a source declaring none, which is read as JSON).
fn s3_source(input_file_type: Option<&str>) -> Value {
    let mut properties = json!({ "bucketName": SOURCE_BUCKET, "bucketPrefix": SOURCE_PREFIX });
    if let Some(file_type) = input_file_type {
        properties["s3InputFormatConfig"] = json!({ "s3InputFileType": file_type });
    }
    json!({
        "connectorType": "S3",
        "sourceConnectorProperties": { "S3": properties }
    })
}

/// A `Map_all` task, with the fields it does NOT map stated as the bracketed list a console
/// emits — `[]` for the task that excludes nothing, which is the form the declared property
/// keeps.
fn map_all_task(excluded: &[&str]) -> Value {
    let list = format!(
        "[{}]",
        excluded
            .iter()
            .map(|field| format!("\"{field}\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    json!({
        "taskType": MAP_ALL,
        "sourceFields": [],
        "taskProperties": { "EXCLUDE_SOURCE_FIELDS_LIST": list }
    })
}

/// The tasks `DescribeFlow` reports for `flow_name`.
async fn described_tasks(case: &str, router: &MultiServiceRouter, flow_name: &str) -> Vec<Value> {
    let described = call(router, "/describe-flow", &json!({ "flowName": flow_name })).await;
    assert!(
        described.is_ok(),
        "case {case:?}: expected DescribeFlow to answer, got {} {:?}",
        described.status,
        described.body
    );
    described
        .get("tasks")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `taskType` of each task, in the order the flow holds them.
fn task_types(tasks: &[Value]) -> Vec<String> {
    tasks
        .iter()
        .map(|task| {
            task.get("taskType")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The string members of one task's `sourceFields`.
fn source_fields(task: &Value) -> Vec<String> {
    task.get("sourceFields")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .map(|field| field.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the expansion table.
struct Row {
    case: &'static str,
    /// The objects the source location holds, as (key, bytes).
    source: &'static [(&'static str, &'static str)],
    /// The `s3InputFileType` the source declares, where it declares one.
    input_file_type: Option<&'static str>,
    /// The fields the task excludes.
    excluded: &'static [&'static str],
    /// The fields the expansion is expected to map, in order.
    expected: &'static [&'static str],
}

/// The rows. The expected fields are what the source files themselves name, in the order those
/// files present them — never an order of this test's choosing.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a CSV file whose header names two fields",
            source: &[("inbound/data.csv", "id,message\n1,x\n")],
            input_file_type: Some("CSV"),
            excluded: &[],
            expected: &["id", "message"],
        },
        Row {
            case: "a CSV file naming one field",
            source: &[("inbound/one.csv", "id\n1\n")],
            input_file_type: Some("CSV"),
            excluded: &[],
            expected: &["id"],
        },
        Row {
            case: "a CSV header naming three fields out of alphabetical order",
            source: &[("inbound/wide.csv", "zeta,alpha,mid\n1,2,3\n")],
            input_file_type: Some("CSV"),
            excluded: &[],
            expected: &["zeta", "alpha", "mid"],
        },
        Row {
            case: "a CSV file holding its header row and no records yet",
            source: &[("inbound/empty.csv", "order_id,total\n")],
            input_file_type: Some("CSV"),
            excluded: &[],
            expected: &["order_id", "total"],
        },
        Row {
            case: "two CSV files, the later one naming a field the first did not",
            source: &[
                ("inbound/a.csv", "id,message\n1,x\n"),
                ("inbound/b.csv", "id,message,extra\n2,y,z\n"),
            ],
            input_file_type: Some("CSV"),
            excluded: &[],
            expected: &["id", "message", "extra"],
        },
        Row {
            case: "a JSON array of records, the source declaring no file type",
            source: &[(
                "inbound/orders.json",
                r#"[{"id":"1","name":"ada"},{"id":"2","name":"bob"}]"#,
            )],
            input_file_type: None,
            excluded: &[],
            expected: &["id", "name"],
        },
        Row {
            case: "one JSON record per line, the later one carrying another field",
            source: &[(
                "inbound/events.json",
                "{\"id\":\"1\"}\n{\"id\":\"2\",\"kind\":\"sale\"}\n",
            )],
            input_file_type: Some("JSON"),
            excluded: &[],
            expected: &["id", "kind"],
        },
        Row {
            case: "a CSV file at a source that declares no input file type",
            source: &[("inbound/data.csv", "id,message\n1,x\n")],
            input_file_type: None,
            excluded: &[],
            expected: &["id", "message"],
        },
        Row {
            case: "a CSV source whose task excludes one of the three fields",
            source: &[("inbound/secrets.csv", "id,secret,message\n1,s,x\n")],
            input_file_type: Some("CSV"),
            excluded: &["secret"],
            expected: &["id", "message"],
        },
        Row {
            case: "a JSON source whose task excludes two fields",
            source: &[(
                "inbound/records.json",
                r#"{"id":"1","secret":"s","token":"t","message":"x"}"#,
            )],
            input_file_type: None,
            excluded: &["secret", "token"],
            expected: &["id", "message"],
        },
    ]
}

/// A stored `Map_all` flow reports the declared task, one `Map` per discovered source field and
/// one trailing `Filter` over them all.
#[tokio::test]
async fn a_map_all_task_is_expanded_against_the_discovered_source_schema() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator(case).await;
        for (key, body) in row.source {
            put_object(case, &router, SOURCE_BUCKET, key, body).await;
        }
        let flow_name = format!("map-all-flow-{index}");
        let declared = map_all_task(row.excluded);
        let created = call(
            &router,
            "/create-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source(row.input_file_type),
                "destinationFlowConfigList": [s3_destination()],
                "tasks": [declared.clone()],
            }),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.body
        );

        let tasks = described_tasks(case, &router, &flow_name).await;
        let mut expected_types = vec![MAP_ALL.to_string()];
        expected_types.extend(row.expected.iter().map(|_| MAP.to_string()));
        expected_types.push(FILTER.to_string());
        assert_eq!(
            task_types(&tasks),
            expected_types,
            "case {case:?}: expected the Map_all expansion for {:?}, got {tasks:?}",
            row.expected
        );

        // The declared task is kept exactly as it was declared, the properties it carries
        // included.
        assert_eq!(
            tasks.first().and_then(|task| task.get("taskProperties")),
            declared.get("taskProperties"),
            "case {case:?}: expected the declared Map_all to keep its taskProperties, got {:?}",
            tasks.first()
        );

        // One `Map` per discovered field: that field read, the same name written.
        let mapped = &tasks[1..tasks.len() - 1];
        for (task, field) in mapped.iter().zip(row.expected) {
            assert_eq!(
                (
                    source_fields(task),
                    task.get("destinationField").and_then(Value::as_str)
                ),
                (vec![(*field).to_string()], Some(*field)),
                "case {case:?}: expected the Map of {field:?} onto itself, got {task:?}"
            );
        }

        // And one projection of every field the flow maps.
        let projection = tasks.last().expect("the expansion ends in a Filter task");
        assert_eq!(
            source_fields(projection),
            row.expected
                .iter()
                .map(|field| (*field).to_string())
                .collect::<Vec<_>>(),
            "case {case:?}: expected the Filter to project every mapped field, got {projection:?}"
        );
        assert_eq!(
            projection.get("destinationField").and_then(Value::as_str),
            None,
            "case {case:?}: a projection names no destination field, got {projection:?}"
        );
    }
}

/// What the definition already states is kept rather than stated twice: a declared `Map` keeps
/// its own rename and earns no second mapping, and a declared `Filter` is the flow's only
/// projection.
#[tokio::test]
async fn an_expansion_adds_only_what_the_definition_does_not_already_state() {
    let case = "a Map_all beside a declared rename";
    let router = emulator(case).await;
    put_object(case, &router, SOURCE_BUCKET, "inbound/data.csv", "id,message\n1,x\n").await;

    let renamed = map_task("message", "body");
    let created = call(
        &router,
        "/create-flow",
        &json!({
            "flowName": "map-all-with-declared-map",
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source(Some("CSV")),
            "destinationFlowConfigList": [s3_destination()],
            "tasks": [map_all_task(&[]), renamed.clone()],
        }),
    )
    .await;
    assert!(
        created.is_ok(),
        "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.body
    );
    let tasks = described_tasks(case, &router, "map-all-with-declared-map").await;
    // The declared rename, then the one field it does NOT map, then the projection.
    assert_eq!(
        task_types(&tasks),
        vec![
            MAP_ALL.to_string(),
            MAP.to_string(),
            MAP.to_string(),
            FILTER.to_string()
        ],
        "case {case:?}: expected one Map for the field the definition does not map, got {tasks:?}"
    );
    assert_eq!(
        tasks[1].get("destinationField").and_then(Value::as_str),
        Some("body"),
        "case {case:?}: expected the declared rename to be kept, got {:?}",
        tasks[1]
    );
    assert_eq!(
        (
            source_fields(&tasks[2]),
            tasks[2].get("destinationField").and_then(Value::as_str)
        ),
        (vec!["id".to_string()], Some("id")),
        "case {case:?}: expected the unmapped field to be mapped onto itself, got {:?}",
        tasks[2]
    );
    assert_eq!(
        source_fields(&tasks[3]),
        vec!["id".to_string(), "message".to_string()],
        "case {case:?}: expected the projection over both discovered fields, got {:?}",
        tasks[3]
    );

    let case = "a Map_all beside a declared projection";
    let declared_projection = json!({
        "taskType": FILTER,
        "sourceFields": ["id"],
        "taskProperties": {}
    });
    let created = call(
        &router,
        "/create-flow",
        &json!({
            "flowName": "map-all-with-declared-filter",
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source(Some("CSV")),
            "destinationFlowConfigList": [s3_destination()],
            "tasks": [map_all_task(&[]), declared_projection],
        }),
    )
    .await;
    assert!(
        created.is_ok(),
        "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.body
    );
    let tasks = described_tasks(case, &router, "map-all-with-declared-filter").await;
    assert_eq!(
        task_types(&tasks),
        vec![
            MAP_ALL.to_string(),
            FILTER.to_string(),
            MAP.to_string(),
            MAP.to_string()
        ],
        "case {case:?}: expected no second projection to be added, got {tasks:?}"
    );
    assert_eq!(
        source_fields(&tasks[1]),
        vec!["id".to_string()],
        "case {case:?}: expected the declared projection to be kept, got {:?}",
        tasks[1]
    );
}

/// Where NO schema can be discovered, the flow reports the task it was given: nothing is
/// invented for a source that holds nothing yet, or for a connector endpoint this emulator makes
/// no connection to.
#[tokio::test]
async fn a_source_whose_schema_cannot_be_discovered_is_not_expanded() {
    for (case, flow_name, source) in [
        (
            "an Amazon S3 source holding nothing under its prefix",
            "map-all-empty-source",
            s3_source(Some("CSV")),
        ),
        (
            "a connector application endpoint",
            "map-all-connector-source",
            salesforce_source("Account"),
        ),
    ] {
        let router = emulator(case).await;
        let created = call(
            &router,
            "/create-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": source,
                "destinationFlowConfigList": [s3_destination()],
                "tasks": [map_all_task(&[])],
            }),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.body
        );
        let tasks = described_tasks(case, &router, flow_name).await;
        assert_eq!(
            task_types(&tasks),
            vec![MAP_ALL.to_string()],
            "case {case:?}: expected the declared task alone, got {tasks:?}"
        );
    }
}

/// A flow stored while its source held NOTHING reports the expansion once that source carries
/// records: the mapping a `Map_all` flow reports is its definition against the schema the source
/// carries, so it does not depend on whether the data was there when the flow was defined. Read
/// twice, because a read may not change what the next caller sees.
#[tokio::test]
async fn a_flow_whose_source_fills_up_later_reports_the_expansion() {
    let case = "a flow defined before its source held anything";
    let router = emulator(case).await;
    let flow_name = "map-all-filled-later";
    let created = call(
        &router,
        "/create-flow",
        &json!({
            "flowName": flow_name,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source(Some("CSV")),
            "destinationFlowConfigList": [s3_destination()],
            "tasks": [map_all_task(&[])],
        }),
    )
    .await;
    assert!(
        created.is_ok(),
        "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.body
    );
    assert_eq!(
        task_types(&described_tasks(case, &router, flow_name).await),
        vec![MAP_ALL.to_string()],
        "case {case:?}: expected the declared task alone while the source holds nothing"
    );

    put_object(
        case,
        &router,
        SOURCE_BUCKET,
        "inbound/data.csv",
        "id,message\n1,x\n",
    )
    .await;
    let expected = vec![
        MAP_ALL.to_string(),
        MAP.to_string(),
        MAP.to_string(),
        FILTER.to_string(),
    ];
    let first = described_tasks(case, &router, flow_name).await;
    assert_eq!(
        task_types(&first),
        expected,
        "case {case:?}: expected the expansion once the source carries records, got {first:?}"
    );
    let second = described_tasks(case, &router, flow_name).await;
    assert_eq!(
        second, first,
        "case {case:?}: expected a second read to report the same tasks, got {second:?}"
    );
}

/// The expansion a client READS BACK can be handed straight to `UpdateFlow`: the re-defined flow
/// holds the same list rather than a second copy of it — and a flow re-defined over ANOTHER
/// source is expanded against THAT source's schema.
#[tokio::test]
async fn the_expansion_round_trips_through_update_flow() {
    let case = "a definition read back and re-applied";
    let router = emulator(case).await;
    put_object(case, &router, SOURCE_BUCKET, "inbound/data.csv", "id,message\n1,x\n").await;
    let flow_name = "map-all-round-trip";
    let created = call(
        &router,
        "/create-flow",
        &json!({
            "flowName": flow_name,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source(Some("CSV")),
            "destinationFlowConfigList": [s3_destination()],
            "tasks": [map_all_task(&[])],
        }),
    )
    .await;
    assert!(
        created.is_ok(),
        "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
        created.status,
        created.body
    );
    let stored = described_tasks(case, &router, flow_name).await;

    let re_applied: Answer = call(
        &router,
        "/update-flow",
        &json!({
            "flowName": flow_name,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source(Some("CSV")),
            "destinationFlowConfigList": [s3_destination()],
            "tasks": stored,
        }),
    )
    .await;
    assert!(
        re_applied.is_ok(),
        "case {case:?}: expected UpdateFlow to succeed, got {} {:?}",
        re_applied.status,
        re_applied.body
    );
    let after = described_tasks(case, &router, flow_name).await;
    assert_eq!(
        task_types(&after),
        vec![
            MAP_ALL.to_string(),
            MAP.to_string(),
            MAP.to_string(),
            FILTER.to_string()
        ],
        "case {case:?}: expected the same expansion, got {after:?}"
    );

    // And a re-definition over another source is expanded against THAT source's schema.
    let case = "a definition re-pointed at another prefix";
    put_object(
        case,
        &router,
        SOURCE_BUCKET,
        "other/data.csv",
        "order_id,total,currency\n1,2,EUR\n",
    )
    .await;
    let re_pointed = call(
        &router,
        "/update-flow",
        &json!({
            "flowName": flow_name,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": {
                "connectorType": "S3",
                "sourceConnectorProperties": {
                    "S3": {
                        "bucketName": SOURCE_BUCKET,
                        "bucketPrefix": "other",
                        "s3InputFormatConfig": { "s3InputFileType": "CSV" }
                    }
                }
            },
            "destinationFlowConfigList": [s3_destination()],
            "tasks": [map_all_task(&[])],
        }),
    )
    .await;
    assert!(
        re_pointed.is_ok(),
        "case {case:?}: expected UpdateFlow to succeed, got {} {:?}",
        re_pointed.status,
        re_pointed.body
    );
    let after = described_tasks(case, &router, flow_name).await;
    assert_eq!(
        task_types(&after),
        vec![
            MAP_ALL.to_string(),
            MAP.to_string(),
            MAP.to_string(),
            MAP.to_string(),
            FILTER.to_string()
        ],
        "case {case:?}: expected the new source's three fields to be mapped, got {after:?}"
    );
    assert_eq!(
        source_fields(after.last().expect("the expansion ends in a Filter task")),
        vec![
            "order_id".to_string(),
            "total".to_string(),
            "currency".to_string()
        ],
        "case {case:?}: expected the projection over the new source's fields, got {after:?}"
    );
}
