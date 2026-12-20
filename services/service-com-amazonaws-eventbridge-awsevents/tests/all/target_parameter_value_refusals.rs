// SPDX-License-Identifier: CC0-1.0

//! What `PutTargets` refuses a target whose own parameter BLOCK states a figure
//! outside the range that figure is published with, or states one thing in two
//! ways — end to end over the wire (`awsJson1_1`, `POST /` with `X-Amz-Target:
//! AWSEvents.PutTargets`) through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: a parameter block configures the delivery to ONE class
//! of resource, and EventBridge holds each member of it to what the service it
//! calls accepts, so a target it could never deliver to as configured is refused
//! when the target is WRITTEN rather than stored and found undeliverable at every
//! firing. Two readings:
//!
//! 1. A figure outside its published range is refused naming the block's own
//!    member that carries it and the range: `Parameter <member> is not valid.
//!    Reason: <figure> must be in between <fewest> and <most>.` The ranges are
//!    the ones the model publishes — "the size of the array, if this is an array
//!    batch job. Valid values are integers between 2 and 10,000"
//!    (`BatchArrayProperties$Size`) and "the number of times to attempt to retry,
//!    if the job fails. Valid values are 1–10" (`BatchRetryStrategy$Attempts`) —
//!    neither of which the model expresses as a `@range`, so the boundary
//!    validator passes any figure (`smithy_query(query="shape",
//!    shape="BatchArrayProperties,BatchRetryStrategy")`).
//! 2. Two members that state ONE thing in two ways cannot both be given: the
//!    statement a Redshift cluster target runs (a single one or a list of them)
//!    and the credentials it runs under (a database user or the secret holding
//!    them). That refusal is worded about the TARGET, because what is wrong is the
//!    pair rather than either member: `Parameter(s) not valid for target <the
//!    target's Id>. Reason: Either <one> or <the other> ... but not both`.
//!
//! `PutTargets` models no client-input error of its own
//! (`smithy_query(query="operation", operation="PutTargets")` lists
//! `ConcurrentModificationException`, `InternalException`,
//! `LimitExceededException`, `ManagedRuleException` and
//! `ResourceNotFoundException`), so the refusal travels on the 400
//! `ValidationException` channel this service answers every input violation on,
//! and the request is refused as a WHOLE: `ListTargetsByRule` lists no target of
//! it.
//!
//! The rows span the classes rather than one case: each range is asserted on its
//! published bounds, on one figure past each bound, and on the figure a block
//! carrying no figure at all states; each exclusive pair is asserted on both
//! members together and on each member alone as the accepted control.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The emulator: one router carrying only this service over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call to this service.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let credential = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!("AWS4-HMAC-SHA256 Credential={credential}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// The account every ARN below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The wire error code (`__type`), without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|name| name.rsplit('#').next().unwrap_or(name).to_string())
        .unwrap_or_default()
}

/// The `message` an error body carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A DISABLED rule to hang the targets of one row off, so no firing is involved
/// in what the row asserts.
async fn given_rule(router: &MultiServiceRouter, rule: &str) {
    let (status, body) = call(
        router,
        "PutRule",
        &json!({
            "Name": rule,
            "EventPattern": r#"{"source":["com.demo.widgets"]}"#,
            "State": "DISABLED",
        }),
    )
    .await;
    assert_eq!(status, 200, "PutRule for {rule:?} answered {status} {body}");
}

/// The ids `ListTargetsByRule` lists for `rule`.
async fn listed_ids(router: &MultiServiceRouter, case: &str, rule: &str) -> Vec<String> {
    let (status, body) = call(router, "ListTargetsByRule", &json!({ "Rule": rule })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTargetsByRule answered {status} {body}"
    );
    body["Targets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|target| target["Id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The role a target of a class EventBridge invokes by calling its service hands
/// over: such a target names one whatever else it carries, so each row below
/// differs from an accepted one in its parameter block alone.
fn invoke_role() -> String {
    format!("arn:aws:iam::{}:role/events-invoke", account())
}

/// A Batch job queue target carrying `block` as its `BatchParameters`.
fn batch_target(id: &str, block: Value) -> Value {
    json!({
        "Id": id,
        "Arn": format!("arn:aws:batch:{REGION}:{}:job-queue/nightly", account()),
        "RoleArn": invoke_role(),
        "BatchParameters": block,
    })
}

/// A Redshift cluster target carrying `block` as its `RedshiftDataParameters`.
fn redshift_target(id: &str, block: Value) -> Value {
    json!({
        "Id": id,
        "Arn": format!("arn:aws:redshift:{REGION}:{}:cluster:reports", account()),
        "RoleArn": invoke_role(),
        "RedshiftDataParameters": block,
    })
}

/// The members a Batch submission needs beside the figures under test: both are
/// `@required` on `BatchParameters`.
fn batch_job() -> (String, String) {
    ("nightly-report".to_string(), "nightly".to_string())
}

/// What a refusal states for a figure outside its published range.
fn out_of_range(member: &str, figure: &str, fewest: i64, most: i64) -> String {
    format!("Parameter {member} is not valid. Reason: {figure} must be in between {fewest} and {most}.")
}

/// What a refusal states for a target whose block states one thing in two ways.
fn not_valid_pair(target_id: &str, reason: &str) -> String {
    format!("Parameter(s) not valid for target {target_id}. Reason: {reason}")
}

/// One row: the case, the target the request carries, and the sentence the call
/// is refused with — `None` for a target the call stores.
struct Row {
    case: &'static str,
    target: Value,
    refused: Option<String>,
}

/// The rows the range half of the rule is asserted on: each published bound, one
/// figure past it, and the figure a block carrying none at all states.
fn range_rows() -> Vec<Row> {
    let (definition, name) = batch_job();
    let size_refusal = out_of_range("ArrayProperties", "Size", 2, 10_000);
    let attempts_refusal = out_of_range("RetryStrategy", "Attempts", 1, 10);
    let array = |size: Option<i64>| {
        let mut properties = json!({});
        if let Some(size) = size {
            properties["Size"] = json!(size);
        }
        json!({ "JobDefinition": definition, "JobName": name, "ArrayProperties": properties })
    };
    let retry = |attempts: Option<i64>| {
        let mut strategy = json!({});
        if let Some(attempts) = attempts {
            strategy["Attempts"] = json!(attempts);
        }
        json!({ "JobDefinition": definition, "JobName": name, "RetryStrategy": strategy })
    };
    vec![
        Row {
            case: "an array size one below the smallest array",
            target: batch_target("array-1", array(Some(1))),
            refused: Some(size_refusal.clone()),
        },
        Row {
            case: "an array size of zero",
            target: batch_target("array-0", array(Some(0))),
            refused: Some(size_refusal.clone()),
        },
        Row {
            case: "array properties naming no size at all",
            target: batch_target("array-none", array(None)),
            refused: Some(size_refusal.clone()),
        },
        Row {
            case: "an array size one past the largest array",
            target: batch_target("array-big", array(Some(10_001))),
            refused: Some(size_refusal.clone()),
        },
        Row {
            case: "an array size at the smallest array",
            target: batch_target("array-2", array(Some(2))),
            refused: None,
        },
        Row {
            case: "an array size at the largest array",
            target: batch_target("array-max", array(Some(10_000))),
            refused: None,
        },
        Row {
            case: "a retry count one past the most retries",
            target: batch_target("retry-11", retry(Some(11))),
            refused: Some(attempts_refusal.clone()),
        },
        Row {
            case: "a retry count of zero",
            target: batch_target("retry-0", retry(Some(0))),
            refused: Some(attempts_refusal.clone()),
        },
        Row {
            case: "a retry strategy naming no count at all",
            target: batch_target("retry-none", retry(None)),
            refused: Some(attempts_refusal),
        },
        Row {
            case: "a retry count at the fewest retries",
            target: batch_target("retry-1", retry(Some(1))),
            refused: None,
        },
        Row {
            case: "a retry count at the most retries",
            target: batch_target("retry-10", retry(Some(10))),
            refused: None,
        },
        Row {
            case: "a job carrying neither block",
            target: batch_target(
                "plain",
                json!({ "JobDefinition": definition, "JobName": name }),
            ),
            refused: None,
        },
    ]
}

/// The rows the exclusivity half of the rule is asserted on: both members of each
/// pair together, and each member alone as the accepted control.
fn pair_rows() -> Vec<Row> {
    let secret = format!(
        "arn:aws:secretsmanager:{REGION}:{}:secret:reports-ab1234",
        account()
    );
    let statements = not_valid_pair(
        "statements",
        "Either RedshiftDataParameters.sql or RedshiftDataParameters.sqls need to be provided, \
         but not both",
    );
    let credentials = not_valid_pair(
        "credentials",
        "Either RedshiftDataParameters.dBUser or RedshiftDataParameters.secretsManagerArn could \
         be provided, but not both",
    );
    vec![
        Row {
            case: "a statement given both on its own and as a list",
            target: redshift_target(
                "statements",
                json!({
                    "Database": "reports",
                    "Sql": "select 1",
                    "Sqls": ["select 1", "select 2"],
                }),
            ),
            refused: Some(statements),
        },
        Row {
            case: "credentials given as both a user and a secret",
            target: redshift_target(
                "credentials",
                json!({
                    "Database": "reports",
                    "Sql": "select 1",
                    "DbUser": "reporter",
                    "SecretManagerArn": secret.clone(),
                }),
            ),
            refused: Some(credentials),
        },
        Row {
            case: "a single statement alone",
            target: redshift_target(
                "one-statement",
                json!({ "Database": "reports", "Sql": "select 1" }),
            ),
            refused: None,
        },
        Row {
            case: "a list of statements alone",
            target: redshift_target(
                "statement-list",
                json!({ "Database": "reports", "Sqls": ["select 1", "select 2"] }),
            ),
            refused: None,
        },
        Row {
            case: "a database user alone",
            target: redshift_target(
                "user",
                json!({ "Database": "reports", "Sql": "select 1", "DbUser": "reporter" }),
            ),
            refused: None,
        },
        Row {
            case: "a secret alone",
            target: redshift_target(
                "secret",
                json!({
                    "Database": "reports",
                    "Sql": "select 1",
                    "SecretManagerArn": secret,
                }),
            ),
            refused: None,
        },
    ]
}

/// Run one row: the call is refused with the row's sentence and stores nothing,
/// or it is accepted and the target is listed back.
async fn assert_row(router: &MultiServiceRouter, rule: &str, row: &Row) {
    let id = row.target["Id"].as_str().unwrap_or_default().to_string();
    let (status, body) = call(
        router,
        "PutTargets",
        &json!({ "Rule": rule, "Targets": [row.target.clone()] }),
    )
    .await;
    match &row.refused {
        Some(expected) => {
            assert_eq!(
                status, 400,
                "case {:?}: expected the target to be refused, got {status} {body}",
                row.case
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {:?}: expected ValidationException, got {body}",
                row.case
            );
            let actual = error_message(&body);
            assert_eq!(
                &actual, expected,
                "case {:?}: expected {expected:?}, got {actual:?}",
                row.case
            );
            let ids = listed_ids(router, row.case, rule).await;
            assert!(
                !ids.contains(&id),
                "case {:?}: a refused request stores no target, the rule lists {ids:?}",
                row.case
            );
        }
        None => {
            assert_eq!(
                status, 200,
                "case {:?}: expected the target to be stored, got {status} {body}",
                row.case
            );
            assert_eq!(
                body["FailedEntryCount"],
                json!(0),
                "case {:?}: expected no failed entry, got {body}",
                row.case
            );
            let ids = listed_ids(router, row.case, rule).await;
            assert!(
                ids.contains(&id),
                "case {:?}: expected the rule to list {id:?}, it lists {ids:?}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_block_figure_outside_its_published_range_is_refused_and_stores_no_target() {
    let router = emulator();
    for (index, row) in range_rows().iter().enumerate() {
        let rule = format!("batch-range-{index}");
        given_rule(&router, &rule).await;
        assert_row(&router, &rule, row).await;
    }
}

#[tokio::test]
async fn a_block_stating_one_thing_in_two_ways_is_refused_and_stores_no_target() {
    let router = emulator();
    for (index, row) in pair_rows().iter().enumerate() {
        let rule = format!("redshift-pair-{index}");
        given_rule(&router, &rule).await;
        assert_row(&router, &rule, row).await;
    }
}
