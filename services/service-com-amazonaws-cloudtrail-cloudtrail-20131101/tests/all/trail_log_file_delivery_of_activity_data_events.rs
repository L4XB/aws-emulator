// SPDX-License-Identifier: CC0-1.0

//! What a LOGGING trail delivers for a worker's poll of a Step Functions ACTIVITY — a call
//! on the CONTENTS of that activity, as against the control-plane calls that administer it.
//!
//! Three services are mounted on ONE engine, because the behaviour spans them: CloudTrail
//! holds the trail, configures it through `PutEventSelectors` and switches it on with
//! `StartLogging`; Step Functions serves the activity data plane; and the object store is
//! where the log files land. Every call goes over the wire the way a client makes it, and
//! the bucket is created, policied, listed and read through Amazon S3's OWN API over the
//! same in-process callback a handler delivers through — so a delivered log file counts
//! only if the object store itself answers with it.
//!
//! The rule under test: a call that takes the work queued on ONE resource and hands it to
//! its caller is a DATA event of that resource — delivered as a gzipped log file into the
//! bucket of each trail whose advanced event selectors admit it, under that trail's own key
//! prefix, and recorded in no event history at all. Such a record names the serving service
//! as its `eventSource`, the operation as its `eventName`, `eventCategory` `Data` with
//! `managementEvent` false, the operation's own read/write semantics as `readOnly`, the
//! resource it acted on by TYPE and ARN — which is what a selector selects it by — the
//! parameters the request carried, the id the CALLER was answered under as `requestID`, and,
//! for a REFUSED call, the error code and the message its caller was answered with. A value
//! the serving API withholds — the work a poll handed its worker — carries the redaction
//! literal instead, while the `taskToken` that answer names the task by is REPORTED, because
//! which members a record withholds is CloudTrail's own per API and not the model's
//! `@sensitive` set.
//!
//! The rows span what the rule generalises over rather than the one call that motivated it:
//! which fields the trail's selector pins (the category alone with the resource type, the
//! resource ARN, the event name, the read/write kind, the management category), the values
//! it pins them to, whether the poll was made on the activity an ARN-scoped selector names
//! or on a sibling it does not, and whether the poll was served or refused.

use std::io::Read;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::emulator::{cloudtrail_bucket_policy, TARGET_PREFIX};

/// The Region every call below is signed for, which is the Region the trail is homed in and
/// so the Region its log files land under.
const REGION: &str = "us-east-1";

/// Step Functions' `X-Amz-Target` prefix (that service's model declares the service shape
/// `AWSStepFunctions`), the `awsJson` version it speaks and its `sigv4Name`.
const SFN_TARGET_PREFIX: &str = "AWSStepFunctions";
const SFN_JSON_VERSION: &str = "1.0";
const SFN_SIGNING_NAME: &str = "states";

/// The `eventSource` CloudTrail stamps on a Step Functions record
/// (`smithy_query(query="service_info")` on that service ->
/// `awsService.cloudTrailEventSource: states.amazonaws.com`).
const SFN_EVENT_SOURCE: &str = "states.amazonaws.com";

/// The `eventCategory` of a data event, and of a control-plane one.
const DATA_CATEGORY: &str = "Data";
const MANAGEMENT_CATEGORY: &str = "Management";

/// The resource type an activity is named by in a delivered record and in a selector's
/// `resources.type` field, and the other type Step Functions publishes data events for —
/// the one an activity poll is NOT admitted by.
const ACTIVITY_TYPE: &str =
    service_com_amazonaws_sfn_awsstepfunctions::service::data_events::ACTIVITY_RESOURCE_TYPE;
const STATE_MACHINE_TYPE: &str =
    service_com_amazonaws_sfn_awsstepfunctions::service::data_events::STATE_MACHINE_RESOURCE_TYPE;

/// The operation a worker polls an activity with, which is the `eventName` its record
/// carries, and the operation a worker ANSWERS a claimed task with — which names no activity
/// at all and so is no data event of one.
const POLL_OPERATION: &str = "GetActivityTask";
const REPLY_OPERATION: &str = "SendTaskSuccess";

/// What CloudTrail writes in place of a value it withholds
/// (`service_common::management_events::HIDDEN_SENSITIVE_VALUE`).
const HIDDEN: &str = "HIDDEN_DUE_TO_SECURITY_REASONS";

/// The header a response names the request it answers in, lowercased as HTTP compares it.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The member a log file's document holds its records in.
const RECORDS_MEMBER: &str = "Records";

/// The first segment of a log-file key under the trail's own prefix, the segment naming the
/// service whose files it holds, and what a log file's name ends with.
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";
const LOG_FILE_SUFFIX: &str = ".json.gz";

/// A role ARN inside the modelled `Arn` length (1..256), which is all a state machine needs
/// to be created with here: no IAM service is mounted beside these three.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StepFunctionsRole";

/// The name the worker polls under, which the record reports as a parameter of the call.
const WORKER_NAME: &str = "activity-trail-worker";

/// The execution input the scheduling state hands the worker: a value that appears nowhere
/// else, so finding it inside a delivered record would be unambiguous. The model declares
/// `GetActivityTaskOutput$input` `@sensitive`, and a data event carries no response at all,
/// so no record may hold it.
const SECRET_INPUT: &str = r#"{"card":"n0t-in-the-trail-input"}"#;

/// One answer as its caller reads it: the status, the parsed body and the id the response
/// named the request by.
struct Answered {
    status: u16,
    body: Value,
    request_id: String,
}

/// CloudTrail, Step Functions and the object store over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; the credential
        // scope is still carried, because it is what names the Region and the service.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// One `X-Amz-Target` RPC call: its status, parsed body and the id it was answered under.
    async fn rpc(
        &self,
        signing_name: &str,
        json_version: &str,
        target: &str,
        body: &Value,
    ) -> Answered {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEMULATOR/20260101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("x-amz-target", target)
            .header(
                "content-type",
                format!("application/x-amz-json-{json_version}"),
            )
            .header("authorization", authorization)
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let request_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answered {
            status,
            body,
            request_id,
        }
    }

    /// One CloudTrail call that has to be served.
    async fn cloudtrail(&self, case: &str, operation: &str, body: &Value) -> Answered {
        let answered = self
            .rpc(
                "cloudtrail",
                "1.1",
                &format!("{TARGET_PREFIX}{operation}"),
                body,
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected HTTP 200 from CloudTrail {operation}, got {} with {}",
            answered.status, answered.body
        );
        answered
    }

    /// One Step Functions call, whatever it answers.
    async fn step_functions(&self, operation: &str, body: &Value) -> Answered {
        self.rpc(
            SFN_SIGNING_NAME,
            SFN_JSON_VERSION,
            &format!("{SFN_TARGET_PREFIX}.{operation}"),
            body,
        )
        .await
    }

    /// One Step Functions call that has to be served.
    async fn sfn_ok(&self, case: &str, operation: &str, body: &Value) -> Answered {
        let answered = self.step_functions(operation, body).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected HTTP 200 from Step Functions {operation}, got {} with {}",
            answered.status, answered.body
        );
        answered
    }

    /// Create an activity and answer the ARN Step Functions minted for it.
    async fn activity(&self, name: &str) -> String {
        let created = self
            .sfn_ok("setup", "CreateActivity", &json!({"name": name}))
            .await;
        created.body["activityArn"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateActivity answers an activityArn, got {}", created.body))
            .to_string()
    }

    /// Create a STANDARD state machine whose only state is a `Task` on `activity_arn`, and
    /// answer the ARN it minted: entering that state is what queues a task for a worker.
    async fn machine(&self, name: &str, activity_arn: &str) -> String {
        let definition = json!({
            "StartAt": "Work",
            "States": {"Work": {"Type": "Task", "Resource": activity_arn, "End": true}},
        })
        .to_string();
        let created = self
            .sfn_ok(
                "setup",
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": definition,
                    "roleArn": ROLE_ARN,
                    "type": "STANDARD",
                }),
            )
            .await;
        created.body["stateMachineArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "CreateStateMachine answers a stateMachineArn, got {}",
                    created.body
                )
            })
            .to_string()
    }

    /// Start one execution of `machine_arn`, which queues one task under the activity its
    /// `Task` state names.
    async fn start(&self, name: &str, machine_arn: &str) {
        self.sfn_ok(
            "setup",
            "StartExecution",
            &json!({
                "stateMachineArn": machine_arn,
                "name": name,
                "input": SECRET_INPUT,
            }),
        )
        .await;
    }

    /// Poll `activity_arn` for a task, whatever the poll answers.
    ///
    /// `GetActivityTask` is itself the wait: "this initiates a long poll, where the service
    /// holds the HTTP connection open and responds as soon as a task becomes available", so
    /// nothing here sleeps or bounds the wait — the one call waits for the CONDITION.
    async fn poll(&self, activity_arn: &str) -> Answered {
        self.step_functions(
            POLL_OPERATION,
            &json!({"activityArn": activity_arn, "workerName": WORKER_NAME}),
        )
        .await
    }

    /// Poll `activity_arn` and require that a task was handed out, answering the poll.
    async fn claimed(&self, case: &str, activity_arn: &str) -> Answered {
        let answered = self.poll(activity_arn).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the poll of {activity_arn} must be served, got {} with {}",
            answered.status, answered.body
        );
        assert!(
            answered.body["taskToken"].as_str().is_some_and(|token| !token.is_empty()),
            "case {case:?}: expected the queued task handed to the worker, got {}",
            answered.body
        );
        answered
    }

    /// The Amazon S3 client, over the same in-process callback the delivery uses — built by
    /// the same shared constructor, so the test's transport is the delivery's by
    /// construction.
    fn s3(&self) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, REGION)
    }

    /// Create `bucket` and attach the policy that lets CloudTrail deliver into it — the
    /// `CreateBucket` and `PutBucketPolicy` a client makes before pointing a trail at it.
    async fn log_bucket(&self, bucket: &str) {
        self.s3()
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {bucket} must succeed, got {error:?}"));
        self.s3()
            .put_bucket_policy()
            .bucket(bucket)
            .policy(cloudtrail_bucket_policy(bucket))
            .send()
            .await
            .unwrap_or_else(|error| panic!("policying {bucket} must succeed, got {error:?}"));
    }

    /// Every object key the bucket holds under `prefix`, as Amazon S3 lists them.
    async fn keys_under(&self, bucket: &str, prefix: &str) -> Vec<String> {
        let listed = self
            .s3()
            .list_objects_v2()
            .bucket(bucket)
            .prefix(prefix)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("listing {bucket}/{prefix} must succeed, got {error:?}")
            });
        let mut keys: Vec<String> = listed
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            .collect();
        keys.sort();
        keys
    }

    /// The records one delivered log file holds, read through `GetObject` and gunzipped.
    async fn records(&self, bucket: &str, key: &str) -> Vec<Value> {
        let object = self
            .s3()
            .get_object()
            .bucket(bucket)
            .key(key)
            .send()
            .await
            .unwrap_or_else(|error| panic!("reading {key} must succeed, got {error:?}"));
        let body = object
            .body
            .collect()
            .await
            .unwrap_or_else(|error| panic!("reading {key}'s body must succeed, got {error:?}"))
            .into_bytes();
        let mut document = String::new();
        flate2::read::GzDecoder::new(body.as_ref())
            .read_to_string(&mut document)
            .unwrap_or_else(|error| panic!("{key} must be a gzip stream, got {error}"));
        let parsed: Value = serde_json::from_str(&document)
            .unwrap_or_else(|error| panic!("{key} must gunzip to JSON, got {error}"));
        parsed
            .get(RECORDS_MEMBER)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("{key} must hold {RECORDS_MEMBER}, got {parsed}"))
    }

    /// Every record the trail delivered under `prefix`, with the key each one arrived in.
    async fn delivered(&self, bucket: &str, prefix: &str) -> Vec<(String, Value)> {
        let mut delivered = Vec::new();
        for key in self.keys_under(bucket, prefix).await {
            for record in self.records(bucket, &key).await {
                delivered.push((key.clone(), record));
            }
        }
        delivered
    }
}

/// The account every trail, bucket, activity and record below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The trail's whole delivery area under the key prefix it was created with:
/// `<S3KeyPrefix>/AWSLogs/<account-id>/CloudTrail/`, which is where a consumer of the trail
/// looks for its files.
fn delivery_prefix(key_prefix: &str) -> String {
    format!(
        "{key_prefix}/{LOG_FILE_ROOT_SEGMENT}/{}/{LOG_FILE_SERVICE_SEGMENT}/",
        account()
    )
}

/// The text a record holds at `member`, or `""` for one that holds none.
fn text(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Point a trail at `bucket` under `key_prefix`, configure it with `selectors` and start it
/// logging — the four calls a client makes, each of which must be served.
async fn logging_trail(
    emulator: &Emulator,
    trail: &str,
    bucket: &str,
    key_prefix: &str,
    selectors: Value,
) {
    emulator
        .cloudtrail(
            "setup",
            "CreateTrail",
            &json!({
                "Name": trail,
                "S3BucketName": bucket,
                "S3KeyPrefix": key_prefix,
                "IsMultiRegionTrail": false,
                "IncludeGlobalServiceEvents": false,
            }),
        )
        .await;
    let configured = emulator
        .cloudtrail(
            "setup",
            "PutEventSelectors",
            &json!({"TrailName": trail, "AdvancedEventSelectors": selectors}),
        )
        .await;
    assert_eq!(
        configured.body.get("AdvancedEventSelectors"),
        Some(&selectors),
        "setup: expected the selector echoed back unchanged, got {}",
        configured.body
    );
    emulator
        .cloudtrail("setup", "StartLogging", &json!({"Name": trail}))
        .await;
    let status = emulator
        .cloudtrail("setup", "GetTrailStatus", &json!({"Name": trail}))
        .await;
    assert_eq!(
        status.body.get("IsLogging"),
        Some(&json!(true)),
        "setup: expected the trail to report itself logging, got {}",
        status.body
    );
    assert!(
        status
            .body
            .get("LatestDeliveryError")
            .is_none_or(Value::is_null),
        "setup: a logging trail reports no delivery error, got {}",
        status.body
    );
}

/// One advanced event selector stating `Equals` over each `(field, values)` pair.
fn selector(name: &str, fields: &[(&str, &[&str])]) -> Value {
    let field_selectors: Vec<Value> = fields
        .iter()
        .map(|(field, values)| json!({"Field": field, "Equals": values}))
        .collect();
    json!([{"Name": name, "FieldSelectors": field_selectors}])
}

/// The selector a client writes for the data events of one activity: the `Data` category,
/// the activity resource type and the ARN of the activity it names.
fn activity_data_selector(activity_arn: &str) -> Value {
    selector(
        "one-activity",
        &[
            ("eventCategory", &[DATA_CATEGORY]),
            ("resources.type", &[ACTIVITY_TYPE]),
            ("resources.ARN", &[activity_arn]),
        ],
    )
}

/// Assert `key` is laid out the way a CloudTrail log file of this trail is: the trail's own
/// delivery area, then the Region, the day, and a file named for the account, the service
/// and the Region.
fn assert_log_file_key(case: &str, key: &str, key_prefix: &str) {
    let prefix = format!("{}{REGION}/", delivery_prefix(key_prefix));
    assert!(
        key.starts_with(&prefix),
        "case {case:?}: expected a log file under {prefix:?}, got {key:?}"
    );
    let segments: Vec<&str> = key[prefix.len()..].split('/').collect();
    assert_eq!(
        segments.len(),
        4,
        "case {case:?}: expected <year>/<month>/<day>/<file> under {prefix:?}, got {key:?}"
    );
    for (index, width) in [(0_usize, 4_usize), (1, 2), (2, 2)] {
        let segment = segments[index];
        assert!(
            segment.len() == width && segment.chars().all(char::is_numeric),
            "case {case:?}: expected a {width}-digit date segment, got {segment:?} in {key:?}"
        );
    }
    let file = segments[3];
    let expected_start = format!(
        "{}_{LOG_FILE_SERVICE_SEGMENT}_{REGION}_",
        account()
    );
    assert!(
        file.starts_with(&expected_start) && file.ends_with(LOG_FILE_SUFFIX),
        "case {case:?}: expected a file named {expected_start}<minute>_<unique>\
         {LOG_FILE_SUFFIX}, got {file:?}"
    );
}

/// Assert the record `record` says everything a delivered poll of `activity_arn` has to say.
fn assert_poll_record(case: &str, record: &Value, activity_arn: &str, request_id: &str) {
    for (member, expected) in [
        ("eventName", POLL_OPERATION.to_string()),
        ("eventSource", SFN_EVENT_SOURCE.to_string()),
        ("eventCategory", DATA_CATEGORY.to_string()),
        ("awsRegion", REGION.to_string()),
        ("recipientAccountId", account()),
        ("requestID", request_id.to_string()),
    ] {
        let actual = text(record, member);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {member} {expected:?}, got {actual:?} in {record}"
        );
    }
    assert_eq!(
        record.get("managementEvent"),
        Some(&json!(false)),
        "case {case:?}: a data event is no management event, got {record}"
    );
    assert_eq!(
        record.get("readOnly"),
        Some(&json!(false)),
        "case {case:?}: a poll hands a task out, which no later poll can see again, got \
         {record}"
    );
    assert_eq!(
        record.get("resources"),
        Some(&json!([{
            "accountId": account(),
            "type": ACTIVITY_TYPE,
            "ARN": activity_arn,
        }])),
        "case {case:?}: expected the activity named as the call's resource, got {record}"
    );
    assert_eq!(
        record.pointer("/requestParameters/activityArn"),
        Some(&json!(activity_arn)),
        "case {case:?}: expected the activity the request addressed, got {record}"
    );
    assert_eq!(
        record.pointer("/requestParameters/workerName"),
        Some(&json!(WORKER_NAME)),
        "case {case:?}: expected the worker the request named, got {record}"
    );
    assert!(
        !record.to_string().contains("n0t-in-the-trail-input"),
        "case {case:?}: no record may carry the work the poll was handed, got {record}"
    );
}

/// One row of the selector table: the trail's selectors, the activity the poll is made on,
/// and whether that trail delivers the poll's record.
struct Row {
    case: &'static str,
    /// Built per row from the two activity ARNs the test created.
    selectors: Value,
    /// Whether the poll is made on the SUBJECT activity; the other one is the sibling an
    /// ARN-scoped selector must not admit.
    subject: bool,
    /// Whether the trail must have delivered the poll.
    delivered: bool,
}

/// The rows, over the two activities `subject` and `sibling`.
fn rows(subject: &str, sibling: &str) -> Vec<Row> {
    vec![
        Row {
            case: "the published activity data selector",
            selectors: selector(
                "activity-data",
                &[
                    ("eventCategory", &[DATA_CATEGORY]),
                    ("resources.type", &[ACTIVITY_TYPE]),
                ],
            ),
            subject: true,
            delivered: true,
        },
        Row {
            case: "a selector scoped to the activity polled",
            selectors: activity_data_selector(subject),
            subject: true,
            delivered: true,
        },
        Row {
            case: "a selector scoped to a sibling activity, polled on the sibling",
            selectors: activity_data_selector(sibling),
            subject: false,
            delivered: true,
        },
        Row {
            case: "a selector scoped to a sibling activity, polled on the subject",
            selectors: activity_data_selector(sibling),
            subject: true,
            delivered: false,
        },
        Row {
            case: "a selector naming both activities, polled on one of them",
            selectors: selector(
                "both-activities",
                &[
                    ("eventCategory", &[DATA_CATEGORY]),
                    ("resources.type", &[ACTIVITY_TYPE]),
                    ("resources.ARN", &[subject, sibling]),
                ],
            ),
            subject: false,
            delivered: true,
        },
        Row {
            case: "a data selector over this service's other resource type",
            selectors: selector(
                "machine-data",
                &[
                    ("eventCategory", &[DATA_CATEGORY]),
                    ("resources.type", &[STATE_MACHINE_TYPE]),
                ],
            ),
            subject: true,
            delivered: false,
        },
        Row {
            case: "a data selector naming the poll",
            selectors: selector(
                "polls-only",
                &[
                    ("eventCategory", &[DATA_CATEGORY]),
                    ("resources.type", &[ACTIVITY_TYPE]),
                    ("eventName", &[POLL_OPERATION]),
                ],
            ),
            subject: true,
            delivered: true,
        },
        Row {
            case: "a data selector naming the reply a worker answers with instead",
            selectors: selector(
                "replies-only",
                &[
                    ("eventCategory", &[DATA_CATEGORY]),
                    ("resources.type", &[ACTIVITY_TYPE]),
                    ("eventName", &[REPLY_OPERATION]),
                ],
            ),
            subject: true,
            delivered: false,
        },
        Row {
            case: "a data selector narrowed to reads, which a poll is not",
            selectors: selector(
                "reads-only",
                &[
                    ("eventCategory", &[DATA_CATEGORY]),
                    ("resources.type", &[ACTIVITY_TYPE]),
                    ("readOnly", &["true"]),
                ],
            ),
            subject: true,
            delivered: false,
        },
        Row {
            case: "a trail logging management events and no data event at all",
            selectors: selector(
                "management",
                &[("eventCategory", &[MANAGEMENT_CATEGORY])],
            ),
            subject: true,
            delivered: false,
        },
    ]
}

/// RULE: a worker's poll of an activity is delivered as a `Data`-category record of that
/// activity into the bucket of each trail whose advanced event selectors admit it, and of no
/// other.
#[tokio::test]
async fn an_activity_poll_is_delivered_only_to_a_trail_whose_selector_admits_it() {
    let bucket = "activity-data-event-logs";
    let trail = "activity-data-event-trail";
    let key_prefix = "obs/activity";

    // The ARNs the rows' selectors name. They are the ARNs Step Functions mints, read back
    // from the creates each round makes, so no selector names a value this test assembled.
    let shape = Emulator::new();
    let subject_arn = shape.activity("trail-subject-activity").await;
    let sibling_arn = shape.activity("trail-sibling-activity").await;

    for row in rows(&subject_arn, &sibling_arn) {
        // One emulator per row, so what one row's trail delivered is read apart from every
        // other row's.
        let emulator = Emulator::new();
        emulator.log_bucket(bucket).await;
        let subject = emulator.activity("trail-subject-activity").await;
        let sibling = emulator.activity("trail-sibling-activity").await;
        assert_eq!(
            (subject.as_str(), sibling.as_str()),
            (subject_arn.as_str(), sibling_arn.as_str()),
            "case {:?}: an activity's ARN is its account, Region and name, so each round \
             mints the same two",
            row.case
        );
        let subject_machine = emulator.machine("trail-subject-machine", &subject).await;
        let sibling_machine = emulator.machine("trail-sibling-machine", &sibling).await;
        logging_trail(
            &emulator,
            trail,
            bucket,
            key_prefix,
            row.selectors.clone(),
        )
        .await;

        let (activity, machine) = if row.subject {
            (&subject, &subject_machine)
        } else {
            (&sibling, &sibling_machine)
        };
        emulator.start("queued", machine).await;
        let polled = emulator.claimed(row.case, activity).await;

        let delivered = emulator.delivered(bucket, &delivery_prefix(key_prefix)).await;
        let polls: Vec<&(String, Value)> = delivered
            .iter()
            .filter(|(_, record)| text(record, "eventName") == POLL_OPERATION)
            .collect();
        assert_eq!(
            polls.len(),
            usize::from(row.delivered),
            "case {:?}: expected {} delivered poll record(s), got {:?}",
            row.case,
            usize::from(row.delivered),
            delivered
                .iter()
                .map(|(_, record)| (text(record, "eventName"), text(record, "eventCategory")))
                .collect::<Vec<(String, String)>>()
        );
        for (key, record) in polls {
            assert_log_file_key(row.case, key, key_prefix);
            assert_poll_record(row.case, record, activity, &polled.request_id);
        }
    }
}

/// RULE's other side: a REFUSED poll is delivered too, carrying the error code and the
/// message its caller was answered with — so a reader can tell a refused call on an
/// activity's work from one that never happened.
///
/// The rows differ along the refusal: an activity the account never created, and one it
/// created and deleted since.
#[tokio::test]
async fn a_refused_activity_poll_is_delivered_with_the_fault_its_caller_saw() {
    let emulator = Emulator::new();
    let bucket = "refused-activity-poll-logs";
    let key_prefix = "obs/refused";
    emulator.log_bucket(bucket).await;

    let deleted = emulator.activity("trail-deleted-activity").await;
    emulator
        .sfn_ok(
            "setup",
            "DeleteActivity",
            &json!({"activityArn": &deleted}),
        )
        .await;
    let never_created = format!(
        "arn:aws:states:{REGION}:{}:activity:trail-never-created-activity",
        account()
    );

    // (case, the activity the poll addresses)
    let rows = [
        ("an activity created and deleted since", deleted),
        ("an activity the account never created", never_created),
    ];
    for (index, (case, activity)) in rows.iter().enumerate() {
        let trail = format!("refused-poll-trail-{index}");
        let prefix = format!("{key_prefix}-{index}");
        logging_trail(
            &emulator,
            &trail,
            bucket,
            &prefix,
            activity_data_selector(activity),
        )
        .await;

        let refused = emulator.poll(activity).await;
        assert_ne!(
            refused.status, 200,
            "case {case:?}: the poll must be refused, got {}",
            refused.body
        );
        let code = refused.body["__type"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an error body, got {}", refused.body))
            .rsplit(['#', ':'])
            .next()
            .unwrap_or_default()
            .to_string();
        let message = refused.body["message"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a refusal message, got {}",
                    refused.body
                )
            })
            .to_string();

        let delivered = emulator.delivered(bucket, &delivery_prefix(&prefix)).await;
        let polls: Vec<&(String, Value)> = delivered
            .iter()
            .filter(|(_, record)| text(record, "eventName") == POLL_OPERATION)
            .collect();
        assert_eq!(
            polls.len(),
            1,
            "case {case:?}: expected the refused poll delivered once, got {delivered:?}"
        );
        let (_, record) = polls[0];
        assert_poll_record(case, record, activity, &refused.request_id);
        assert_eq!(
            (text(record, "errorCode"), text(record, "errorMessage")),
            (code.clone(), message.clone()),
            "case {case:?}: expected the fault the caller saw ({code} / {message:?}), got \
             {record}"
        );
        emulator
            .cloudtrail(case, "StopLogging", &json!({"Name": &trail}))
            .await;
    }
}

/// RULE's third side: a DATA event is not event history — a poll of an activity reaches
/// `LookupEvents` never, while the control-plane calls that administer the same activity do,
/// and the record a trail delivered withholds the work the worker was handed while reporting
/// the token that identifies it.
#[tokio::test]
async fn an_activity_poll_reaches_event_history_never() {
    let emulator = Emulator::new();
    let bucket = "activity-poll-history-logs";
    let trail = "activity-poll-history-trail";
    let key_prefix = "obs/history";
    emulator.log_bucket(bucket).await;
    let activity = emulator.activity("history-activity").await;
    let machine = emulator.machine("history-machine", &activity).await;
    logging_trail(
        &emulator,
        trail,
        bucket,
        key_prefix,
        activity_data_selector(&activity),
    )
    .await;

    emulator.start("history-run", &machine).await;
    let polled = emulator.claimed("a claimed task", &activity).await;
    let token = polled.body["taskToken"]
        .as_str()
        .expect("the poll answers a taskToken")
        .to_string();
    // The worker's own reply, which names no activity: it administers the task the token
    // identifies, so it stays a management call of the account.
    emulator
        .sfn_ok(
            "the worker's reply",
            REPLY_OPERATION,
            &json!({"taskToken": &token, "output": r#"{"done":true}"#}),
        )
        .await;
    // A read of the same activity, which IS administration of it.
    emulator
        .sfn_ok(
            "a read of the activity",
            "DescribeActivity",
            &json!({"activityArn": &activity}),
        )
        .await;

    let looked_up = emulator
        .cloudtrail(
            "the lookup",
            "LookupEvents",
            &json!({
                "LookupAttributes": [{
                    "AttributeKey": "EventSource",
                    "AttributeValue": SFN_EVENT_SOURCE,
                }],
                "MaxResults": 50,
            }),
        )
        .await;
    let events: Vec<Value> = looked_up
        .body
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let names: Vec<String> = events.iter().map(|event| text(event, "EventName")).collect();
    for administration in ["CreateActivity", "DescribeActivity", REPLY_OPERATION] {
        assert!(
            names.iter().any(|name| name == administration),
            "case \"the lookup\": {administration} administers the account's resources and IS \
             event history, got {names:?}"
        );
    }
    assert!(
        !names.iter().any(|name| name == POLL_OPERATION),
        "case \"the lookup\": a data event reaches no event history, got {names:?}"
    );

    // The delivered record of the poll carries the activity's ARN, the token the poll
    // ANSWERED — which is what a reader of the trail correlates the record with the task by
    // — and none of the work the worker was handed.
    let delivered = emulator.delivered(bucket, &delivery_prefix(key_prefix)).await;
    let polls: Vec<&(String, Value)> = delivered
        .iter()
        .filter(|(_, record)| text(record, "eventName") == POLL_OPERATION)
        .collect();
    assert_eq!(
        polls.len(),
        1,
        "case \"a claimed task\": expected the poll delivered once, got {delivered:?}"
    );
    let (_, record) = polls[0];
    assert_poll_record("a claimed task", record, &activity, &polled.request_id);
    assert_eq!(
        record.pointer("/responseElements/taskToken"),
        Some(&json!(&token)),
        "case \"a claimed task\": expected the record to report the token the poll handed \
         the worker, got {record}"
    );
    assert_eq!(
        record.pointer("/responseElements/input"),
        Some(&json!(HIDDEN)),
        "case \"a claimed task\": expected the work the worker was handed withheld, got \
         {record}"
    );
    // The reply's own record is a management event, and the token it carried is withheld
    // there: a `SendTask*` carries a token it was GIVEN, so that record is not where one can
    // be read back out of the audit trail.
    let reply = events
        .iter()
        .find(|event| text(event, "EventName") == REPLY_OPERATION)
        .unwrap_or_else(|| panic!("the worker's reply is event history, got {names:?}"));
    let reply_record = text(reply, "CloudTrailEvent");
    assert!(
        !reply_record.contains(&token) && reply_record.contains(HIDDEN),
        "case \"the worker's reply\": the token it settled the task with is withheld, got \
         {reply_record}"
    );
}
