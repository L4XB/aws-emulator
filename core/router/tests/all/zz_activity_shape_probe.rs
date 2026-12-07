// SPDX-License-Identifier: CC0-1.0

//! PROBE: an account that AUDITS one activity's data plane through a trail, over the WHOLE
//! assembled emulator — every service the router mounts, the way the production binary
//! mounts them.
//!
//! RULE: a worker's poll of an activity is a `Data`-category event of that activity, so a
//! trail whose advanced event selector names the `Data` category, the activity resource type
//! and ONE activity's ARN writes a log object under its own key prefix for a poll of that
//! activity and writes nothing for a poll of another. The record inside those objects is
//! asserted member for member by the suite that can read them
//! (`services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/tests/all/trail_log_file_delivery_of_activity_data_events.rs`);
//! what this probe adds is the ASSEMBLED path: CloudTrail, Step Functions, IAM and the
//! object store answering one another through the production router.
//!
//! Assembling the router costs stack, and the whole flow runs over it: the bucket and its
//! policy, the role a state machine runs as, the activities, the trail, the executions that
//! queue the work, the workers that claim it, and the listing of what the trail delivered.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// The Region every call below is signed for, which is the Region the trail is homed in and
/// so the Region its log objects land under.
const REGION: &str = "us-east-1";

/// The Step Functions service principal a state machine's role trusts.
const STATES_PRINCIPAL: &str = "states.amazonaws.com";

/// The CloudTrail service principal the log bucket's policy grants the delivery to.
const CLOUDTRAIL_PRINCIPAL: &str = "cloudtrail.amazonaws.com";

/// IAM's `Version` query parameter.
const IAM_API_VERSION: &str = "2010-05-08";

/// CloudTrail's `X-Amz-Target` prefix: this service's model declares the fully qualified
/// Coral name, so the prefix carries dots of its own.
const CLOUDTRAIL_TARGET_PREFIX: &str = "com.amazonaws.cloudtrail.v20131101.CloudTrail_20131101.";

/// The `eventCategory` of a data event, and the resource type an activity is named by in a
/// selector's `resources.type` field.
const DATA_CATEGORY: &str = "Data";
const ACTIVITY_TYPE: &str = "AWS::StepFunctions::Activity";

/// The bucket the trail delivers into, the trail, and the key prefix its objects land under.
const BUCKET: &str = "activity-audit-probe-logs";
const TRAIL: &str = "activity-audit-probe-trail";
const KEY_PREFIX: &str = "obs/activity";

/// The segments of a delivered log object's key, and what its name ends with.
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";
const LOG_FILE_SUFFIX: &str = ".json.gz";

/// One answer as its caller reads it.
struct Answer {
    status: u16,
    body: Bytes,
}

impl Answer {
    /// The body parsed as JSON, or `Null` for an empty one.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&self.body).unwrap_or(Value::Null)
        }
    }

    /// The body as text, for the XML answers of the object store.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    router.set_request_authentication(false);
    router
}

fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One request to `service`'s regional endpoint, signed for that service.
async fn send(
    router: &MultiServiceRouter,
    service: &str,
    method: &str,
    path: &str,
    content_type: &str,
    headers: &[(&str, String)],
    body: Vec<u8>,
) -> Answer {
    let host = format!("{service}.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("authorization", authorization(service))
        .header("content-type", content_type);
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let request = request
        .body(Bytes::from(body))
        .expect("the probe request is well formed");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: response.into_body(),
    }
}

/// One `X-Amz-Target` RPC call of an `awsJson` service.
async fn rpc(
    router: &MultiServiceRouter,
    service: &str,
    json_version: &str,
    target: &str,
    body: &Value,
) -> Answer {
    send(
        router,
        service,
        "POST",
        "/",
        &format!("application/x-amz-json-{json_version}"),
        &[("x-amz-target", target.to_string())],
        body.to_string().into_bytes(),
    )
    .await
}

/// One Step Functions call, whatever it answers.
async fn sfn(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    rpc(
        router,
        "states",
        "1.0",
        &format!("AWSStepFunctions.{operation}"),
        body,
    )
    .await
}

/// One Step Functions call that has to be served.
async fn sfn_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let answer = sfn(router, operation, body).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: Step Functions {operation} must answer 200, got {} with {}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// One CloudTrail call that has to be served.
async fn cloudtrail_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let answer = rpc(
        router,
        "cloudtrail",
        "1.1",
        &format!("{CLOUDTRAIL_TARGET_PREFIX}{operation}"),
        body,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: CloudTrail {operation} must answer 200, got {} with {}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// One Amazon S3 request, path-style.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: Vec<u8>) -> Answer {
    send(router, "s3", method, path, "application/xml", &[], body).await
}

/// One IAM Query call, answering the document it replied with.
async fn iam(router: &MultiServiceRouter, action: &str, members: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
    for (name, value) in members {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    send(
        router,
        "iam",
        "POST",
        "/",
        "application/x-www-form-urlencoded",
        &[],
        body.into_bytes(),
    )
    .await
    .text()
}

/// The text `body` holds at `pointer`, or `""` for a body that holds none.
fn text(body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The account every ARN of this emulator carries.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The trail's whole delivery area under the key prefix it was created with, which is where
/// a consumer of the trail looks for its objects.
fn delivery_prefix() -> String {
    format!(
        "{KEY_PREFIX}/{LOG_FILE_ROOT_SEGMENT}/{}/{LOG_FILE_SERVICE_SEGMENT}/",
        account()
    )
}

/// A role the Step Functions service principal may assume, as a client creates one for a
/// state machine.
async fn given_role(router: &MultiServiceRouter, name: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": STATES_PRINCIPAL},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = iam(
        router,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    let arn = element(&created, "Arn");
    assert!(
        arn.starts_with("arn:aws:iam:"),
        "setup: CreateRole({name}) must answer the role's ARN, got {created}"
    );
    arn
}

/// The bucket the trail delivers into, with the policy that lets CloudTrail write into it.
async fn given_log_bucket(router: &MultiServiceRouter) {
    let created = s3(router, "PUT", &format!("/{BUCKET}"), Vec::new()).await;
    assert_eq!(
        created.status,
        200,
        "setup: CreateBucket({BUCKET}) must succeed, got {} with {}",
        created.status,
        created.text()
    );
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "AWSCloudTrailAclCheck",
                "Effect": "Allow",
                "Principal": {"Service": CLOUDTRAIL_PRINCIPAL},
                "Action": "s3:GetBucketAcl",
                "Resource": format!("arn:aws:s3:::{BUCKET}"),
            },
            {
                "Sid": "AWSCloudTrailWrite",
                "Effect": "Allow",
                "Principal": {"Service": CLOUDTRAIL_PRINCIPAL},
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
            },
        ],
    })
    .to_string();
    let policied = s3(
        router,
        "PUT",
        &format!("/{BUCKET}?policy"),
        policy.into_bytes(),
    )
    .await;
    assert!(
        (200..300).contains(&policied.status),
        "setup: PutBucketPolicy({BUCKET}) must succeed, got {} with {}",
        policied.status,
        policied.text()
    );
}

/// Create an activity and answer the ARN Step Functions minted for it.
async fn given_activity(router: &MultiServiceRouter, name: &str) -> String {
    let created = sfn_ok(router, "setup", "CreateActivity", &json!({"name": name})).await;
    let arn = text(&created, "/activityArn");
    assert!(
        !arn.is_empty(),
        "setup: CreateActivity({name}) must answer an activityArn, got {created}"
    );
    arn
}

/// Create a STANDARD state machine whose only state is a `Task` on `activity_arn`: entering
/// that state is what queues a task for a worker to claim.
async fn given_machine(
    router: &MultiServiceRouter,
    name: &str,
    activity_arn: &str,
    role_arn: &str,
) -> String {
    let definition = json!({
        "StartAt": "Work",
        "States": {"Work": {"Type": "Task", "Resource": activity_arn, "End": true}},
    })
    .to_string();
    let created = sfn_ok(
        router,
        "setup",
        "CreateStateMachine",
        &json!({
            "name": name,
            "definition": definition,
            "roleArn": role_arn,
            "type": "STANDARD",
        }),
    )
    .await;
    let arn = text(&created, "/stateMachineArn");
    assert!(
        !arn.is_empty(),
        "setup: CreateStateMachine({name}) must answer a stateMachineArn, got {created}"
    );
    arn
}

/// Point the trail at the log bucket, give it the advanced event selector that names ONE
/// activity's data events, and start it logging.
async fn given_logging_trail(router: &MultiServiceRouter, activity_arn: &str) {
    cloudtrail_ok(
        router,
        "setup",
        "CreateTrail",
        &json!({
            "Name": TRAIL,
            "S3BucketName": BUCKET,
            "S3KeyPrefix": KEY_PREFIX,
            "IsMultiRegionTrail": false,
            "IncludeGlobalServiceEvents": false,
        }),
    )
    .await;
    let selectors = json!([{
        "Name": "one-activity",
        "FieldSelectors": [
            {"Field": "eventCategory", "Equals": [DATA_CATEGORY]},
            {"Field": "resources.type", "Equals": [ACTIVITY_TYPE]},
            {"Field": "resources.ARN", "Equals": [activity_arn]},
        ],
    }]);
    let configured = cloudtrail_ok(
        router,
        "setup",
        "PutEventSelectors",
        &json!({"TrailName": TRAIL, "AdvancedEventSelectors": selectors}),
    )
    .await;
    assert_eq!(
        configured.get("AdvancedEventSelectors"),
        Some(&selectors),
        "setup: expected the selector echoed back unchanged, got {configured}"
    );
    cloudtrail_ok(router, "setup", "StartLogging", &json!({"Name": TRAIL})).await;
    let status = cloudtrail_ok(router, "setup", "GetTrailStatus", &json!({"Name": TRAIL})).await;
    assert_eq!(
        status.get("IsLogging"),
        Some(&json!(true)),
        "setup: expected the trail to report itself logging, got {status}"
    );
    assert!(
        status.get("LatestDeliveryError").is_none_or(Value::is_null),
        "setup: a logging trail reports no delivery error, got {status}"
    );
}

/// Start one execution of `machine_arn`, which queues one task under the activity its `Task`
/// state names.
async fn started(router: &MultiServiceRouter, case: &str, machine_arn: &str, name: &str) {
    sfn_ok(
        router,
        case,
        "StartExecution",
        &json!({"stateMachineArn": machine_arn, "name": name}),
    )
    .await;
}

/// Claim the task queued under `activity_arn` for a worker.
///
/// `GetActivityTask` is itself the wait — "this initiates a long poll, where the service
/// holds the HTTP connection open and responds as soon as a task becomes available" — so
/// nothing here sleeps or bounds the wait: the one call waits for the CONDITION.
async fn claimed(router: &MultiServiceRouter, case: &str, activity_arn: &str) {
    let claimed = sfn_ok(
        router,
        case,
        "GetActivityTask",
        &json!({"activityArn": activity_arn, "workerName": "audit-probe-worker"}),
    )
    .await;
    assert!(
        !text(&claimed, "/taskToken").is_empty(),
        "case {case:?}: expected the queued task of {activity_arn} handed to the worker, got \
         {claimed}"
    );
}

/// Every object key the log bucket holds under the trail's delivery area, as `ListObjectsV2`
/// reports them.
async fn delivered_keys(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let path = format!(
        "/{BUCKET}?list-type=2&prefix={}",
        form_encode(&delivery_prefix())
    );
    let listed = s3(router, "GET", &path, Vec::new()).await;
    assert_eq!(
        listed.status,
        200,
        "case {case:?}: the log bucket must be listable, got {} with {}",
        listed.status,
        listed.text()
    );
    let listing = listed.text();
    let mut keys: Vec<String> = listing
        .split("<Key>")
        .skip(1)
        .filter_map(|tail| tail.split("</Key>").next())
        .map(str::to_string)
        .collect();
    keys.sort();
    keys
}

/// PROBE: the trail delivers a log object for a poll of the activity its selector names, and
/// none for a poll of an activity it does not name.
#[tokio::test]
async fn a_trail_scoped_to_one_activity_delivers_that_activitys_polls_alone() {
    let router = router();
    let role = given_role(&router, "activity-audit-probe-role").await;
    let picked = given_activity(&router, "activity-audit-probe-picked").await;
    let ignored = given_activity(&router, "activity-audit-probe-ignored").await;
    let picked_machine = given_machine(
        &router,
        "activity-audit-probe-picked",
        &picked,
        &role,
    )
    .await;
    let ignored_machine = given_machine(
        &router,
        "activity-audit-probe-ignored",
        &ignored,
        &role,
    )
    .await;
    given_log_bucket(&router).await;
    given_logging_trail(&router, &picked).await;

    // Nothing has been polled yet, so the trail has delivered nothing.
    let before = delivered_keys(&router, "before any poll").await;
    assert!(
        before.is_empty(),
        "case \"before any poll\": expected an empty delivery area, got {before:?}"
    );

    // The poll of the activity the selector NAMES: one object, laid out as a CloudTrail log
    // file of this trail.
    started(&router, "the picked activity", &picked_machine, "picked-run").await;
    claimed(&router, "the picked activity", &picked).await;
    let after_picked = delivered_keys(&router, "the picked activity").await;
    assert_eq!(
        after_picked.len(),
        1,
        "case \"the picked activity\": expected the poll delivered as one log object, got \
         {after_picked:?}"
    );
    let key = &after_picked[0];
    assert!(
        key.starts_with(&format!("{}{REGION}/", delivery_prefix()))
            && key.ends_with(LOG_FILE_SUFFIX),
        "case \"the picked activity\": expected a log file under the trail's own prefix, got \
         {key:?}"
    );

    // The poll of the OTHER activity, which that selector does not name: nothing further.
    started(
        &router,
        "the ignored activity",
        &ignored_machine,
        "ignored-run",
    )
    .await;
    claimed(&router, "the ignored activity", &ignored).await;
    let after_ignored = delivered_keys(&router, "the ignored activity").await;
    assert_eq!(
        after_ignored, after_picked,
        "case \"the ignored activity\": expected no further log object for an activity the \
         selector does not name, got {after_ignored:?}"
    );
}
