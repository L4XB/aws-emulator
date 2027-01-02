// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for MSK Connect, and which the account's CloudTrail republishes onto
//! the default event bus as `AWS API Call via CloudTrail`.
//!
//! RULE: every control-plane call an account's API serves is a management event of that
//! service's own event source — `kafkaconnect.amazonaws.com` here — recorded in the account's
//! event history whether or not a trail exists, a call the service served and a call its handler
//! refused alike, each carrying the operation's modelled name, the Region the call was signed
//! for, the account it was served for, the operation's own `readOnly`, the parameters it was
//! dispatched with under CloudTrail's lower-first-letter spelling of the model (with every
//! member this model declares `@sensitive` replaced by the mask this API writes), what a
//! mutating call answered, and, for a refusal, the error the caller was answered with. That
//! record is the `detail` of the event the fan-out publishes, so what a rule written over this
//! service's control plane receives is exactly what a lookup reports.
//!
//! The rows span what the rule generalises over: which operation was called (a create, a read of
//! one resource, a listing that names no resource at all, a write whose answer declares no
//! member, and a create carrying a `@sensitive` member of the other of the two shapes that
//! declare one), the two outcomes a call can have, and the two kinds of call — one that only
//! REPORTS what the account holds and one that CHANGES it.
//!
//! Every call goes over the wire through the production dispatch path exactly as a client's
//! would, and the records are read back out of the SHARED log in the engine the service was
//! mounted on: the one store CloudTrail's `LookupEvents` reports and the one the fan-out is
//! built from.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_kafkaconnect_kafkaconnect::EmulatedService;

/// A SigV4 credential scope naming this service and the Region every call of this suite is
/// signed for, which is the Region its record belongs to. No authenticator is registered, so
/// the signature is never checked.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-2/kafkaconnect/aws4_request, \
     SignedHeaders=host, Signature=0000";

/// The Region in [`AUTHORIZATION`].
const REGION: &str = "eu-west-2";

/// The account every resource of this emulator belongs to, as a record's `recipientAccountId`
/// carries it.
const ACCOUNT: &str = "000000000000";

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test.
const EVENT_SOURCE: &str = "kafkaconnect.amazonaws.com";

/// The literal this API's records carry in place of a value they withhold, spelled out here
/// rather than imported so a wrong constant in the implementation cannot make this suite pass.
const MASK: &str = "***";

/// One emulator with one shared engine, serving `kafkaconnect` over the production dispatch
/// path, with the engine kept so the records the calls append can be read back.
struct Audited {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Audited {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// One call over the wire, as its status and its parsed body.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body
            .map(|body| bytes::Bytes::from(body.to_string()))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://kafkaconnect.{REGION}.amazonaws.com{path}"))
            .header("authorization", AUTHORIZATION)
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Every record the shared log holds, oldest first.
    fn recorded(&self) -> Vec<ManagementEvent> {
        let log = self.engine.state::<ManagementEventLog>();
        let guard = log.lock();
        guard.iter().cloned().collect()
    }
}

/// The single path segment an `@httpLabel` ARN occupies, percent-encoded the way an AWS SDK
/// encodes a label.
fn label(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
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
    /// The fault shape the caller was answered with, which is the record's `errorCode`; `None`
    /// for a call the service served.
    refused_as: Option<&'static str>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// Pointers its `responseElements` must hold a value at; empty for a call whose record
    /// carries none — a read, a call that was refused, and a mutation whose output declares no
    /// member at all.
    response: Vec<&'static str>,
}

/// Drive one row, assert the caller's own answer, and hand back the record the call appended to
/// the account's log.
async fn served(audited: &Audited, row: &Row) -> Value {
    let before = audited.recorded().len();
    let (status, answered) = audited.call(row.method, &row.path, row.body.clone()).await;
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
    assert_eq!(
        record["userIdentity"]["accountId"],
        json!(ACCOUNT),
        "case {case:?}: expected the record to name the calling account, got {record}"
    );
    assert!(
        record["sourceIPAddress"]
            .as_str()
            .is_some_and(|address| !address.is_empty()),
        "case {case:?}: expected a non-empty sourceIPAddress, got {record}"
    );
    match row.refused_as {
        Some(expected) => {
            assert_eq!(
                record["errorCode"],
                json!(expected),
                "case {case:?}: expected the record to carry the fault the caller was answered \
                 with ({expected:?}), got {record}"
            );
            assert!(
                record["errorMessage"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
                "case {case:?}: expected the refusal's own sentence, got {record}"
            );
        }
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
    if row.response.is_empty() {
        let answered = record.get("responseElements").unwrap_or(&Value::Null);
        assert!(
            answered.is_null(),
            "case {case:?}: expected no responseElements, got {record}"
        );
    }
    for pointer in &row.response {
        let found = record["responseElements"].pointer(pointer);
        assert!(
            found.is_some_and(|value| !value.is_null()),
            "case {case:?}: expected responseElements{pointer} to carry a value, got {record}"
        );
    }
}

/// Base64 of a two-line `connect-distributed.properties` body, which is what
/// `propertiesFileContent` documents itself as carrying.
const PROPERTIES: &str = "a2V5LmNvbnZlcnRlcj1vcmcuYXBhY2hlLmthZmthLmNvbm5lY3Quc3RvcmFnZS5TdHJpbmdDb252ZXJ0ZXIKdmFsdWUuY29udmVydGVyPW9yZy5hcGFjaGUua2Fma2EuY29ubmVjdC5zdG9yYWdlLlN0cmluZ0NvbnZlcnRlcgo=";

/// RULE: every control-plane call this service serves — served and refused alike — is a
/// management event of `kafkaconnect.amazonaws.com` in the account's event history, carrying the
/// operation's name, the Region and the account the call was served for, the operation's own
/// `readOnly`, the parameters it was dispatched with (every `@sensitive` member masked), what a
/// mutating call answered and, for a refusal, the fault the caller was answered with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let audited = Audited::new();

    // The configuration the reads and the tagging write below address, created through the API.
    let (status, created) = audited
        .call(
            "POST",
            "/v1/worker-configurations",
            Some(json!({
                "name": "audited-read-target",
                "propertiesFileContent": PROPERTIES,
            })),
        )
        .await;
    assert_eq!(status, 200, "setup: the create must be served, got {created}");
    let stored_arn = created["workerConfigurationArn"]
        .as_str()
        .expect("a created worker configuration carries its ARN")
        .to_string();

    // A kafkaconnect custom-plugin ARN of this Region that the account does not hold: a
    // `CreateConnector` naming it is dispatched and then refused, which is what makes it a row
    // whose record carries the parameters the refused call was dispatched with.
    let absent_plugin = format!(
        "arn:aws:kafkaconnect:{REGION}:{ACCOUNT}:custom-plugin/ghost/\
         00000000-0000-4000-8000-000000000000"
    );

    let rows = vec![
        Row {
            case: "a create the service served",
            operation: "CreateWorkerConfiguration",
            method: "POST",
            path: "/v1/worker-configurations".to_string(),
            body: Some(json!({
                "name": "audited-create",
                "description": "the audited create",
                "propertiesFileContent": PROPERTIES,
            })),
            status: 200,
            read_only: false,
            refused_as: None,
            parameters: vec![
                ("/name", json!("audited-create")),
                ("/description", json!("the audited create")),
                // The properties file the request carried is never stored: the record shows
                // the member was carried and holds this API's mask in place of its value.
                ("/propertiesFileContent", json!(MASK)),
            ],
            response: vec![
                "/name",
                "/workerConfigurationArn",
                "/workerConfigurationState",
                "/latestRevision/revision",
            ],
        },
        Row {
            case: "a create the handler refused on a name the account already holds",
            operation: "CreateWorkerConfiguration",
            method: "POST",
            path: "/v1/worker-configurations".to_string(),
            body: Some(json!({
                "name": "audited-read-target",
                "propertiesFileContent": PROPERTIES,
            })),
            status: 409,
            read_only: false,
            refused_as: Some("ConflictException"),
            parameters: vec![
                ("/name", json!("audited-read-target")),
                ("/propertiesFileContent", json!(MASK)),
            ],
            response: Vec::new(),
        },
        Row {
            case: "a read of one resource the account holds",
            operation: "DescribeWorkerConfiguration",
            method: "GET",
            path: format!("/v1/worker-configurations/{}", label(&stored_arn)),
            body: None,
            status: 200,
            read_only: true,
            refused_as: None,
            parameters: vec![("/workerConfigurationArn", json!(&stored_arn))],
            response: Vec::new(),
        },
        Row {
            case: "a read of a resource nothing resolves, which the handler refused",
            operation: "DescribeWorkerConfiguration",
            method: "GET",
            path: format!(
                "/v1/worker-configurations/{}",
                label(&format!(
                    "arn:aws:kafkaconnect:{REGION}:{ACCOUNT}:worker-configuration/ghost/\
                     00000000-0000-4000-8000-000000000000"
                ))
            ),
            body: None,
            status: 404,
            read_only: true,
            refused_as: Some("NotFoundException"),
            parameters: Vec::new(),
            response: Vec::new(),
        },
        Row {
            case: "a listing that names no resource at all",
            operation: "ListWorkerConfigurations",
            method: "GET",
            path: "/v1/worker-configurations".to_string(),
            body: None,
            status: 200,
            read_only: true,
            refused_as: None,
            parameters: Vec::new(),
            response: Vec::new(),
        },
        Row {
            case: "a create carrying a connector's own Kafka Connect settings",
            operation: "CreateConnector",
            method: "POST",
            path: "/v1/connectors".to_string(),
            body: Some(json!({
                "connectorName": "audited-connector",
                "capacity": { "provisionedCapacity": { "mcuCount": 1, "workerCount": 2 } },
                "connectorConfiguration": {
                    "connector.class": "io.confluent.connect.s3.S3SinkConnector",
                    "tasks.max": "2",
                },
                "kafkaCluster": { "apacheKafkaCluster": {
                    "bootstrapServers": format!("b-1.audited.kafka.{REGION}.amazonaws.com:9092"),
                    "vpc": { "subnets": ["subnet-0a1b2c3d", "subnet-4e5f6a7b"] },
                }},
                "kafkaClusterClientAuthentication": { "authenticationType": "NONE" },
                "kafkaClusterEncryptionInTransit": { "encryptionType": "TLS" },
                "kafkaConnectVersion": "2.7.1",
                "plugins": [{ "customPlugin": { "customPluginArn": absent_plugin, "revision": 1 } }],
                "serviceExecutionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/audited-role"),
            })),
            status: 404,
            read_only: false,
            refused_as: Some("NotFoundException"),
            parameters: vec![
                ("/connectorName", json!("audited-connector")),
                // The other shape this model declares `@sensitive`, withheld by the same rule.
                ("/connectorConfiguration", json!(MASK)),
            ],
            response: Vec::new(),
        },
        Row {
            case: "a write whose own answer declares no member",
            operation: "TagResource",
            method: "POST",
            path: format!("/v1/tags/{}", label(&stored_arn)),
            body: Some(json!({ "tags": { "owner": "audit-suite" } })),
            // This service answers its void tag writes 204 No Content, which
            // `tests/all/tag_rules.rs` owns; what this row is about is the record such a call
            // appends, whatever status it is answered at.
            status: 204,
            read_only: false,
            refused_as: None,
            parameters: vec![("/tags/owner", json!("audit-suite"))],
            response: Vec::new(),
        },
    ];

    for row in &rows {
        let record = served(&audited, row).await;
        assert_recorded(row, &record);
    }
}

/// RULE: the event the fan-out publishes for a recorded call names the serving service as
/// EventBridge names it — the record's own `eventSource` with its `.amazonaws.com` suffix
/// replaced by the `aws.` prefix — so a rule written for `aws.kafkaconnect` is the rule an MSK
/// Connect management event reaches.
#[test]
fn the_published_source_is_this_services_event_source_as_eventbridge_names_it() {
    let published = service_common::api_call_events::event_source_of(
        service_com_amazonaws_kafkaconnect_kafkaconnect::service::management_events::EVENT_SOURCE,
    );
    assert_eq!(
        published, "aws.kafkaconnect",
        "expected the fan-out of an MSK Connect call to be published under aws.kafkaconnect, got \
         {published:?}"
    );
}
