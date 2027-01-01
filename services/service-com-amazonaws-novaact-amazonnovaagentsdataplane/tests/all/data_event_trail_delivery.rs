// SPDX-License-Identifier: CC0-1.0

//! Where a DATA event of this service is delivered: the bucket of a trail whose selectors
//! admit it, driven over the real wire with Amazon S3 mounted beside this service.
//!
//! THE RULE UNDER TEST: a call on the contents of one workflow run is a CloudTrail data
//! event, whose only sink is the bucket of each trail of the account whose advanced event
//! selectors admit it — which such a selector states by naming the `Data` category and the
//! TYPE of the resource the call acted on. So a trail logging this service's resource type
//! receives one log file per such call, carrying the record of that call under the id its
//! caller was answered with, and a trail logging another resource type receives nothing; the
//! account's event history holds no record of the call either way.
//!
//! The rows span what the rule generalises over: each data-plane operation of this service,
//! and a control-plane call of the same run as the control.
//!
//! The bucket is created through S3's own front door and the delivered object is read back
//! through it, so what the assertions see is what a consumer of the trail sees.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::service::data_events::{
    WORKFLOW_DEFINITION_RESOURCE_TYPE, WORKFLOW_RUN_RESOURCE_TYPE,
};
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::service::management_events::EVENT_SOURCE;
use service_com_amazonaws_novaact_amazonnovaagentsdataplane::EmulatedService;
use service_common::data_events::{
    DataEventFieldSelector, DataEventSelector, EVENT_CATEGORY_FIELD, RESOURCES_ARN_FIELD,
    RESOURCES_TYPE_FIELD,
};
use service_common::management_events::{
    DeliveringTrail, ManagementEventClass, ManagementEventLog, EVENT_CATEGORY_DATA,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the Region the trail is homed in.
const REGION: &str = "us-east-1";

/// The definition the run every case acts on belongs to.
const DEFINITION: &str = "trail-delivery";

/// The bucket the trail that logs this service's data events delivers into.
const LOGGING_BUCKET: &str = "nova-act-trail-logs";

/// The bucket of a trail that logs the data events of ANOTHER resource type, which admits
/// none of this service's.
const OTHER_BUCKET: &str = "other-trail-logs";

/// The resource type that other trail selects: one of another service's, so nothing this
/// suite does produces a data event it admits.
const OTHER_RESOURCE_TYPE: &str = "AWS::DynamoDB::Table";

/// How long a case waits for a delivery before calling it a failure. Far longer than any write
/// this emulator makes, so a loaded host cannot fail it.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// This service and Amazon S3 on one shared engine, reached through the production router.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not what these cases are about; the credential scope below is still
        // read for the routing key and the ARN region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// One request to this service's front door, answering its status, the id the caller was
    /// answered under and its parsed body.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String, Value) {
        let payload = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serializable body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20240101/{REGION}/nova-act/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let request_id = response
            .headers()
            .get("x-amzn-requestid")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, request_id, parsed)
    }

    /// One request to Amazon S3's own front door, path-addressed.
    async fn s3(&self, method: &str, path: &str) -> (u16, String) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("/{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20240101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::new())
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// `CreateBucket` through Amazon S3 itself.
    async fn create_bucket(&self, bucket: &str) {
        let (status, body) = self.s3("PUT", bucket).await;
        assert_eq!(
            status, 200,
            "bucket {bucket}: expected CreateBucket to answer 200, got {status} {body}"
        );
    }

    /// Every key `ListObjectsV2` reports for `bucket`, as a consumer of the trail reads them.
    async fn keys(&self, bucket: &str) -> Vec<String> {
        let (status, body) = self.s3("GET", &format!("{bucket}?list-type=2")).await;
        assert_eq!(
            status, 200,
            "bucket {bucket}: expected ListObjectsV2 to answer 200, got {status} {body}"
        );
        body.split("<Key>")
            .skip(1)
            .filter_map(|tail| tail.split_once("</Key>"))
            .map(|(key, _)| key.to_string())
            .collect()
    }

    /// The keys of `bucket` once it holds at least `at_least` of them, or a panic naming what
    /// it held when the deadline passed. The delivery is made after the caller's own answer
    /// has been rendered, so a case looks again rather than assuming it is already there.
    async fn keys_once(&self, bucket: &str, at_least: usize, case: &str) -> Vec<String> {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let keys = self.keys(bucket).await;
            if keys.len() >= at_least {
                return keys;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected at least {at_least} log file(s) in {bucket}, got {keys:?}"
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The records one delivered log file carries, read back through S3 and inflated: a log
    /// file is `{"Records": [ … ]}`, gzipped.
    async fn records(&self, bucket: &str, key: &str) -> Vec<Value> {
        let request = http::Request::builder()
            .method("GET")
            .uri(format!("/{bucket}/{key}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20240101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::new())
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        assert_eq!(
            response.status().as_u16(),
            200,
            "object {bucket}/{key}: expected GetObject to answer 200"
        );
        let mut inflated = String::new();
        ::std::io::Read::read_to_string(
            &mut ::flate2::read::GzDecoder::new(&response.body()[..]),
            &mut inflated,
        )
        .unwrap_or_else(|error| panic!("object {bucket}/{key} must be gzipped: {error}"));
        let document: Value = serde_json::from_str(&inflated)
            .unwrap_or_else(|error| panic!("object {bucket}/{key} must be JSON: {error}"));
        document["Records"]
            .as_array()
            .unwrap_or_else(|| panic!("object {bucket}/{key} must carry Records: {document}"))
            .clone()
    }

    /// How many records the account's event history holds for THIS service — the S3 calls a
    /// case makes to read the delivered objects are recorded there too, and they are not what
    /// these rules are about.
    fn event_history_len(&self) -> usize {
        let log = self.engine.state::<ManagementEventLog>();
        let held = log.lock();
        held.iter()
            .map(::service_common::management_events::ManagementEvent::to_cloudtrail_event_json)
            .filter(|event| at(event, "/eventSource").as_deref() == Some(EVENT_SOURCE))
            .count()
    }
}

/// One trail of the account, logging the data events of `resource_type` into `bucket`, as
/// CloudTrail's own projection of a logging trail reports it.
fn trail(bucket: &str, resource_type: &str) -> DeliveringTrail {
    DeliveringTrail {
        trail_arn: ::emulator_server::emulator_arn("cloudtrail", REGION, &format!("trail/{bucket}")),
        home_region: REGION.to_string(),
        s3_bucket_name: bucket.to_string(),
        s3_key_prefix: None,
        multi_region: false,
        global_service_events: false,
        // The trail logs data events alone, so nothing it receives can be a management record.
        management_events: false,
        event_class: ManagementEventClass::All,
        management_event_selectors: Vec::new(),
        data_event_selectors: vec![DataEventSelector {
            field_selectors: vec![
                field(EVENT_CATEGORY_FIELD, EVENT_CATEGORY_DATA),
                field(RESOURCES_TYPE_FIELD, resource_type),
            ],
        }],
    }
}

/// One `Equals` condition of a selector.
fn field(name: &str, value: &str) -> DataEventFieldSelector {
    DataEventFieldSelector {
        field: name.to_string(),
        equals: vec![value.to_string()],
        ..DataEventFieldSelector::default()
    }
}

/// A string member of a record.
fn at(event: &Value, pointer: &str) -> Option<String> {
    event
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// RULE: every call on the contents of one workflow run is delivered, as a data event naming
/// that run, to the bucket of the trail whose selectors admit this service's resource type —
/// under the id the caller was answered with — and to no trail that selects another type,
/// while the account's event history gains nothing for it; a control-plane call of the same
/// run is delivered to neither trail's data-event sink.
#[tokio::test]
async fn a_data_plane_call_is_delivered_to_the_trail_that_selects_this_services_resource_type() {
    let harness = Harness::new();
    harness.create_bucket(LOGGING_BUCKET).await;
    harness.create_bucket(OTHER_BUCKET).await;
    // The account's logging trails, as CloudTrail recomputes the projection whenever a trail
    // is created, reconfigured, started or stopped.
    harness
        .engine
        .state::<ManagementEventLog>()
        .lock()
        .trails_delivering(
            1,
            vec![
                trail(LOGGING_BUCKET, WORKFLOW_RUN_RESOURCE_TYPE),
                trail(OTHER_BUCKET, OTHER_RESOURCE_TYPE),
            ],
        );

    let (status, _, _) = harness
        .call(
            "PUT",
            "/workflow-definitions",
            Some(json!({ "name": DEFINITION })),
        )
        .await;
    assert_eq!(status, 201, "the definition must be created, got {status}");
    let (status, _, run) = harness
        .call(
            "PUT",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
            Some(json!({
                "modelId": "nova-act-v1",
                "clientInfo": { "compatibilityVersion": 1 },
            })),
        )
        .await;
    assert_eq!(status, 201, "the run must be created, got {status} {run}");
    let run_id = run["workflowRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers a run id, got {run}"))
        .to_string();
    let run_arn =
        service_com_amazonaws_novaact_amazonnovaagentsdataplane::state::workflow_run_arn(
            REGION, DEFINITION, &run_id,
        );

    // Each data-plane call of the run, in the order a client drives them: the session, the act
    // in it, a step of that act and the outcome recorded on it.
    let (status, session_request_id, session) = harness
        .call(
            "PUT",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        status, 201,
        "the session must be created, got {status} {session}"
    );
    let session_id = session["sessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers a session id, got {session}"))
        .to_string();

    let delivered = harness
        .keys_once(LOGGING_BUCKET, 1, "a session opened in the run")
        .await;
    assert_eq!(
        delivered.len(),
        1,
        "case a session opened in the run: expected one log file, got {delivered:?}"
    );
    let records = harness.records(LOGGING_BUCKET, &delivered[0]).await;
    assert_eq!(
        records.len(),
        1,
        "case a session opened in the run: expected one record in the file, got {records:?}"
    );
    let record = &records[0];
    assert_eq!(
        at(record, "/eventName").as_deref(),
        Some("CreateSession"),
        "case a session opened in the run: expected the operation's own name, got {record}"
    );
    assert_eq!(
        at(record, "/eventCategory").as_deref(),
        Some(EVENT_CATEGORY_DATA),
        "case a session opened in the run: expected a data event, got {record}"
    );
    assert_eq!(
        at(record, "/requestID").as_deref(),
        Some(session_request_id.as_str()),
        "case a session opened in the run: the record names the request the caller was \
         answered under, got {record}"
    );
    assert_eq!(
        record.pointer("/resources/0/type").and_then(Value::as_str),
        Some(WORKFLOW_RUN_RESOURCE_TYPE),
        "case a session opened in the run: the record names the run's resource type, got \
         {record}"
    );
    assert_eq!(
        record.pointer("/resources/0/ARN").and_then(Value::as_str),
        Some(run_arn.as_str()),
        "case a session opened in the run: the record names the run by its ARN, got {record}"
    );
    assert_eq!(
        record.pointer("/resources/1/type").and_then(Value::as_str),
        Some(WORKFLOW_DEFINITION_RESOURCE_TYPE),
        "case a session opened in the run: the record names the definition the run belongs to, \
         got {record}"
    );
    assert_eq!(
        record.pointer("/resources/1/ARN").and_then(Value::as_str),
        Some(
            service_com_amazonaws_novaact_amazonnovaagentsdataplane::state::
                workflow_definition_arn(REGION, DEFINITION)
                .as_str()
        ),
        "case a session opened in the run: the record names the definition by its ARN, got \
         {record}"
    );
    assert!(
        at(record, "/eventSource").as_deref() == Some(EVENT_SOURCE),
        "case a session opened in the run: expected this service's eventSource, got {record}"
    );

    let history_before_acts = harness.event_history_len();
    let act_path = format!(
        "/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions/{session_id}/acts"
    );
    let (status, _, act) = harness
        .call("PUT", &act_path, Some(json!({ "task": "book a table" })))
        .await;
    assert_eq!(status, 201, "the act must be created, got {status} {act}");
    let act_id = act["actId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers an act id, got {act}"))
        .to_string();

    let (status, _, stepped) = harness
        .call(
            "PUT",
            &format!("{act_path}/{act_id}/invoke-step/"),
            Some(json!({ "callResults": [{ "content": [{ "text": "nothing to report" }] }] })),
        )
        .await;
    assert_eq!(status, 200, "the step must be taken, got {status} {stepped}");

    let (status, _, updated) = harness
        .call(
            "PUT",
            &format!("{act_path}/{act_id}"),
            Some(json!({ "status": "SUCCEEDED" })),
        )
        .await;
    assert_eq!(
        status, 200,
        "the act's outcome must be recorded, got {status} {updated}"
    );

    // One log file per data-plane call: the session create, the act create, the step and the
    // update.
    let delivered = harness
        .keys_once(LOGGING_BUCKET, 4, "every data-plane call of the run")
        .await;
    assert_eq!(
        delivered.len(),
        4,
        "case every data-plane call of the run: expected one log file per call, got \
         {delivered:?}"
    );
    let mut delivered_names: Vec<String> = Vec::new();
    for key in &delivered {
        for record in harness.records(LOGGING_BUCKET, key).await {
            delivered_names.push(at(&record, "/eventName").unwrap_or_default());
        }
    }
    delivered_names.sort();
    assert_eq!(
        delivered_names,
        vec![
            "CreateAct".to_string(),
            "CreateSession".to_string(),
            "InvokeActStep".to_string(),
            "UpdateAct".to_string(),
        ],
        "case every data-plane call of the run: expected one record per data-plane call"
    );
    assert_eq!(
        harness.event_history_len(),
        history_before_acts,
        "case every data-plane call of the run: a data event never reaches event history"
    );

    // A call the handler REFUSED is a data event of the resource it was refused on: it reaches
    // the same trail, carrying the fault the caller was answered with, which is how a reader of
    // that trail tells an attempt that was refused from one nobody made.
    let absent_run = "00000000-0000-4000-8000-000000000000";
    let (status, refused_request_id, refused) = harness
        .call(
            "PUT",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{absent_run}/sessions"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        status, 404,
        "a session asked for in a run nothing holds must be refused, got {status} {refused}"
    );
    let delivered = harness
        .keys_once(LOGGING_BUCKET, 5, "a refused session create")
        .await;
    let refused_record = {
        let mut found: Option<Value> = None;
        for key in &delivered {
            for record in harness.records(LOGGING_BUCKET, key).await {
                if at(&record, "/requestID").as_deref() == Some(refused_request_id.as_str()) {
                    found = Some(record);
                }
            }
        }
        found.unwrap_or_else(|| {
            panic!(
                "case a refused session create: expected the trail to hold the refusal's own \
                 record, got {delivered:?}"
            )
        })
    };
    assert_eq!(
        (
            at(&refused_record, "/eventName"),
            at(&refused_record, "/eventCategory"),
            at(&refused_record, "/errorCode"),
            refused_record
                .pointer("/resources/0/ARN")
                .and_then(Value::as_str)
                .map(str::to_string),
        ),
        (
            Some("CreateSession".to_string()),
            Some(EVENT_CATEGORY_DATA.to_string()),
            Some("ResourceNotFoundException".to_string()),
            Some(
                service_com_amazonaws_novaact_amazonnovaagentsdataplane::state::workflow_run_arn(
                    REGION, DEFINITION, absent_run
                )
            ),
        ),
        "case a refused session create: expected the refusal recorded as a data event of the \
         run the request addressed, got {refused_record}"
    );
    assert_eq!(
        harness.event_history_len(),
        history_before_acts,
        "case a refused session create: a data event never reaches event history"
    );

    // The trail that selects another resource type receives none of them.
    assert!(
        harness.keys(OTHER_BUCKET).await.is_empty(),
        "case a trail selecting another resource type: expected nothing delivered, got {:?}",
        harness.keys(OTHER_BUCKET).await
    );

    // A control-plane call of the same run is a management event: it reaches event history and
    // neither trail's data-event sink.
    let (status, _, read) = harness
        .call(
            "GET",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}"),
            None,
        )
        .await;
    assert_eq!(status, 200, "the run must be readable, got {status} {read}");
    assert_eq!(
        harness.keys(LOGGING_BUCKET).await.len(),
        5,
        "case a control-plane read of the same run: a management event is delivered to no \
         data-event sink"
    );
    assert!(
        harness.event_history_len() > history_before_acts,
        "case a control-plane read of the same run: a management call reaches event history"
    );
}

/// RULE: a selector may narrow the data events it admits to ONE run, by that run's ARN, so a
/// trail naming the run a call acted on is delivered its record while a trail naming another
/// run's ARN receives nothing.
///
/// The two trails run TOGETHER, so the empty one is read only once the other has shown that the
/// record was delivered at all: an absence is readable only beside a delivery.
#[tokio::test]
async fn a_selector_narrowed_to_another_run_admits_nothing() {
    let harness = Harness::new();
    harness.create_bucket(LOGGING_BUCKET).await;
    harness.create_bucket(OTHER_BUCKET).await;
    let (status, _, _) = harness
        .call(
            "PUT",
            "/workflow-definitions",
            Some(json!({ "name": DEFINITION })),
        )
        .await;
    assert_eq!(status, 201, "the definition must be created, got {status}");
    let (_, _, run) = harness
        .call(
            "PUT",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs"),
            Some(json!({
                "modelId": "nova-act-v1",
                "clientInfo": { "compatibilityVersion": 1 },
            })),
        )
        .await;
    let run_id = run["workflowRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create answers a run id, got {run}"))
        .to_string();

    // One trail narrowed to the run the call will act on, one to a run nothing holds.
    let arn_of = |run: &str| {
        service_com_amazonaws_novaact_amazonnovaagentsdataplane::state::workflow_run_arn(
            REGION, DEFINITION, run,
        )
    };
    let narrowed_to = |bucket: &str, run: &str| {
        let mut narrowed = trail(bucket, WORKFLOW_RUN_RESOURCE_TYPE);
        narrowed.data_event_selectors[0]
            .field_selectors
            .push(field(RESOURCES_ARN_FIELD, &arn_of(run)));
        narrowed
    };
    harness
        .engine
        .state::<ManagementEventLog>()
        .lock()
        .trails_delivering(
            1,
            vec![
                narrowed_to(LOGGING_BUCKET, &run_id),
                narrowed_to(OTHER_BUCKET, "00000000-0000-4000-8000-000000000000"),
            ],
        );

    let (status, _, session) = harness
        .call(
            "PUT",
            &format!("/workflow-definitions/{DEFINITION}/workflow-runs/{run_id}/sessions"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        status, 201,
        "the session must be created, got {status} {session}"
    );
    let delivered = harness
        .keys_once(LOGGING_BUCKET, 1, "a selector narrowed to the run acted on")
        .await;
    assert_eq!(
        delivered.len(),
        1,
        "case a selector narrowed to the run acted on: expected the record delivered, got \
         {delivered:?}"
    );
    assert!(
        harness.keys(OTHER_BUCKET).await.is_empty(),
        "case a selector narrowed to another run: expected nothing delivered, got {:?}",
        harness.keys(OTHER_BUCKET).await
    );
}
