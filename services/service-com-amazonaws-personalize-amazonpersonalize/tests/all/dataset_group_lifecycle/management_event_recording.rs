// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for Amazon Personalize, and which the account's CloudTrail
//! republishes onto the default event bus as `AWS API Call via CloudTrail`.
//!
//! RULE: every control-plane call an account's API serves is a management event of that
//! service's own event source — `personalize.amazonaws.com` here — recorded in the account's
//! event history whether or not a trail exists, a call the service served and a call its
//! handler refused alike, each carrying the operation's modelled name, the Region the call was
//! signed for, the account it was served for, the operation's own `readOnly`, the parameters
//! it was dispatched with under CloudTrail's lower-first-letter spelling of the model (with
//! the values the model marks sensitive replaced by CloudTrail's redaction literal), what a
//! mutating call answered, and, for a refusal, the error code the caller was answered with.
//! That record is the `detail` of the event the fan-out publishes, so what a rule written over
//! this service's control plane receives is exactly what a lookup reports; the channel the
//! events travel is driven end to end by
//! `core/router/tests/all/cloudtrail_personalize_api_call_events.rs`.
//!
//! The rows span what the rule generalises over: which operation was called (two creates of
//! different resources, a read of one resource, a listing that names no resource at all, a
//! write carrying values the records withhold, and a write whose answer declares no member),
//! the two outcomes a call can have, and the two kinds of call — one that only REPORTS what the
//! account holds and one that CHANGES it.
//!
//! Every call goes over the wire through the production dispatch path exactly as a client's
//! would, and the records are read back out of the SHARED log in the engine the service was
//! mounted on: the one store CloudTrail's `LookupEvents` reports and the one the fan-out is
//! built from.
//!
//! A child module of this suite rather than a suite of its own because this crate declares each
//! suite by hand in `tests/all.rs`, a file a fix may not edit; the `#[path]` on the declaration
//! is what points it into this suite's own directory.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::ManagementEvent;
use smithy_server_runtime::MultiServiceRouter;

use crate::dataset_group_lifecycle::{avro_schema, EXPRESSION};

/// The Region every call of this suite is signed for, which is the Region its record belongs
/// to.
const REGION: &str = "eu-west-2";

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test so a wrong constant in the implementation cannot make
/// this suite pass.
const EVENT_SOURCE: &str = "personalize.amazonaws.com";

/// The account every resource of this emulator belongs to, as a record's `recipientAccountId`
/// carries it.
const ACCOUNT: &str = "000000000000";

/// The literal CloudTrail stores in place of a value its records withhold, spelled here rather
/// than imported for the same reason.
const HIDDEN: &str = "HIDDEN_DUE_TO_SECURITY_REASONS";

/// One emulator with one shared engine, serving the Amazon Personalize control plane over the
/// production dispatch path, with the engine kept so the records the calls append can be read
/// back.
struct Audited {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Audited {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_personalize_amazonpersonalize::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router, engine }
    }

    /// One awsJson1_1 call over the wire, as its status, the fault shape a client branches on
    /// and the parsed body.
    async fn call(&self, operation: &str, body: Value) -> (u16, String, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("personalize.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                     /personalize/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        // The awsJson families name the fault shape in the body's `__type`, which a client may
        // read as a bare shape name or prefixed by its namespace.
        let class = parsed
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string();
        (status, class, parsed)
    }

    /// Every record the shared log holds, oldest first.
    ///
    /// Read through the SHARED accessor the recorder writes through
    /// ([`service_common::on_behalf_of_calls::management_event_log`]), so this suite cannot pass
    /// against a store the fan-out does not read.
    fn recorded(&self) -> Vec<ManagementEvent> {
        let log = ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
            .expect("the shared engine carries the account's management-event log");
        let guard = log.lock();
        guard.iter().cloned().collect()
    }
}

/// One call under test and what its record must carry.
struct Row {
    case: &'static str,
    /// The operation the call resolves, which is the record's `eventName`.
    operation: &'static str,
    body: Value,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// Whether the record must carry an `errorCode`, which is the class the caller was
    /// answered with.
    refused: bool,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs its `responseElements` must hold; empty for a call whose record
    /// carries none — a read, a call that was refused, and a mutation whose output declares no
    /// member at all.
    response: Vec<(&'static str, Value)>,
}

/// Drive one row, assert the caller's own answer, and hand back the record the call appended to
/// the account's log together with the class the caller was answered with.
async fn served(audited: &Audited, row: &Row) -> (Value, String) {
    let before = audited.recorded().len();
    let (status, class, answered) = audited.call(row.operation, row.body.clone()).await;
    assert_eq!(
        status, row.status,
        "case {:?}: expected HTTP {}, got {status} with {answered}",
        row.case, row.status
    );
    let after = audited.recorded();
    let appended = after.len() - before;
    assert_eq!(
        appended, 1,
        "case {:?}: expected the served call to append exactly one management event, got \
         {appended} new record(s)",
        row.case
    );
    let record = after
        .last()
        .expect("the log holds the record just appended")
        .to_cloudtrail_event_json();
    (record, class)
}

/// Hold one record to everything the rule says it carries.
fn assert_recorded(row: &Row, record: &Value, answered_class: &str) {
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
    assert!(
        record["sourceIPAddress"]
            .as_str()
            .is_some_and(|address| !address.is_empty()),
        "case {case:?}: expected a non-empty sourceIPAddress, got {record}"
    );
    assert_eq!(
        record["userIdentity"]["accountId"],
        json!(ACCOUNT),
        "case {case:?}: expected userIdentity.accountId {ACCOUNT:?}, got {record}"
    );
    // A `<digits>.<digits>` `eventVersion`, which is the form CloudTrail stamps on every
    // record.
    assert!(
        record["eventVersion"]
            .as_str()
            .is_some_and(|version| version.split('.').count() == 2
                && version
                    .split('.')
                    .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))),
        "case {case:?}: expected a dotted eventVersion, got {record}"
    );
    if row.refused {
        assert_eq!(
            record["errorCode"],
            json!(answered_class),
            "case {case:?}: expected the record to carry the class the caller was answered \
             with ({answered_class:?}), got {record}"
        );
    } else {
        let code = record.get("errorCode").unwrap_or(&Value::Null);
        assert!(
            code.is_null(),
            "case {case:?}: expected no errorCode on a served call, got {record}"
        );
    }
    for (pointer, expected) in &row.parameters {
        let found = record["requestParameters"].pointer(pointer);
        assert_eq!(
            found,
            Some(expected),
            "case {case:?}: expected requestParameters{pointer} {expected}, got {record}"
        );
    }
    if row.response.is_empty() {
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
}

/// RULE: every control-plane call this service serves — served and refused alike — is a
/// management event of `personalize.amazonaws.com` in the account's event history, carrying the
/// operation's name, the Region and the account the call was served for, the operation's own
/// `readOnly`, the parameters it was dispatched with (sensitive values withheld), what a
/// mutating call answered and, for a refusal, the class the caller was answered with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let audited = Audited::new();
    let document = avro_schema("Interactions");

    // The schema the reads and the writes below address, created through the API.
    let (status, _, created) = audited
        .call(
            "CreateSchema",
            json!({ "name": "audited-read-target", "schema": document }),
        )
        .await;
    assert_eq!(status, 200, "setup: the create must be served, got {created}");
    let schema_arn = created["schemaArn"]
        .as_str()
        .expect("a created schema carries its ARN")
        .to_string();
    let created_arn = format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/audited-create");
    let group_arn =
        format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/audited-create-group");
    let absent_arn = format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/nothing-holds-this");

    let rows = vec![
        Row {
            case: "a create the service served",
            operation: "CreateSchema",
            body: json!({ "name": "audited-create", "schema": document }),
            status: 200,
            read_only: false,
            refused: false,
            parameters: vec![
                ("/name", json!("audited-create")),
                ("/schema", json!(&document)),
            ],
            response: vec![("/schemaArn", json!(&created_arn))],
        },
        Row {
            case: "a create of another kind of resource of the same service",
            operation: "CreateDatasetGroup",
            body: json!({ "name": "audited-create-group" }),
            status: 200,
            read_only: false,
            refused: false,
            parameters: vec![("/name", json!("audited-create-group"))],
            response: vec![("/datasetGroupArn", json!(&group_arn))],
        },
        Row {
            case: "a create the handler refused because the name is taken",
            operation: "CreateSchema",
            body: json!({ "name": "audited-create", "schema": document }),
            status: 400,
            read_only: false,
            refused: true,
            parameters: vec![("/name", json!("audited-create"))],
            response: Vec::new(),
        },
        Row {
            case: "a read of one resource the account holds",
            operation: "DescribeSchema",
            body: json!({ "schemaArn": schema_arn }),
            status: 200,
            read_only: true,
            refused: false,
            parameters: vec![("/schemaArn", json!(&schema_arn))],
            response: Vec::new(),
        },
        Row {
            case: "a read of a resource nothing resolves, which the handler refused",
            operation: "DescribeSchema",
            body: json!({ "schemaArn": absent_arn }),
            status: 400,
            read_only: true,
            refused: true,
            parameters: vec![("/schemaArn", json!(&absent_arn))],
            response: Vec::new(),
        },
        Row {
            case: "a listing that names no resource at all",
            operation: "ListSchemas",
            body: json!({}),
            status: 200,
            read_only: true,
            refused: false,
            parameters: Vec::new(),
            response: Vec::new(),
        },
        Row {
            case: "a write carrying tag text, whose values the record withholds",
            operation: "TagResource",
            body: json!({
                "resourceArn": schema_arn,
                "tags": [{ "tagKey": "owner", "tagValue": "audit-suite" }],
            }),
            status: 200,
            read_only: false,
            refused: false,
            parameters: vec![
                ("/resourceArn", json!(&schema_arn)),
                // The tag the request carried is never stored: the record shows the members
                // were carried and holds CloudTrail's literal in place of their values.
                ("/tags/0/tagKey", json!(HIDDEN)),
                ("/tags/0/tagValue", json!(HIDDEN)),
            ],
            response: Vec::new(),
        },
        Row {
            case: "a write carrying a filter expression, whose value the record withholds",
            operation: "CreateFilter",
            body: json!({
                "name": "audited-filter",
                "datasetGroupArn": group_arn,
                "filterExpression": EXPRESSION,
            }),
            // The group this names holds no records yet, so the handler refuses the create —
            // which is what makes this row a refusal whose parameters are still recorded.
            status: 400,
            read_only: false,
            refused: true,
            parameters: vec![
                ("/name", json!("audited-filter")),
                ("/datasetGroupArn", json!(&group_arn)),
                // The expression the request carried is never stored: the record shows the
                // member was carried and holds CloudTrail's literal in place of its value.
                ("/filterExpression", json!(HIDDEN)),
            ],
            response: Vec::new(),
        },
        Row {
            case: "a write naming tag keys on their own, which the record withholds whole",
            operation: "UntagResource",
            body: json!({ "resourceArn": schema_arn, "tagKeys": ["owner"] }),
            status: 200,
            read_only: false,
            refused: false,
            parameters: vec![
                ("/resourceArn", json!(&schema_arn)),
                // The keys ride a LIST of their own here rather than a `Tag`, and the record
                // withholds that member whole: the literal stands where the list would be.
                ("/tagKeys", json!(HIDDEN)),
            ],
            response: Vec::new(),
        },
        Row {
            case: "a write whose own answer declares no member",
            operation: "DeleteSchema",
            body: json!({ "schemaArn": created_arn }),
            status: 200,
            read_only: false,
            refused: false,
            parameters: vec![("/schemaArn", json!(&created_arn))],
            response: Vec::new(),
        },
    ];

    for row in &rows {
        let (record, answered_class) = served(&audited, row).await;
        assert_recorded(row, &record, &answered_class);
    }
}

/// RULE: the event the fan-out publishes for a recorded call names the serving service as
/// EventBridge names it — the record's own `eventSource` with its `.amazonaws.com` suffix
/// replaced by the `aws.` prefix — so a rule written for `aws.personalize` is the rule an
/// Amazon Personalize management event reaches.
#[test]
fn the_published_source_is_this_services_event_source_as_eventbridge_names_it() {
    let published = service_common::api_call_events::event_source_of(
        service_com_amazonaws_personalize_amazonpersonalize::service::management_events::EVENT_SOURCE,
    );
    assert_eq!(
        published, "aws.personalize",
        "expected the fan-out of an Amazon Personalize call to be published under \
         aws.personalize, got {published:?}"
    );
}
