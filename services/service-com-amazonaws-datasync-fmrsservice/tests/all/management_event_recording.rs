// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for DataSync.
//!
//! RULE: a service records every control-plane call it serves as a management event of its
//! own event source, whatever that call answered — a call it served and a call its handler
//! refused are both events of the account, each carrying the operation's own `readOnly`, the
//! members the request carried as `requestParameters`, the document a mutating call answered
//! as `responseElements`, the error code and message the caller was answered with, and the
//! `requestID` that very response named. A call this emulator never served — one it answers
//! as not implemented — is no call of the account's API, so event history holds none.
//!
//! The rows span what the rule generalises over: which operation was called (a create of a
//! location, a create of a task, a read of one task, a listing that names no resource, a
//! delete), the two outcomes a served call can have, the operation's own read/write kind, and
//! — on the other side of the rule — an operation this emulator answers 501 for.
//!
//! Every call goes over the wire the way a client's does, and the records are read back out
//! of the SHARED log in the engine the service is mounted on: the one store CloudTrail's
//! `LookupEvents` reports.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite signs for. Deliberately NOT the emulator's
/// default, so a record that carries it proves the Region came from the request itself.
const SIGNED_REGION: &str = "eu-west-2";

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test (the model's own
/// `awsService.cloudTrailEventSource`).
const EVENT_SOURCE: &str = "datasync.amazonaws.com";

/// The `eventCategory` of a management event, spelled here independently of the crate under
/// test.
const EVENT_CATEGORY: &str = "Management";

/// The one modelled client error of this service, which is the `errorCode` a record of a
/// refused call carries.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The literal a record carries in place of a value the serving API withholds, spelled here
/// independently of the crate under test.
const REDACTED: &str = "HIDDEN_DUE_TO_SECURITY_REASONS";

/// A location ARN of the right SHAPE that this account holds no location for: the member a
/// refused `CreateTask` names.
const ABSENT_LOCATION: &str =
    "arn:aws:datasync:eu-west-2:000000000000:location/loc-00000000000000000";

/// A router with just this service mounted on a fresh engine, and that engine — which is
/// where the account's management-event log lives.
fn service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// What one call answered: its status, the id the response named its request by, and the
/// parsed body.
struct Answered {
    status: u16,
    request_id: String,
    body: Value,
}

/// One `awsJson1_1` call, the way a client makes it.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> Answered {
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
    let request_id = response
        .headers()
        .get("x-amzn-requestid")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    Answered {
        status,
        request_id,
        body: parsed,
    }
}

/// A call that must be served, returning what it answered.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Answered {
    let answered = call(router, operation, body).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected {operation} to answer 200, got {} with {}",
        answered.status, answered.body
    );
    answered
}

/// Every record the shared log holds, newest last.
fn recorded(engine: &engine::InMemoryEngine) -> Vec<ManagementEvent> {
    let log = engine.state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// The ONE record naming request `request_id` — the join a client holding a response makes
/// into event history — as the document CloudTrail reports in an event's `CloudTrailEvent`.
fn joined_by_request_id(case: &str, records: &[ManagementEvent], request_id: &str) -> Value {
    assert!(
        !request_id.is_empty(),
        "case {case:?}: the response named no request id, so no record can be joined to it"
    );
    let found: Vec<&ManagementEvent> = records
        .iter()
        .filter(|record| record.request_id == request_id)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming request {request_id:?}, got {}",
        found.len()
    );
    assert_eq!(
        found[0].event_category, EVENT_CATEGORY,
        "case {case:?}: expected a management event, got {:?}",
        found[0].event_category
    );
    found[0].to_cloudtrail_event_json()
}

/// A plain-bucket Amazon S3 location, created over the wire and returned by ARN.
async fn bucket_location(router: &MultiServiceRouter, bucket: &str, case: &str) -> String {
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
    created.body["LocationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateLocationS3 answered no LocationArn"))
        .to_string()
}

/// One call under test and what its record must carry.
struct Audited {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The `errorCode` the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// JSON pointers into the record's `responseElements` that must each hold a non-empty
    /// string; empty for a record that must carry no `responseElements` at all.
    response: Vec<&'static str>,
}

/// RULE: every control-plane call this service serves — answered or refused — is recorded in
/// the account's event history as a management event of `datasync.amazonaws.com`, carrying
/// the operation's name and read/write kind, the Region the call was signed for, the members
/// the request carried, what a mutating call answered, and the refusal the caller was
/// answered with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let case = "fixtures";
    let (router, engine) = service();
    let source = bucket_location(&router, "audited-source", case).await;
    let destination = bucket_location(&router, "audited-destination", case).await;
    let task = ok(
        &router,
        "CreateTask",
        json!({
            "SourceLocationArn": source,
            "DestinationLocationArn": destination,
            "Name": "audited-fixture",
        }),
        case,
    )
    .await;
    let task_arn = task.body["TaskArn"]
        .as_str()
        .expect("CreateTask answered a TaskArn")
        .to_string();

    let rows = vec![
        Audited {
            case: "a create of a location the handler serves",
            operation: "CreateLocationS3",
            body: json!({
                "S3BucketArn": "arn:aws:s3:::audited-rows",
                "S3Config": { "BucketAccessRoleArn": "arn:aws:iam::000000000000:role/datasync" },
            }),
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![("/s3BucketArn", json!("arn:aws:s3:::audited-rows"))],
            // The created location's own ARN: the identifier an auditor joins the record to
            // the resource by.
            response: vec!["/locationArn"],
        },
        Audited {
            case: "a create of a task the handler serves",
            operation: "CreateTask",
            body: json!({
                "SourceLocationArn": source.clone(),
                "DestinationLocationArn": destination.clone(),
                "Name": "audited-second",
            }),
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![
                ("/name", json!("audited-second")),
                ("/sourceLocationArn", json!(source.clone())),
                ("/destinationLocationArn", json!(destination.clone())),
            ],
            response: vec!["/taskArn"],
        },
        Audited {
            case: "a create of a task the handler refuses for a location nothing holds",
            operation: "CreateTask",
            body: json!({
                "SourceLocationArn": source.clone(),
                "DestinationLocationArn": ABSENT_LOCATION,
                "Name": "audited-refused",
            }),
            status: 400,
            read_only: false,
            error_code: Some(INVALID_REQUEST_EXCEPTION),
            parameters: vec![
                ("/name", json!("audited-refused")),
                ("/destinationLocationArn", json!(ABSENT_LOCATION)),
            ],
            response: vec![],
        },
        Audited {
            case: "a read of one task",
            operation: "DescribeTask",
            body: json!({ "TaskArn": task_arn.clone() }),
            status: 200,
            read_only: true,
            error_code: None,
            parameters: vec![("/taskArn", json!(task_arn.clone()))],
            response: vec![],
        },
        Audited {
            case: "a listing that names no resource",
            operation: "ListTasks",
            body: json!({}),
            status: 200,
            read_only: true,
            error_code: None,
            parameters: vec![],
            response: vec![],
        },
        Audited {
            case: "a delete whose modelled output declares no member",
            operation: "DeleteTask",
            body: json!({ "TaskArn": task_arn.clone() }),
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![("/taskArn", json!(task_arn.clone()))],
            response: vec![],
        },
    ];

    for row in rows {
        let answered = call(&router, row.operation, row.body.clone()).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected {} to answer {}, got {} with {}",
            row.case, row.operation, row.status, answered.status, answered.body
        );
        let record = joined_by_request_id(row.case, &recorded(&engine), &answered.request_id);
        assert_eq!(
            (
                record.get("eventSource"),
                record.get("eventName"),
                record.get("awsRegion"),
                record.get("readOnly"),
            ),
            (
                Some(&json!(EVENT_SOURCE)),
                Some(&json!(row.operation)),
                Some(&json!(SIGNED_REGION)),
                Some(&json!(row.read_only)),
            ),
            "case {:?}: wrong event identity, got {record}",
            row.case
        );
        assert_eq!(
            record.get("errorCode").and_then(Value::as_str),
            row.error_code,
            "case {:?}: wrong recorded errorCode, got {record}",
            row.case
        );
        // The message a record carries is the one the CALLER was answered with.
        let answered_message = answered.body.get("message").and_then(Value::as_str);
        assert_eq!(
            record.get("errorMessage").and_then(Value::as_str),
            answered_message,
            "case {:?}: expected the caller's own message {answered_message:?}, got {record}",
            row.case
        );
        for (pointer, expected) in &row.parameters {
            assert_eq!(
                record.pointer(&format!("/requestParameters{pointer}")),
                Some(expected),
                "case {:?}: expected requestParameters{pointer} to be {expected}, got {record}",
                row.case
            );
        }
        if row.response.is_empty() {
            assert_eq!(
                record.get("responseElements"),
                Some(&Value::Null),
                "case {:?}: expected no responseElements, got {record}",
                row.case
            );
        } else {
            for pointer in &row.response {
                let answered = record
                    .pointer(&format!("/responseElements{pointer}"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert!(
                    !answered.is_empty(),
                    "case {:?}: expected responseElements{pointer} to carry what the call \
                     answered, got {record}",
                    row.case
                );
            }
        }
    }
}

/// RULE: a mutating call's record carries what the call ANSWERED, so the identifier the
/// account's new resource is addressed by is in event history beside the parameters that made
/// it.
///
/// The rows span the two resource kinds a create of this service mints an identifier for.
#[tokio::test]
async fn a_mutating_call_records_the_identifier_it_answered() {
    let (router, engine) = service();
    let source = bucket_location(&router, "answered-source", "fixtures").await;
    let destination = bucket_location(&router, "answered-destination", "fixtures").await;
    // (case, the operation, its body, the member its answer and its record both carry)
    let rows = vec![
        (
            "a location create",
            "CreateLocationS3",
            json!({
                "S3BucketArn": "arn:aws:s3:::answered-location",
                "S3Config": { "BucketAccessRoleArn": "arn:aws:iam::000000000000:role/datasync" },
            }),
            "LocationArn",
        ),
        (
            "a task create",
            "CreateTask",
            json!({
                "SourceLocationArn": source,
                "DestinationLocationArn": destination,
                "Name": "answered-task",
            }),
            "TaskArn",
        ),
    ];
    for (case, operation, body, member) in rows {
        let answered = ok(&router, operation, body, case).await;
        let minted = answered.body[member]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: {operation} answered no {member}"))
            .to_string();
        let record = joined_by_request_id(case, &recorded(&engine), &answered.request_id);
        let recorded_member = service_common::management_events::recorded_member_name(member);
        assert_eq!(
            record.pointer(&format!("/responseElements/{recorded_member}")),
            Some(&json!(minted)),
            "case {case:?}: expected the record to carry the {member} the call answered \
             ({minted:?}), got {record}"
        );
    }
}

/// RULE: a record carries the redaction literal in place of a request member this model marks
/// `@sensitive`, so the credential a caller sent reaches no audit record.
///
/// The row drives the one `@sensitive` member of a create this emulator serves; the two
/// others this service withholds (`Password`, `Token`) are the same member set, applied by
/// name wherever a shape carries one.
#[tokio::test]
async fn a_sensitive_request_member_is_recorded_redacted() {
    let case = "an object-storage secret key";
    let (router, engine) = service();
    let answered = ok(
        &router,
        "CreateLocationObjectStorage",
        json!({
            "ServerHostname": "audited.example.com",
            "BucketName": "audited-bucket",
            "AccessKey": "reader",
            "SecretKey": "s3cr3t",
        }),
        case,
    )
    .await;
    let record = joined_by_request_id(case, &recorded(&engine), &answered.request_id);
    assert_eq!(
        (
            record.pointer("/requestParameters/secretKey"),
            record.pointer("/requestParameters/accessKey"),
        ),
        (Some(&json!(REDACTED)), Some(&json!("reader"))),
        "case {case:?}: the secret key must be withheld and the access key recorded, got \
         {record}"
    );
}

/// RULE: event history is the record of the calls an account's APIs actually SERVED, so an
/// operation this emulator answers as not implemented leaves no record at all.
///
/// The probe is whichever operation of this service still carries the scaffold header; when
/// `ListAgents` is implemented, swap it for another stub rather than deleting the case — the
/// rule is about the 501, not about that operation.
#[tokio::test]
async fn an_operation_this_emulator_does_not_serve_is_recorded_nowhere() {
    let case = "an operation answered as not implemented";
    let (router, engine) = service();
    let before = recorded(&engine).len();
    let answered = call(&router, "ListAgents", json!({})).await;
    assert_eq!(
        answered.status, 501,
        "case {case:?}: expected the scaffold's 501, got {} with {}",
        answered.status, answered.body
    );
    assert_eq!(
        recorded(&engine).len(),
        before,
        "case {case:?}: a call nothing served must add no record to event history"
    );
}
