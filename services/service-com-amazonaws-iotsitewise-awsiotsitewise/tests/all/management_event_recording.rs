// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for IoT SiteWise, and which the account's CloudTrail republishes onto
//! the default event bus as `AWS API Call via CloudTrail`.
//!
//! RULE: every control-plane call an account's API serves is a management event of that
//! service's own event source — `iotsitewise.amazonaws.com` here — recorded in the account's
//! event history whether or not a trail exists, a call the service served and a call its
//! handler refused alike, each carrying the operation's modelled name, the Region the call was
//! signed for, the account it was served for, the operation's own `readOnly`, the parameters it
//! was dispatched with, what a mutating call answered, and, for a refusal, the error code the
//! caller was answered with. That record is the `detail` of the event the fan-out publishes
//! under `source` `aws.iotsitewise`, so what a rule written over this service's control plane
//! receives is exactly what a lookup reports.
//!
//! The rows span what the rule generalises over: which operation was called (a create, a read
//! of one resource, a listing that names no resource at all, and a write that carries its
//! resource in the query string), the two outcomes a call can have, and the two kinds of call —
//! one that only REPORTS what the account holds and one that CHANGES it.
//!
//! Every call goes over the wire through the production dispatch path exactly as a client's
//! would, and the records are read back out of the SHARED log in the engine the service was
//! mounted on: the one store CloudTrail's `LookupEvents` reports and the one the fan-out is
//! built from.

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use crate::asset_lifecycle::{call, error_code, router_with_engine, REGION};

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test.
const EVENT_SOURCE: &str = "iotsitewise.amazonaws.com";

/// The account every resource of this emulator belongs to, as a record's `recipientAccountId`
/// carries it.
const ACCOUNT: &str = "000000000000";

/// Every record the shared log holds, oldest first.
fn recorded(engine: &Arc<engine::InMemoryEngine>) -> Vec<ManagementEvent> {
    let log = engine.state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// One call under test and what its record must carry.
struct Row {
    case: &'static str,
    /// The operation the call resolves, which is the record's `eventName`.
    operation: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The fault shape the caller was answered with, for a refused call; `None` for a call the
    /// service served, whose record carries no `errorCode` at all.
    refused_as: Option<&'static str>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs its `responseElements` must hold; empty for a call whose
    /// record carries none — a read, a refusal, and a mutation whose output declares no member.
    response: Vec<(&'static str, Value)>,
    /// Pointers its `responseElements` must hold SOME value at, for the members whose value is
    /// minted per call (an id, an ARN) and is therefore not a literal of one run.
    response_minted: Vec<&'static str>,
}

/// Drive one row, assert the caller's own answer, and hand back the record the call appended to
/// the account's log.
async fn served(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
) -> Value {
    let before = recorded(engine).len();
    let (status, answered) = call(router, row.method, &row.path, row.body.clone()).await;
    assert_eq!(
        status, row.status,
        "case {:?}: expected HTTP {}, got {status} with {answered}",
        row.case, row.status
    );
    if let Some(expected) = row.refused_as {
        assert_eq!(
            error_code(&answered),
            expected,
            "case {:?}: expected the caller to be answered {expected}, got {answered}",
            row.case
        );
    }
    let after = recorded(engine);
    let appended = after.len() - before;
    assert_eq!(
        appended, 1,
        "case {:?}: expected the served call to append exactly one management event, got \
         {appended} new record(s)",
        row.case
    );
    after
        .last()
        .expect("the log holds the record just appended")
        .to_cloudtrail_event_json()
}

/// Hold one record to everything the rule says it carries.
fn assert_recorded(row: &Row, record: &Value) {
    let case = row.case;
    for (member, expected) in [
        ("eventSource", json!(EVENT_SOURCE)),
        ("eventName", json!(row.operation)),
        ("awsRegion", json!(REGION)),
        ("recipientAccountId", json!(ACCOUNT)),
        ("readOnly", json!(row.read_only)),
        ("eventCategory", json!("Management")),
        ("eventType", json!("AwsApiCall")),
        ("managementEvent", json!(true)),
    ] {
        assert_eq!(
            record[member], expected,
            "case {case:?}: expected {member} {expected}, got {record}"
        );
    }
    assert!(
        record["eventID"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected a non-empty eventID, got {record}"
    );
    assert!(
        record["eventTime"]
            .as_str()
            .is_some_and(|at| at.ends_with('Z')),
        "case {case:?}: expected a Z-suffixed eventTime, got {record}"
    );
    // A dotted `eventVersion`, which is the form CloudTrail stamps on every record.
    assert!(
        record["eventVersion"]
            .as_str()
            .is_some_and(|version| version.split('.').count() == 2
                && version
                    .split('.')
                    .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))),
        "case {case:?}: expected a dotted eventVersion, got {record}"
    );
    assert!(
        record["sourceIPAddress"]
            .as_str()
            .is_some_and(|address| !address.is_empty()),
        "case {case:?}: expected a non-empty sourceIPAddress, got {record}"
    );
    assert_eq!(
        record["userIdentity"]["accountId"],
        json!(ACCOUNT),
        "case {case:?}: expected the caller's own account in userIdentity, got {record}"
    );
    match row.refused_as {
        Some(expected) => assert_eq!(
            record["errorCode"],
            json!(expected),
            "case {case:?}: expected the record to carry the class the caller was answered \
             with ({expected:?}), got {record}"
        ),
        None => {
            let code = record.get("errorCode").unwrap_or(&Value::Null);
            assert!(
                code.is_null(),
                "case {case:?}: expected no errorCode on a served call, got {record}"
            );
        }
    }
    for (pointer, expected) in &row.parameters {
        let found = record["requestParameters"].pointer(pointer);
        assert_eq!(
            found,
            Some(expected),
            "case {case:?}: expected requestParameters{pointer} {expected}, got {record}"
        );
    }
    if row.response.is_empty() && row.response_minted.is_empty() {
        let answered = record.get("responseElements").unwrap_or(&Value::Null);
        assert!(
            answered.is_null(),
            "case {case:?}: expected no responseElements, got {record}"
        );
    }
    for (pointer, expected) in &row.response {
        let found = record["responseElements"].pointer(pointer);
        assert_eq!(
            found,
            Some(expected),
            "case {case:?}: expected responseElements{pointer} {expected}, got {record}"
        );
    }
    for pointer in &row.response_minted {
        let found = record["responseElements"].pointer(pointer);
        assert!(
            found.is_some_and(|value| value.as_str().is_some_and(|text| !text.is_empty())),
            "case {case:?}: expected responseElements{pointer} to carry a minted value, got \
             {record}"
        );
    }
}

/// RULE: every control-plane call this service serves — served and refused alike — is a
/// management event of `iotsitewise.amazonaws.com` in the account's event history, carrying the
/// operation's name, the Region and the account the call was served for, the operation's own
/// `readOnly`, the parameters it was dispatched with, what a mutating call answered and, for a
/// refusal, the class the caller was answered with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let (router, engine) = router_with_engine();

    // The asset model the reads and the tag write below address, created through the API.
    let (status, created) = call(
        &router,
        "POST",
        "/asset-models",
        Some(json!({ "assetModelName": "audited-read-target" })),
    )
    .await;
    assert_eq!(status, 202, "setup: the create must be served, got {created}");
    let model_id = created["assetModelId"]
        .as_str()
        .expect("a created asset model carries its id")
        .to_string();
    let model_arn = created["assetModelArn"]
        .as_str()
        .expect("a created asset model carries its ARN")
        .to_string();

    let rows = vec![
        Row {
            case: "a create the service served",
            operation: "CreateAssetModel",
            method: "POST",
            path: "/asset-models".to_string(),
            body: Some(json!({
                "assetModelName": "audited-create",
                "assetModelDescription": "the model an audited create minted",
            })),
            status: 202,
            read_only: false,
            refused_as: None,
            parameters: vec![
                ("/assetModelName", json!("audited-create")),
                (
                    "/assetModelDescription",
                    json!("the model an audited create minted"),
                ),
            ],
            // What the create ANSWERED: a freshly minted model is CREATING, which is the one
            // member of the answer that is not minted per call.
            response: vec![("/assetModelStatus/state", json!("CREATING"))],
            response_minted: vec!["/assetModelId", "/assetModelArn"],
        },
        Row {
            case: "a create the handler refused on a name the account already holds",
            operation: "CreateAssetModel",
            method: "POST",
            path: "/asset-models".to_string(),
            body: Some(json!({ "assetModelName": "audited-read-target" })),
            status: 409,
            read_only: false,
            refused_as: Some("ResourceAlreadyExistsException"),
            parameters: vec![("/assetModelName", json!("audited-read-target"))],
            response: Vec::new(),
            response_minted: Vec::new(),
        },
        Row {
            case: "a read of one resource the account holds",
            operation: "DescribeAssetModel",
            method: "GET",
            path: format!("/asset-models/{model_id}"),
            body: None,
            status: 200,
            read_only: true,
            refused_as: None,
            parameters: vec![("/assetModelId", json!(&model_id))],
            response: Vec::new(),
            response_minted: Vec::new(),
        },
        Row {
            case: "a read of a model nothing resolves, which the handler refused",
            operation: "DescribeAssetModel",
            method: "GET",
            path: "/asset-models/11111111-2222-3333-4444-555555555555".to_string(),
            body: None,
            status: 404,
            read_only: true,
            refused_as: Some("ResourceNotFoundException"),
            parameters: vec![(
                "/assetModelId",
                json!("11111111-2222-3333-4444-555555555555"),
            )],
            response: Vec::new(),
            response_minted: Vec::new(),
        },
        Row {
            case: "a listing that names no resource at all",
            operation: "ListAssetModels",
            method: "GET",
            path: "/asset-models".to_string(),
            body: None,
            status: 200,
            read_only: true,
            refused_as: None,
            parameters: Vec::new(),
            response: Vec::new(),
            response_minted: Vec::new(),
        },
        Row {
            case: "a write whose resource travels in the query string",
            operation: "TagResource",
            method: "POST",
            path: format!("/tags?resourceArn={model_arn}"),
            body: Some(json!({ "tags": { "owner": "audit-suite" } })),
            status: 200,
            read_only: false,
            refused_as: None,
            parameters: vec![
                ("/resourceArn", json!(&model_arn)),
                ("/tags/owner", json!("audit-suite")),
            ],
            response: Vec::new(),
            response_minted: Vec::new(),
        },
    ];

    for row in &rows {
        let record = served(&router, &engine, row).await;
        assert_recorded(row, &record);
    }
}

/// RULE: the event the fan-out publishes for a recorded call names the serving service as
/// EventBridge names it — the record's own `eventSource` with its `.amazonaws.com` suffix
/// replaced by the `aws.` prefix — so a rule written for `aws.iotsitewise` is the rule an IoT
/// SiteWise management event reaches.
#[test]
fn the_published_source_is_this_services_event_source_as_eventbridge_names_it() {
    let published = service_common::api_call_events::event_source_of(
        service_com_amazonaws_iotsitewise_awsiotsitewise::service::management_events::EVENT_SOURCE,
    );
    assert_eq!(
        published, "aws.iotsitewise",
        "expected the fan-out of an IoT SiteWise call to be published under aws.iotsitewise, \
         got {published:?}"
    );
}
