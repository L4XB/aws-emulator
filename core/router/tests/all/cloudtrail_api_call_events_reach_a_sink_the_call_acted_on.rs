// SPDX-License-Identifier: CC0-1.0

//! The management-event fan-out delivered to a sink that is ITSELF the resource the recorded
//! call acted on, beside one that is not.
//!
//! RULE: while a trail of the Region is logging management events of a call's read/write
//! class, every control-plane call the account serves is published onto that Region's DEFAULT
//! event bus with `source` `aws.<endpoint-prefix>` of the serving service, `detail-type`
//! `AWS API Call via CloudTrail` and the CloudTrail record of the call as `detail`, and the
//! rules that receive it are decided by their patterns ALONE — the resource the call named is
//! no part of that decision, so a rule whose target queue is the very queue the call acted on
//! is handed the envelope exactly as a rule pointing anywhere else is.
//!
//! That wiring is what a consumer proving the channel live with a control write of its own
//! builds: it tags the queue it then long-polls, so the queue is at once the subject of the
//! audited call and the sink of the rule that matches it. The sibling suites drive the
//! channel with sinks no call touches (`all/cloudtrail_dynamodb_api_call_events` spans the
//! envelope fields a pattern may pin and the call classes published at all,
//! `all/cloudtrail_api_call_events_on_a_started_emulator` the same fan-out on the STARTED
//! binary over TLS, `all/zz_dynamodb_api_call_probe` which bus of the Region carries it); the
//! self-addressed sink, and the two-write eventName partition read off it, are this suite's
//! subject.
//!
//! Only a cross-service suite can pin it: the events are published by the services that
//! SERVED the calls (Amazon SQS and Amazon DynamoDB over awsJson1_0), the delivery decision
//! belongs to CloudTrail (awsJson1_1), the match and the hand-over to EventBridge
//! (awsJson1_1), and what arrived is read back from Amazon SQS.
//!
//! The rows span what the rule generalises over: whether the sink is the queue the matched
//! call acted on or another queue entirely, which service served the call, and the event NAME
//! a pattern pins (two writes of one service, each reaching only its own rule).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call of this suite is served in, and the Region the trail is homed in:
/// the partition's leader Region, where a trail created with `IncludeGlobalServiceEvents`
/// false still logs the REGIONAL calls served in it.
const REGION: &str = "us-east-1";

/// The account every emulated resource belongs to (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The `detail-type` CloudTrail's management-event fan-out carries. Spelled out here rather
/// than imported from a service crate, so a wrong constant in the implementation cannot make
/// this suite pass.
const API_CALL_DETAIL_TYPE: &str = "AWS API Call via CloudTrail";

/// The `source` and the record `eventSource` of each service whose calls are published here.
const SQS_EVENT_SOURCE: &str = "aws.sqs";
const SQS_RECORD_SOURCE: &str = "sqs.amazonaws.com";
const DYNAMODB_EVENT_SOURCE: &str = "aws.dynamodb";
const DYNAMODB_RECORD_SOURCE: &str = "dynamodb.amazonaws.com";

/// The table the two DynamoDB control-plane writes below create and delete.
const TABLE: &str = "self-addressed-sink-subject";

/// The trail of this suite and the bucket it delivers its log files into.
const TRAIL: &str = "self-addressed-sink";
const BUCKET: &str = "self-addressed-sink-trail";

/// How long a delivery, or a table's own transition, is waited for. Generous: every wait is
/// on the CONDITION, and this only bounds one that can never be satisfied.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(120);

/// How long between two looks at a queue, or at the table's status, while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The services this fan-out runs through, over ONE shared engine, as the emulator mounts
/// them. Amazon S3 is mounted beside them because a trail's destination bucket is resolved
/// in the account's object store.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // Signing is not the subject here, so requests are unauthenticated; the credential scope
    // is still carried, because it is what names the Region.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` whose credential scope names `service` and [`REGION`], which is
/// what routes the request and what names the Region it was signed for. The signature is
/// never checked here.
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

/// An EventBridge call (`awsJson1_1`) that must answer 200.
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(router, "events", "AWSEvents", "1.1", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EventBridge {operation}, got {status} with {parsed}"
    );
    parsed
}

/// An Amazon SQS call (`awsJson1_0`) that must answer 200.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(router, "sqs", "AmazonSQS", "1.0", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon SQS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// An Amazon DynamoDB call (`awsJson1_0`) that must answer 200.
async fn dynamodb(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(
        router,
        "dynamodb",
        "DynamoDB_20120810",
        "1.0",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon DynamoDB {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// A CloudTrail call (`awsJson1_1`) that must answer 200.
async fn cloudtrail(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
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

/// `PUT /<bucket>` plus `PUT /<bucket>?policy` — the destination bucket, carrying the policy
/// CloudTrail documents for one: `s3:GetBucketAcl` on the bucket itself and `s3:PutObject`
/// under `AWSLogs/<account-id>/` for a write that is owner-granting.
async fn create_bucket(router: &MultiServiceRouter) {
    // Created in the leader Region, where a create carries no location constraint at all.
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{BUCKET}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "setup: CreateBucket({BUCKET:?}) must succeed, got {} with {:?}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );

    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "AWSCloudTrailAclCheck",
                "Effect": "Allow",
                "Principal": { "Service": "cloudtrail.amazonaws.com" },
                "Action": "s3:GetBucketAcl",
                "Resource": format!("arn:aws:s3:::{BUCKET}"),
            },
            {
                "Sid": "AWSCloudTrailWrite",
                "Effect": "Allow",
                "Principal": { "Service": "cloudtrail.amazonaws.com" },
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{BUCKET}/AWSLogs/{ACCOUNT}/*"),
                "Condition": {
                    "StringEquals": { "s3:x-amz-acl": "bucket-owner-full-control" },
                },
            },
        ],
    })
    .to_string();
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("/{BUCKET}?policy"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("s3"))
        .body(Bytes::from(policy))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        (200..300).contains(&response.status().as_u16()),
        "setup: PutBucketPolicy({BUCKET:?}) must succeed, got {} with {:?}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );
}

/// Create a queue and hand back its url and ARN.
async fn create_queue(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = sqs(router, name, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a QueueUrl for {name:?}, got {created}"))
        .to_string();
    let attributes = sqs(
        router,
        name,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a QueueArn for {name:?}, got {attributes}"))
        .to_string();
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
/// [`DELIVERY_DEADLINE`] has passed — whichever comes first, and then ONCE more, so a row can
/// read "exactly one envelope" rather than "at least one".
async fn delivered(router: &MultiServiceRouter, case: &str, url: &str, wanted: usize) -> Vec<Value> {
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

/// Look at the table's status until it reports `wanted`, or [`DELIVERY_DEADLINE`] has passed.
/// A create reaches `ACTIVE` on its own clock, so the CONDITION is what is waited for.
async fn table_status(router: &MultiServiceRouter, wanted: &str) -> String {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let described = dynamodb(router, "setup", "DescribeTable", &json!({ "TableName": TABLE })).await;
        let status = described["Table"]["TableStatus"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if status == wanted || Instant::now() >= deadline {
            return status;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One rule this suite installs: the pattern it matches with, and the `source` and `eventName`
/// of the ONE record that must reach it.
struct Row {
    case: &'static str,
    /// Whether this row's sink is the queue the matched call acts on.
    self_addressed: bool,
    expects: (&'static str, &'static str),
}

/// The rows, each with its own queue, so what arrived at one is never read as another's.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the sink is the queue the matched call acted on",
            self_addressed: true,
            expects: (SQS_EVENT_SOURCE, "TagQueue"),
        },
        Row {
            case: "the sink is another queue than the one the matched call acted on",
            self_addressed: false,
            expects: (SQS_EVENT_SOURCE, "TagQueue"),
        },
        Row {
            case: "a control plane with no bus events of its own, pinned to its create",
            self_addressed: false,
            expects: (DYNAMODB_EVENT_SOURCE, "CreateTable"),
        },
        Row {
            case: "the near-miss rule of the same service, pinned to its delete",
            self_addressed: false,
            expects: (DYNAMODB_EVENT_SOURCE, "DeleteTable"),
        },
    ]
}

/// The pattern of a row: `source`, the fixed `detail-type`, the record's own `eventSource` and
/// the event NAME it pins — plus, for the two Amazon SQS rows, the queue the call must have
/// acted on, which is what tells the self-addressed row from the other.
fn pattern(row: &Row, subject_url: &str) -> Value {
    let (source, event_name) = row.expects;
    let record_source = if source == SQS_EVENT_SOURCE {
        SQS_RECORD_SOURCE
    } else {
        DYNAMODB_RECORD_SOURCE
    };
    let mut detail = json!({
        "eventSource": [record_source],
        "eventName": [event_name],
    });
    if source == SQS_EVENT_SOURCE {
        detail["requestParameters"] = json!({ "queueUrl": [subject_url] });
    }
    json!({
        "source": [source],
        "detail-type": [API_CALL_DETAIL_TYPE],
        "detail": detail,
    })
}

/// RULE: the rules an AWS-published management event reaches are decided by their patterns
/// alone, so a sink that is itself the resource the recorded call acted on receives its
/// envelope exactly as any other sink does.
#[tokio::test]
async fn a_management_event_reaches_a_sink_the_call_itself_acted_on() {
    let router = router();

    // A trail of the account, logging the WRITE management events of its own Region, created
    // and then addressed by its own ARN the way a client does.
    create_bucket(&router).await;
    let created = cloudtrail(
        &router,
        "setup",
        "CreateTrail",
        &json!({
            "Name": TRAIL,
            "S3BucketName": BUCKET,
            "IsMultiRegionTrail": false,
            "IncludeGlobalServiceEvents": false,
        }),
    )
    .await;
    let trail_arn = created["TrailARN"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a TrailARN, got {created}"))
        .to_string();
    cloudtrail(
        &router,
        "setup",
        "PutEventSelectors",
        &json!({
            "TrailName": &trail_arn,
            "EventSelectors": [{ "ReadWriteType": "WriteOnly", "IncludeManagementEvents": true }],
        }),
    )
    .await;
    cloudtrail(&router, "setup", "StartLogging", &json!({ "Name": &trail_arn })).await;
    let status = cloudtrail(
        &router,
        "setup",
        "GetTrailStatus",
        &json!({ "Name": &trail_arn }),
    )
    .await;
    assert_eq!(
        status["IsLogging"],
        json!(true),
        "setup: the trail must be logging, got {status}"
    );

    // The queue the SQS rows' control write acts on when the row is NOT self-addressed: a
    // queue no rule delivers to.
    let (subject_url, _) = create_queue(&router, "self-addressed-sink-subject-queue").await;

    // One rule per row, each on its own queue, all on the DEFAULT bus — the only bus an
    // AWS-published event reaches. The target carries no input transformation, so what a
    // consumer reads is the whole envelope.
    let rows = rows();
    let mut queues = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let name = format!("self-addressed-sink-{index}");
        let (url, queue_arn) = create_queue(&router, &name).await;
        // A self-addressed row's pattern names the sink itself as the queue the call acts on;
        // every other row names the queue above.
        let acted_on = if row.self_addressed { &url } else { &subject_url };
        let rule = format!("self-addressed-sink-rule-{index}");
        let put = events(
            &router,
            row.case,
            "PutRule",
            &json!({ "Name": &rule, "EventPattern": pattern(row, acted_on).to_string() }),
        )
        .await;
        let rule_arn = put["RuleArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: expected a RuleArn for {rule:?}, got {put}"))
            .to_string();
        let targeted = events(
            &router,
            row.case,
            "PutTargets",
            &json!({ "Rule": &rule, "Targets": [{ "Id": "sink", "Arn": &queue_arn }] }),
        )
        .await;
        assert_eq!(
            targeted["FailedEntryCount"],
            json!(0),
            "case {:?}: the target must be installed, got {targeted}",
            row.case
        );
        admitting_rule(&router, row.case, &url, &queue_arn, &rule_arn).await;
        queues.push(url);
    }

    // The control writes of the two Amazon SQS rows: the first tags the SINK of its own rule,
    // the second a queue no rule delivers to.
    sqs(
        &router,
        rows[0].case,
        "TagQueue",
        &json!({ "QueueUrl": &queues[0], "Tags": { "owner": "api-call-events" } }),
    )
    .await;
    sqs(
        &router,
        rows[1].case,
        "TagQueue",
        &json!({ "QueueUrl": &subject_url, "Tags": { "owner": "api-call-events" } }),
    )
    .await;

    // Then the two control-plane writes of the service with no bus events of its own.
    dynamodb(
        &router,
        "subject",
        "CreateTable",
        &json!({
            "TableName": TABLE,
            "AttributeDefinitions": [{ "AttributeName": "pk", "AttributeType": "S" }],
            "KeySchema": [{ "AttributeName": "pk", "KeyType": "HASH" }],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    let active = table_status(&router, "ACTIVE").await;
    assert_eq!(
        active, "ACTIVE",
        "setup: the table must reach ACTIVE, got {active:?}"
    );
    dynamodb(&router, "subject", "DeleteTable", &json!({ "TableName": TABLE })).await;

    let mut arrived = Vec::new();
    for (row, url) in rows.iter().zip(queues.iter()) {
        arrived.push(delivered(&router, row.case, url, 1).await);
    }

    for ((row, url), delivery) in rows.iter().zip(queues.iter()).zip(arrived.iter()) {
        let case = row.case;
        let (source, event_name) = row.expects;
        // Exactly ONE envelope per sink: the near-miss rule of the same service holds none of
        // the other's event name, and a self-addressed sink holds its own envelope and no
        // second one for anything else the account served.
        assert_eq!(
            delivery.len(),
            1,
            "case {case:?}: expected exactly one delivered envelope on {url}, got {delivery:?}"
        );
        let envelope = &delivery[0];
        let record_source = if source == SQS_EVENT_SOURCE {
            SQS_RECORD_SOURCE
        } else {
            DYNAMODB_RECORD_SOURCE
        };
        for (pointer, expected) in [
            ("/source", json!(source)),
            ("/detail-type", json!(API_CALL_DETAIL_TYPE)),
            ("/account", json!(ACCOUNT)),
            ("/region", json!(REGION)),
            ("/detail/eventSource", json!(record_source)),
            ("/detail/eventName", json!(event_name)),
            ("/detail/awsRegion", json!(REGION)),
            ("/detail/recipientAccountId", json!(ACCOUNT)),
            ("/detail/readOnly", json!(false)),
            ("/detail/eventCategory", json!("Management")),
        ] {
            let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} to be {expected}, got {actual} in {envelope}"
            );
        }
        // The parameters the call was dispatched with: the queue each control write acted on,
        // and the table each DynamoDB write named.
        let expected_parameters = if source == SQS_EVENT_SOURCE {
            let acted_on = if row.self_addressed {
                url.clone()
            } else {
                subject_url.clone()
            };
            ("/detail/requestParameters/queueUrl", json!(acted_on))
        } else {
            ("/detail/requestParameters/tableName", json!(TABLE))
        };
        let (pointer, expected) = expected_parameters;
        let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {pointer} to be {expected}, got {actual} in {envelope}"
        );
    }
}
