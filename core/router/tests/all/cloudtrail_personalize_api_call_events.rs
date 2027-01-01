// SPDX-License-Identifier: CC0-1.0

//! The management-event fan-out of the Amazon Personalize control plane, reaching the
//! EventBridge rules written over it.
//!
//! RULE: while a trail of the Region is logging management events of a call's read/write
//! class, every control-plane call the account serves — whichever service serves it — is ALSO
//! published onto that Region's DEFAULT event bus, with `source` the serving service's own
//! event source in EventBridge's spelling, `detail-type` `AWS API Call via CloudTrail` and the
//! CloudTrail record of the call as `detail` (`eventSource`, `eventName`, `awsRegion`,
//! `recipientAccountId`, `readOnly`, `eventCategory`, the parameters the call was dispatched
//! with and, for a mutating call, what it answered). A rule whose pattern names `source`,
//! `detail-type` and members of `detail` is handed exactly the events that match it and
//! nothing else.
//!
//! Only a cross-service suite can pin this for a service: the event is published by the
//! service that SERVED the call (Amazon Personalize over awsJson1_1), the delivery decision
//! belongs to CloudTrail, the match and the hand-over belong to EventBridge and what arrived
//! is read back from Amazon SQS — four services over ONE engine, as `core/router/src/lib.rs`
//! mounts them. The records themselves are pinned in the serving crate's own suite
//! (`tests/all/dataset_group_lifecycle/management_event_recording.rs`); what this adds is the
//! channel they travel.
//!
//! The rows span what the rule generalises over rather than the one call that motivated it:
//! the event NAME a pattern pins (two writes of one service, each reaching only its own rule
//! and never the other's) and a rule whose pattern names an operation of the same service that
//! nothing called (which stays empty).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call of this suite is served in, and the Region the trail is homed in.
const REGION: &str = "us-west-2";

/// The account every emulated resource belongs to (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The `detail-type` CloudTrail's management-event fan-out carries
/// (`service_common::api_call_events::API_CALL_DETAIL_TYPE`).
const API_CALL_DETAIL_TYPE: &str = "AWS API Call via CloudTrail";

/// The `source` an event published for an Amazon Personalize call carries.
const EVENT_SOURCE: &str = "aws.personalize";

/// The `eventSource` the CloudTrail record of an Amazon Personalize call carries.
const RECORD_SOURCE: &str = "personalize.amazonaws.com";

/// The name prefix the schema and the dataset group the control-plane writes below create
/// share, and which one rule's pattern matches `detail.requestParameters.name` against.
const RUN_PREFIX: &str = "cloudtrail-fan-out";

/// How long a delivery is waited for. Generous: the suite waits for the CONDITION (the
/// envelope arriving on the queue), and this is only the point at which waiting longer cannot
/// help.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(120);

/// How long between two looks at a queue while waiting for one.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The services this fan-out runs through, over ONE shared engine.
///
/// Amazon S3 is mounted beside them because a trail's destination bucket is resolved in the
/// account's object store: the trail is created the way a client creates one, against a bucket
/// that really exists.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signing is not the subject here, so requests are unauthenticated; the credential scope
    // is still carried, because it is what names the Region.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_personalize_amazonpersonalize::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` whose credential scope names `service` and [`REGION`], which is
/// what routes the request and what names the Region it was signed for. The signature is never
/// checked here.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One `X-Amz-Target` RPC call, as its status and parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    json_version: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name))
        .header(
            "content-type",
            format!("application/x-amz-json-{json_version}"),
        )
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// An EventBridge call (`awsJson1_1`, `AWSEvents.<Operation>`) that must answer 200.
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(router, "events", "AWSEvents", "1.1", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EventBridge {operation}, got {status} with {parsed}"
    );
    parsed
}

/// An Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`) that must answer 200.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(router, "sqs", "AmazonSQS", "1.0", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon SQS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// A CloudTrail call (`awsJson1_1`, `CloudTrail_20131101.<Operation>`) that must answer 200.
async fn cloudtrail(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = rpc(
        router,
        "cloudtrail",
        "CloudTrail_20131101",
        "1.1",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudTrail {operation}, got {status} with {parsed}"
    );
    parsed
}

/// One Amazon Personalize control-plane call (`awsJson1_1`,
/// `AmazonPersonalize.<Operation>`) that must answer 200.
async fn personalize(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = rpc(
        router,
        "personalize",
        "AmazonPersonalize",
        "1.1",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon Personalize {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// A minimal Avro record schema for an Interactions dataset, in the Avro JSON format
/// `CreateSchema` documents — keyed by user, item and time, which is the field set that
/// dataset type requires.
fn avro_schema() -> String {
    json!({
        "type": "record",
        "name": "Interactions",
        "namespace": "com.amazonaws.personalize.schema",
        "fields": [
            {"name": "USER_ID", "type": "string"},
            {"name": "ITEM_ID", "type": "string"},
            {"name": "TIMESTAMP", "type": "long"},
        ],
        "version": "1.0",
    })
    .to_string()
}

/// `PUT /<bucket>` plus `PUT /<bucket>?policy` — the bucket the trail delivers its log files
/// into, carrying the bucket policy that lets CloudTrail write into it.
async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    // Outside the leader Region a create must name the Region it is made in
    // ("IllegalLocationConstraintException" otherwise), which is what this body carries.
    let configuration = format!(
        "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
         </CreateBucketConfiguration>"
    );
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{bucket}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("content-type", "application/xml")
        .header("authorization", authorization("s3"))
        .body(Bytes::from(configuration))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "setup: CreateBucket({bucket:?}) must succeed, got {} with {:?}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );

    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AWSCloudTrailWrite",
            "Effect": "Allow",
            "Principal": { "Service": "cloudtrail.amazonaws.com" },
            "Action": "s3:PutObject",
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
            "Condition": {
                "StringEquals": { "s3:x-amz-acl": "bucket-owner-full-control" },
            },
        }],
    })
    .to_string();
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{bucket}?policy"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("s3"))
        .body(Bytes::from(policy))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        (200..300).contains(&response.status().as_u16()),
        "setup: PutBucketPolicy({bucket:?}) must succeed, got {} with {:?}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );
}

/// Create a queue and hand back its url and ARN. Nothing may send to it yet: the grant is
/// written once the rule that delivers to it exists ([`admitting_rule`]), because it names that
/// rule's ARN.
async fn create_queue(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = sqs(router, name, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a QueueUrl for {name:?}, got {created}"))
        .to_string();
    let arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:{name}");
    (url, arn)
}

/// Let `rule_arn` — and only it — send to the queue at `url`: the resource policy a client
/// writes for an EventBridge target, naming the service principal the delivery is made as and
/// scoping it to the rule that makes it.
async fn admitting_rule(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    queue_arn: &str,
    rule_arn: &str,
) {
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "events.amazonaws.com" },
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
            "Condition": { "ArnEquals": { "aws:SourceArn": rule_arn } },
        }],
    });
    sqs(
        router,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": url, "Attributes": { "Policy": policy.to_string() } }),
    )
    .await;
}

/// Receive up to ten messages from `url`, draining them, as their parsed bodies — which for a
/// queue target carrying no input transformation is the whole event envelope.
async fn drained(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let answer = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    answer["Messages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .map(|message| {
                    let body = message["Body"].as_str().unwrap_or_default();
                    serde_json::from_str(body).unwrap_or_else(|error| {
                        panic!("case {case:?}: a delivered envelope is JSON ({error}): {body}")
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Look at `url` until it has handed back at least `wanted` envelopes, or
/// [`DELIVERY_DEADLINE`] has passed — whichever comes first, and then ONCE more. The CONDITION
/// is what is waited for; the deadline only bounds a wait that will never be satisfied.
///
/// The extra look is what lets a row read "exactly one envelope": a second envelope for the
/// same rule would arrive a moment after the first, so a drain that stopped at the one it was
/// waiting for could not tell one delivery from two.
async fn delivered(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    let mut seen = Vec::new();
    loop {
        seen.extend(drained(router, case, url).await);
        if seen.len() >= wanted || Instant::now() >= deadline {
            seen.extend(drained(router, case, url).await);
            return seen;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One rule this suite installs: the event name its pattern pins, whether that pattern also
/// pins a PARAMETER of the recorded call, and whether a call of that name is made.
struct Row {
    case: &'static str,
    event_name: &'static str,
    /// Whether the rule's pattern also matches `detail.requestParameters.name` by prefix.
    matches_the_name_prefix: bool,
    expects_delivery: bool,
}

/// The rules, each on its own queue so what arrived at one is never read as another's.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the create of a schema",
            event_name: "CreateSchema",
            matches_the_name_prefix: true,
            expects_delivery: true,
        },
        Row {
            case: "the create of a dataset group",
            event_name: "CreateDatasetGroup",
            matches_the_name_prefix: true,
            expects_delivery: true,
        },
        Row {
            case: "an operation of the same service that nothing called",
            event_name: "DeleteSchema",
            matches_the_name_prefix: false,
            expects_delivery: false,
        },
    ]
}

#[tokio::test]
async fn an_amazon_personalize_call_reaches_the_rule_written_over_its_control_plane() {
    let router = router();

    // A trail of the account, logging this Region's management events: the default event
    // selector of a created trail already admits them, so nothing else is configured.
    create_bucket(&router, "cloudtrail-personalize-fan-out-trail").await;
    cloudtrail(
        &router,
        "setup",
        "CreateTrail",
        &json!({
            "Name": "cloudtrail-personalize-fan-out",
            "S3BucketName": "cloudtrail-personalize-fan-out-trail",
        }),
    )
    .await;
    cloudtrail(
        &router,
        "setup",
        "StartLogging",
        &json!({ "Name": "cloudtrail-personalize-fan-out" }),
    )
    .await;
    let status = cloudtrail(
        &router,
        "setup",
        "GetTrailStatus",
        &json!({ "Name": "cloudtrail-personalize-fan-out" }),
    )
    .await;
    assert_eq!(
        status["IsLogging"],
        json!(true),
        "setup: the trail must be logging, got {status}"
    );

    // One rule per row, each on its own queue, all on the DEFAULT bus — the only bus an
    // AWS-published event reaches. The target carries no input transformation, so what a
    // consumer reads is the whole envelope.
    let rows = rows();
    let mut queues = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let name = format!("cloudtrail-personalize-fan-out-sink-{index}");
        let (url, queue_arn) = create_queue(&router, &name).await;
        let rule = format!("cloudtrail-personalize-fan-out-rule-{index}");
        let mut detail = json!({
            "eventSource": [RECORD_SOURCE],
            "eventName": [row.event_name],
        });
        if row.matches_the_name_prefix {
            detail["requestParameters"] = json!({ "name": [{ "prefix": RUN_PREFIX }] });
        }
        let pattern = json!({
            "source": [EVENT_SOURCE],
            "detail-type": [API_CALL_DETAIL_TYPE],
            "detail": detail,
        });
        let created = events(
            &router,
            row.case,
            "PutRule",
            &json!({ "Name": rule, "EventPattern": pattern.to_string() }),
        )
        .await;
        let rule_arn = created["RuleArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: expected a RuleArn for {rule:?}, got {created}"))
            .to_string();
        let put = events(
            &router,
            row.case,
            "PutTargets",
            &json!({ "Rule": rule, "Targets": [{ "Id": "sink", "Arn": queue_arn }] }),
        )
        .await;
        assert_eq!(
            put["FailedEntryCount"],
            json!(0),
            "case {:?}: the target must be installed, got {put}",
            row.case
        );
        admitting_rule(&router, row.case, &url, &queue_arn, &rule_arn).await;
        queues.push(url);
    }

    // The two calls the rows are about. The delete the third row names is never made.
    let schema_name = format!("{RUN_PREFIX}-schema");
    let document = avro_schema();
    let created_schema = personalize(
        &router,
        "the schema create",
        "CreateSchema",
        &json!({ "name": schema_name, "schema": document }),
    )
    .await;
    let schema_arn = created_schema["schemaArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a schemaArn, got {created_schema}"))
        .to_string();
    let group_name = format!("{RUN_PREFIX}-group");
    let created_group = personalize(
        &router,
        "the dataset-group create",
        "CreateDatasetGroup",
        &json!({ "name": group_name }),
    )
    .await;
    let group_arn = created_group["datasetGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a datasetGroupArn, got {created_group}"))
        .to_string();

    // The rows expecting a delivery are read first: once each of them has its envelope, the
    // whole fan-out has run, so the row that must stay empty is read after it would have
    // arrived rather than before.
    let mut arrived: Vec<Vec<Value>> = Vec::new();
    for (row, url) in rows.iter().zip(queues.iter()) {
        let wanted = usize::from(row.expects_delivery);
        arrived.push(delivered(&router, row.case, url, wanted).await);
    }

    for ((row, url), delivery) in rows.iter().zip(queues.iter()).zip(arrived.iter()) {
        let case = row.case;
        if !row.expects_delivery {
            assert!(
                delivery.is_empty(),
                "case {case:?}: expected no delivery on {url}, got {delivery:?}"
            );
            continue;
        }
        assert_eq!(
            delivery.len(),
            1,
            "case {case:?}: expected exactly one delivered envelope, got {delivery:?}"
        );
        let envelope = &delivery[0];
        for (member, expected) in [
            ("source", json!(EVENT_SOURCE)),
            ("detail-type", json!(API_CALL_DETAIL_TYPE)),
            ("version", json!("0")),
            ("account", json!(ACCOUNT)),
            ("region", json!(REGION)),
            ("resources", json!([])),
        ] {
            assert_eq!(
                envelope[member], expected,
                "case {case:?}: expected {member} {expected}, got {envelope}"
            );
        }
        assert!(
            envelope["id"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: expected a non-empty envelope id, got {envelope}"
        );
        assert!(
            envelope["time"]
                .as_str()
                .is_some_and(|at| at.ends_with('Z')),
            "case {case:?}: expected a Z-suffixed envelope time, got {envelope}"
        );
        let detail = &envelope["detail"];
        for (member, expected) in [
            ("eventSource", json!(RECORD_SOURCE)),
            ("eventName", json!(row.event_name)),
            ("awsRegion", json!(REGION)),
            ("recipientAccountId", json!(ACCOUNT)),
            ("readOnly", json!(false)),
            ("eventCategory", json!("Management")),
            ("eventType", json!("AwsApiCall")),
            ("managementEvent", json!(true)),
        ] {
            assert_eq!(
                detail[member], expected,
                "case {case:?}: expected detail.{member} {expected}, got {detail}"
            );
        }
        assert!(
            detail["eventID"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: expected a non-empty detail.eventID, got {detail}"
        );
        assert!(
            detail["sourceIPAddress"]
                .as_str()
                .is_some_and(|address| !address.is_empty()),
            "case {case:?}: expected a non-empty detail.sourceIPAddress, got {detail}"
        );
        assert_eq!(
            detail["userIdentity"]["accountId"],
            json!(ACCOUNT),
            "case {case:?}: expected detail.userIdentity.accountId {ACCOUNT:?}, got {detail}"
        );
        assert!(
            detail.get("errorCode").is_none_or(Value::is_null),
            "case {case:?}: an accepted call carries no errorCode, got {detail}"
        );
        assert!(
            detail["requestParameters"]["name"]
                .as_str()
                .is_some_and(|name| name.starts_with(RUN_PREFIX)),
            "case {case:?}: the record must carry the name the call was dispatched with, got \
             {detail}"
        );
    }

    // What each CREATE answered, as its own record reports it: the ARN Amazon Personalize
    // handed out, which is what a consumer of the fan-out correlates the call with.
    for (case, delivery, member, expected) in [
        (
            "the create of a schema",
            &arrived[0][0],
            "schemaArn",
            &schema_arn,
        ),
        (
            "the create of a dataset group",
            &arrived[1][0],
            "datasetGroupArn",
            &group_arn,
        ),
    ] {
        let answered = &delivery["detail"]["responseElements"];
        assert_eq!(
            answered[member],
            json!(expected),
            "case {case:?}: expected responseElements.{member} {expected:?}, got {answered}"
        );
    }

    // The schema create's record carries the document the call submitted, which is the other
    // parameter its request held.
    let submitted = &arrived[0][0]["detail"]["requestParameters"]["schema"];
    assert_eq!(
        submitted,
        &json!(&document),
        "expected the schema create's requestParameters.schema to be the document submitted, got \
         {submitted}"
    );
}
