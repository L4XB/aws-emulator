// SPDX-License-Identifier: CC0-1.0

//! The `Map_all` task of an `AWS::AppFlow::Flow` a stack declares, read back out of Amazon
//! AppFlow itself — the deployment path a client takes.
//!
//! **The rule under test.** A `Map_all` task names no field, so the service that owns the flow
//! discovers its source connector's schema and stores, beside the declared task, one `Map` task
//! per discovered field (that field read, the same name written) and one trailing `Filter` task
//! projecting them — so a client that deployed the template reads WHICH fields the flow moves
//! out of `DescribeFlow` rather than a flow that maps nothing. The declared task keeps its own
//! `TaskProperties`.
//!
//! The rows differ along what the rule generalises over: whether the declaration states the
//! source's input file type at all, and which fields — how many, under which names — the objects
//! at the source location carry. The buckets, their policies and the source object are put in
//! place BEFORE the stack, exactly as a client does it, and the stack declares the flow alone.
//!
//! Everything goes through the one router `harness.rs` builds: CloudFormation over its awsQuery
//! wire, Amazon S3 over its REST wire, Amazon AppFlow over its `restJson1` wire.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{create_stack, settled_stack_status, REGION};

/// The type under test, and the logical id every template declares it under.
const FLOW: &str = "AWS::AppFlow::Flow";
const FLOW_ID: &str = "Flow";

/// The status a deployment of a flow the owning service accepts settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The service principal Amazon AppFlow reads a source bucket and writes a destination bucket
/// AS, and the account every ARN this emulator mints carries.
const APPFLOW_PRINCIPAL: &str = "appflow.amazonaws.com";
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// Every action a run of the flow takes on either end of the transfer.
const EVERY_RUN_ACTION: [&str; 3] = ["s3:ListBucket", "s3:GetObject", "s3:PutObject"];

/// The prefixes the source files sit under and the destination writes under.
const SOURCE_PREFIX: &str = "input";
const DESTINATION_PREFIX: &str = "output";

/// The task types the expansion is read as.
const MAP_ALL: &str = "Map_all";
const MAP: &str = "Map";
const FILTER: &str = "Filter";

/// One request addressed to the object store, path-style.
async fn s3_request(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The bucket policy AppFlow asks a caller to place on a bucket it reads or writes.
fn appflow_bucket_policy(bucket: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowAppFlow",
            "Effect": "Allow",
            "Principal": { "Service": APPFLOW_PRINCIPAL },
            "Action": EVERY_RUN_ACTION,
            "Resource": [
                format!("arn:aws:s3:::{bucket}"),
                format!("arn:aws:s3:::{bucket}/*"),
            ],
            "Condition": { "StringEquals": { "aws:SourceAccount": ACCOUNT } },
        }],
    })
}

/// Create `bucket` and place that policy on it, as a client does before deploying the flow.
async fn stand_up_bucket(case: &str, router: &MultiServiceRouter, bucket: &str) {
    let (status, body) = s3_request(router, "PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBucket of {bucket} to succeed, got {status} {body:?}"
    );
    let policy = appflow_bucket_policy(bucket).to_string();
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

/// The template a row deploys: the flow alone, between buckets that already exist.
fn template(row: &Row) -> String {
    let mut source = json!({
        "BucketName": row.source_bucket,
        "BucketPrefix": SOURCE_PREFIX,
    });
    if let Some(file_type) = row.input_file_type {
        source["S3InputFormatConfig"] = json!({ "S3InputFileType": file_type });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            FLOW_ID: {
                "Type": FLOW,
                "Properties": {
                    "FlowName": row.flow,
                    "TriggerConfig": { "TriggerType": "OnDemand" },
                    "SourceFlowConfig": {
                        "ConnectorType": "S3",
                        "SourceConnectorProperties": { "S3": source },
                    },
                    "DestinationFlowConfigList": [{
                        "ConnectorType": "S3",
                        "DestinationConnectorProperties": {
                            "S3": {
                                "BucketName": row.destination_bucket,
                                "BucketPrefix": DESTINATION_PREFIX,
                                "S3OutputFormatConfig": { "FileType": "JSON" },
                            },
                        },
                    }],
                    "Tasks": [{
                        "TaskType": MAP_ALL,
                        "SourceFields": [],
                        "TaskProperties": [
                            { "Key": "EXCLUDE_SOURCE_FIELDS_LIST", "Value": "[]" },
                        ],
                    }],
                },
            },
        },
    })
    .to_string()
}

/// The flow Amazon AppFlow holds under `name` — that service's own read, which is what says
/// what the deployment stored.
async fn held_flow(case: &str, router: &MultiServiceRouter, name: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://appflow.{REGION}.amazonaws.com/describe-flow"
        ))
        .header("host", format!("appflow.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/appflow/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(json!({ "flowName": name }).to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "case {case:?}: expected AppFlow to hold the flow {name}, got {}",
        String::from_utf8_lossy(response.body())
    );
    serde_json::from_slice(response.body()).unwrap_or(Value::Null)
}

/// One deployment: what the source holds, what the declaration says about it, and the fields the
/// expansion is expected to map.
struct Row {
    case: &'static str,
    stack: &'static str,
    flow: &'static str,
    source_bucket: &'static str,
    destination_bucket: &'static str,
    /// The `S3InputFileType` the declaration states, where it states one.
    input_file_type: Option<&'static str>,
    /// The object at the source location, as (key, bytes).
    source_object: (&'static str, &'static str),
    /// The fields the expansion is expected to map, in order.
    expected: &'static [&'static str],
}

/// A deployed `Map_all` flow reports the expansion in Amazon AppFlow itself.
#[tokio::test]
async fn a_deployed_map_all_flow_reports_the_expanded_task_list() {
    let rows = [
        Row {
            case: "a CSV source the declaration states the file type of",
            stack: "appflow-map-all-csv",
            flow: "appflow-map-all-csv",
            source_bucket: "appflow-map-all-csv-in",
            destination_bucket: "appflow-map-all-csv-out",
            input_file_type: Some("CSV"),
            source_object: ("input/data.csv", "id,message\n1,x\n"),
            expected: &["id", "message"],
        },
        Row {
            case: "a CSV source the declaration states no file type for",
            stack: "appflow-map-all-untyped",
            flow: "appflow-map-all-untyped",
            source_bucket: "appflow-map-all-untyped-in",
            destination_bucket: "appflow-map-all-untyped-out",
            input_file_type: None,
            source_object: ("input/data.csv", "id,message\n1,x\n"),
            expected: &["id", "message"],
        },
        Row {
            case: "a JSON source carrying three fields",
            stack: "appflow-map-all-json",
            flow: "appflow-map-all-json",
            source_bucket: "appflow-map-all-json-in",
            destination_bucket: "appflow-map-all-json-out",
            input_file_type: Some("JSON"),
            source_object: (
                "input/orders.json",
                r#"[{"order_id":"1","total":"2","currency":"EUR"}]"#,
            ),
            expected: &["order_id", "total", "currency"],
        },
    ];
    let router = crate::harness::router();
    for row in rows {
        let case = row.case;
        // The buckets, their grants and the source object are in place before the stack, which
        // is the order a client does it in.
        stand_up_bucket(case, &router, row.source_bucket).await;
        stand_up_bucket(case, &router, row.destination_bucket).await;
        let (key, body) = row.source_object;
        let (status, answered) = s3_request(
            &router,
            "PUT",
            &format!("/{}/{key}", row.source_bucket),
            body.as_bytes(),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the source object to be stored, got {status} {answered:?}"
        );

        let (status, created) = create_stack(&router, row.stack, &template(&row), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
        );
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, CREATE_COMPLETE,
            "case {case:?}: expected the stack to create the flow, got {settled:?}"
        );

        let flow = held_flow(case, &router, row.flow).await;
        let tasks = flow
            .get("tasks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let task_types: Vec<&str> = tasks
            .iter()
            .map(|task| task.get("taskType").and_then(Value::as_str).unwrap_or(""))
            .collect();
        let mut expected_types = vec![MAP_ALL];
        expected_types.extend(row.expected.iter().map(|_| MAP));
        expected_types.push(FILTER);
        assert_eq!(
            task_types, expected_types,
            "case {case:?}: expected the Map_all expansion for {:?}, got {tasks:?}",
            row.expected
        );
        // The declared task keeps the properties the template stated for it.
        assert_eq!(
            tasks
                .first()
                .and_then(|task| task.pointer("/taskProperties/EXCLUDE_SOURCE_FIELDS_LIST"))
                .and_then(Value::as_str),
            Some("[]"),
            "case {case:?}: expected the declared task properties to be kept, got {tasks:?}"
        );
        // Every discovered field is mapped onto itself, and the projection covers them all.
        let destinations: Vec<&str> = tasks[1..tasks.len() - 1]
            .iter()
            .map(|task| {
                task.get("destinationField")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            })
            .collect();
        assert_eq!(
            destinations, row.expected,
            "case {case:?}: expected one Map per discovered field, got {tasks:?}"
        );
        let projected: Vec<&str> = tasks
            .last()
            .and_then(|task| task.get("sourceFields"))
            .and_then(Value::as_array)
            .map(|fields| {
                fields
                    .iter()
                    .map(|field| field.as_str().unwrap_or(""))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            projected, row.expected,
            "case {case:?}: expected the projection over every mapped field, got {tasks:?}"
        );
    }
}
