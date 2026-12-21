// SPDX-License-Identifier: CC0-1.0

//! What a list refuses an `Operator` its filter cannot be compared with, and what it says.
//!
//! RULE: a filter whose operator the filtered attribute cannot be compared with is refused
//! with the one client error these operations model (`InvalidRequestException`, HTTP 400)
//! and the service's own filter-validation failure as the message — fixed text that names
//! neither the filter nor the operator — and the refusal changes nothing: the same filter
//! under an operator the attribute CAN be compared with lists the same records before and
//! after it.
//!
//! The rows span both operations the model gives `Filters` to, every filter name they
//! declare (`TaskFilterName` is `LocationId` and `CreationTime`;
//! `LocationFilterName` is `LocationUri`, `LocationType` and `CreationTime`) and, for each,
//! every value of the model's `Operator` enum that attribute cannot be compared with — the
//! ordering operators on a filter compared as text, and the text operators on one compared
//! as an instant.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite signs for.
const SIGNED_REGION: &str = "us-west-2";

/// The whole message a list refuses an unsupported filter operator with: the service
/// relays the failure its own filter validation raised, which names neither the filter nor
/// the operator, so the text is fixed.
pub(crate) const UNSUPPORTED_OPERATOR_MESSAGE: &str = "Filter validation failed for \
     com.amazonaws.fmrs.commons.exception.FmrsFilterValidationException: Unsupported \
     operator Unknown for the filter: Unsupported operator Unknown for the filter";

/// Every value of the model's `Operator` enum that orders its values, and so cannot be
/// applied to an attribute compared as text.
const ORDERING_OPERATORS: &[&str] = &[
    "LessThan",
    "LessThanOrEqual",
    "GreaterThan",
    "GreaterThanOrEqual",
];

/// Every value of that same enum that compares text, and so cannot be applied to an
/// attribute compared as an instant.
const TEXT_OPERATORS: &[&str] = &["Contains", "NotContains", "BeginsWith"];

/// A router with just this service mounted on a fresh engine.
fn service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call, returning the HTTP status and the parsed response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("FmrsService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDATASYNCTEST/20260101/{SIGNED_REGION}\
                 /datasync/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// A call that must succeed, returning its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A required string member of a response body.
fn string(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// One filter of one operation, and an operator it cannot be compared with.
struct Row {
    operation: &'static str,
    /// The output member the records arrive in.
    items: &'static str,
    /// The identifier each record is read by.
    id: &'static str,
    name: &'static str,
    /// The filter's values, which are well-formed for the filter: what is refused is the
    /// OPERATOR, not the value.
    values: Vec<String>,
    /// The operators this filter cannot be compared with.
    operators: &'static [&'static str],
    /// The operator it CAN be compared with, and what listing under it must report.
    supported: &'static str,
    expected: Vec<String>,
}

/// RULE: an operator the filtered attribute cannot be compared with is refused with the
/// service's filter-validation message, and the refusal changes nothing.
#[tokio::test]
async fn an_unsupported_filter_operator_is_refused_with_the_filter_validation_message() {
    let router = service();
    let case = "the fixture";
    let source = create_location(&router, "filter-validation-source", case).await;
    let destination = create_location(&router, "filter-validation-destination", case).await;
    let created = ok(
        &router,
        "CreateTask",
        json!({
            "SourceLocationArn": &source,
            "DestinationLocationArn": &destination,
            "Name": "filter-validation",
        }),
        case,
    )
    .await;
    let task_arn = string(&created, "TaskArn", case);
    let source_uri = location_uri(&router, &source, case).await;

    let rows = vec![
        Row {
            operation: "ListTasks",
            items: "Tasks",
            id: "TaskArn",
            name: "LocationId",
            values: vec![destination.clone()],
            operators: ORDERING_OPERATORS,
            supported: "Equals",
            expected: vec![task_arn.clone()],
        },
        Row {
            operation: "ListTasks",
            items: "Tasks",
            id: "TaskArn",
            name: "CreationTime",
            values: vec!["0".to_string()],
            operators: TEXT_OPERATORS,
            supported: "GreaterThan",
            expected: vec![task_arn.clone()],
        },
        Row {
            operation: "ListLocations",
            items: "Locations",
            id: "LocationArn",
            name: "LocationUri",
            values: vec![source_uri],
            operators: ORDERING_OPERATORS,
            supported: "Equals",
            expected: vec![source.clone()],
        },
        Row {
            operation: "ListLocations",
            items: "Locations",
            id: "LocationArn",
            name: "LocationType",
            values: vec!["S3".to_string()],
            operators: ORDERING_OPERATORS,
            supported: "Equals",
            expected: vec![source.clone(), destination.clone()],
        },
        Row {
            operation: "ListLocations",
            items: "Locations",
            id: "LocationArn",
            name: "CreationTime",
            values: vec!["0".to_string()],
            operators: TEXT_OPERATORS,
            supported: "GreaterThan",
            expected: vec![source.clone(), destination.clone()],
        },
    ];

    for row in &rows {
        let supported_filter = json!([{
            "Name": row.name,
            "Operator": row.supported,
            "Values": row.values,
        }]);
        let before = listed(&router, row, supported_filter.clone(), "before the refusal").await;
        assert_eq!(
            before, row.expected,
            "case {operation} {name} {supported}: expected {expected:?} before the refusal, \
             got {before:?}",
            operation = row.operation,
            name = row.name,
            supported = row.supported,
            expected = row.expected
        );

        for operator in row.operators {
            let case = format!("{} {} {operator}", row.operation, row.name);
            let (status, parsed) = call(
                &router,
                row.operation,
                json!({
                    "Filters": [{
                        "Name": row.name,
                        "Operator": operator,
                        "Values": row.values,
                    }],
                }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the refusal to answer 400, got {status} with {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default();
            assert!(
                wire_type.contains("InvalidRequestException"),
                "case {case:?}: expected an InvalidRequestException, got {parsed}"
            );
            let message = parsed["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, UNSUPPORTED_OPERATOR_MESSAGE,
                "case {case:?}: expected the filter-validation message, got {message:?}"
            );
        }

        let after = listed(&router, row, supported_filter, "after the refusal").await;
        assert_eq!(
            after, row.expected,
            "case {operation} {name} {supported}: expected {expected:?} after the refusal, \
             got {after:?}",
            operation = row.operation,
            name = row.name,
            supported = row.supported,
            expected = row.expected
        );
    }
}

/// The identifiers `row`'s operation reports for `filters`.
async fn listed(router: &MultiServiceRouter, row: &Row, filters: Value, case: &str) -> Vec<String> {
    let case = format!("{} {} {case}", row.operation, row.name);
    let page = ok(router, row.operation, json!({ "Filters": filters }), &case).await;
    page[row.items]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| string(entry, row.id, &case))
        .collect()
}

/// An Amazon S3 transfer location, created and returned by ARN.
async fn create_location(router: &MultiServiceRouter, bucket: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateLocationS3",
        json!({
            "S3BucketArn": format!("arn:aws:s3:::{bucket}"),
            "S3Config": { "BucketAccessRoleArn": "arn:aws:iam::000000000000:role/datasync" },
        }),
        case,
    )
    .await;
    string(&created, "LocationArn", case)
}

/// The `LocationUri` the location `arn` reports, so a `LocationUri` filter is compared
/// against the value the service itself stored.
async fn location_uri(router: &MultiServiceRouter, arn: &str, case: &str) -> String {
    let described = ok(
        router,
        "DescribeLocationS3",
        json!({ "LocationArn": arn }),
        case,
    )
    .await;
    string(&described, "LocationUri", case)
}
