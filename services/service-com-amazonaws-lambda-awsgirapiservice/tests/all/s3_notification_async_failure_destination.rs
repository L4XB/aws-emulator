// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the invocation RECORD an asynchronous event earns when the event came
//! from an Amazon S3 OBJECT NOTIFICATION — Amazon S3 and Lambda on ONE engine, so the write a
//! client makes is what invokes the function and the record is read off the bucket where a
//! client reads it.
//!
//! RULE: an asynchronous-invocation configuration is a property of the function at a
//! qualifier, so the destination its `DestinationConfig$OnFailure` names is written for every
//! event that reaches that function asynchronously, whatever queued it: a push source that
//! invokes the function asynchronously — an Amazon S3 notification is one, invoked as
//! `InvocationType=Event` — queues the same event on the same queue a direct asynchronous
//! `Invoke` does, so the record of an event the handler failed on reaches the configured
//! destination the same way. A bucket destination takes that record as ONE OBJECT under
//! `aws/lambda/async/<function name>/`, written as the function's own EXECUTION ROLE, and an
//! event the handler returned for leaves nothing there.
//!
//! The rows differ along what the rule generalises over: what the handler did with the object
//! the notification was about, how many attempts the event is allowed before Lambda gives up
//! on it, and whether the destination bucket is the very bucket the notification came from.
//!
//! Nothing here waits a span of its own: every wait looks again until what it waits for is
//! there or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::async_retry_backoff_interval::make_next_attempt_due;
use crate::function_lifecycle::make_activation_due;
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction`, `AddPermission` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PutFunctionEventInvokeConfig` is bound.
const EVENT_INVOKE_CONFIG_URI: &str = "/2019-09-25/functions";

/// The Region every call below is made in.
///
/// NOT this emulator's default Region, deliberately: an Amazon S3 bucket's ARN names no
/// Region at all, so the Region the record's own write is made in has to come from the
/// invocation that earned the record rather than from a default that happens to agree with it.
const REGION: &str = "us-west-2";

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The runtime the function is created with, and the handler its package exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The service principal Amazon S3 invokes a notification's function as, and the action that
/// invocation performs — the grant without which no notification reaches the function.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
/// See [`S3_PRINCIPAL`].
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The fixed path the key of an asynchronous invocation's record begins with inside the
/// destination bucket.
const RECORD_KEY_ROOT: &str = "aws/lambda/async";

/// The `requestContext.condition` of a record of an event whose attempts are spent.
const CONDITION_RETRIES_EXHAUSTED: &str = "RetriesExhausted";

/// The `FunctionError` an invocation whose handler raised reports.
const FUNCTION_ERROR_UNHANDLED: &str = "Unhandled";

/// The marker in an object's KEY that the handler refuses the object for. Nothing in the
/// emulator reads it: it is read by the handler, out of the event's own record.
const POISON: &str = "poison";

/// How long a row waits for work the CLOCK owes: the notification being delivered, the attempt
/// being made, and the record that follows it.
///
/// A ceiling on PATIENCE, never a span anything counts on.
const BUDGET: Duration = Duration::from_secs(120);

/// How long between two looks while waiting.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long a row keeps looking at a destination that is owed nothing before it accepts that
/// nothing was written there.
const QUIET_WINDOW: Duration = Duration::from_secs(3);

/// The handler the function runs: it reads the key of each record of the notification it was
/// handed and RAISES for a key carrying [`POISON`], so a refused object is one it was really
/// handed.
fn handler_source() -> String {
    format!(
        r#"
MARKER = "{POISON}"


def lambda_handler(event, context):
    keys = [record["s3"]["object"]["key"] for record in event["Records"]]
    for key in keys:
        if MARKER in key:
            raise RuntimeError("the handler cannot process " + key)
    return {{"handled": keys}}
"#
    )
}

/// What a dispatched request answered.
struct Answer {
    status: u16,
    body: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

/// Amazon S3 and Lambda on ONE engine, beside the IAM and AWS STS stores the function's
/// EXECUTION ROLE lives in — the shape `core/router/src/lib.rs` mounts them in. The record is
/// written as that role's session, so the role has to be one this emulator really holds.
fn emulator(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// A SigV4 credential scope naming `signing_name`. Nothing in it is verified: the harness turns
/// request authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// One Lambda call, over its own restJson1 routes.
async fn lambda(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the request body serializes")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("lambda"))
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
    }
}

/// One PATH-STYLE Amazon S3 request, which is how the emulated object store is addressed.
async fn s3(router: &MultiServiceRouter, method: &str, uri: &str, body: Vec<u8>) -> Answer {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host.clone())
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
    }
}

/// One IAM call, in the `awsQuery` form that service's protocol binds.
async fn iam(router: &MultiServiceRouter, form: String) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(bytes::Bytes::from(form))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
    }
}

/// The text one XML element of a document carries.
fn element(document: &str, name: &str) -> Option<String> {
    let opening = format!("<{name}>");
    let closing = format!("</{name}>");
    let from = document.find(&opening)? + opening.len();
    let to = document[from..].find(&closing)? + from;
    Some(document[from..to].to_string())
}

/// A role TRUSTED BY LAMBDA, carrying one inline policy that allows the object write a
/// destination record is, and answers its ARN — the role the function runs as, so the record's
/// write is made as a session of a role this emulator really holds.
///
/// The documents are written compactly and free of the characters an
/// `application/x-www-form-urlencoded` body treats specially, so they need no encoding.
async fn given_execution_role(router: &MultiServiceRouter, name: &str) -> String {
    let trust = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"Service\":\"lambda.amazonaws.com\"},\
                 \"Action\":\"sts:AssumeRole\"}]}";
    let created = iam(
        router,
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={name}\
             &AssumeRolePolicyDocument={trust}"
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateRole {name:?} answered {} {}",
        created.status, created.body
    );
    let arn = element(&created.body, "Arn")
        .unwrap_or_else(|| panic!("CreateRole reports no <Arn>: {}", created.body));
    let document = "{\"Version\":\"2012-10-17\",\"Statement\":\
                    [{\"Effect\":\"Allow\",\"Action\":\"s3:PutObject\",\"Resource\":\"*\"}]}";
    let attached = iam(
        router,
        format!(
            "Action=PutRolePolicy&Version=2010-05-08&RoleName={name}\
             &PolicyName=object-writes&PolicyDocument={document}"
        ),
    )
    .await;
    assert_eq!(
        attached.status, 200,
        "PutRolePolicy for {name:?} answered {} {}",
        attached.status, attached.body
    );
    arn
}

/// A bucket of this account.
///
/// Outside the Region `CreateBucket` defaults to, the create has to STATE the Region the
/// bucket is to live in — "The unspecified location constraint is incompatible for the region
/// specific endpoint this request was sent to" — so every bucket here is a bucket of
/// [`REGION`], exactly as a client of that Region makes one.
async fn given_bucket(router: &MultiServiceRouter, bucket: &str) {
    let configuration = format!(
        "<CreateBucketConfiguration xmlns=\"{XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint>\
         </CreateBucketConfiguration>"
    );
    let created = s3(
        router,
        "PUT",
        &format!("/{bucket}"),
        configuration.into_bytes(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateBucket {bucket:?} answered {} {}",
        created.status, created.body
    );
}

/// The text every `<name>` element of an XML document carries, in the order they appear.
fn elements(document: &str, name: &str) -> Vec<String> {
    let opening = format!("<{name}>");
    let closing = format!("</{name}>");
    let mut found = Vec::new();
    let mut rest = document;
    while let Some(from) = rest.find(&opening) {
        let rest_of = &rest[from + opening.len()..];
        let Some(to) = rest_of.find(&closing) else {
            break;
        };
        found.push(rest_of[..to].to_string());
        rest = &rest_of[to + closing.len()..];
    }
    found
}

/// Every key the bucket holds under `prefix` right now, as `ListObjectsV2` reports them.
async fn listed_keys(router: &MultiServiceRouter, bucket: &str, prefix: &str) -> Vec<String> {
    let listed = s3(
        router,
        "GET",
        &format!("/{bucket}?list-type=2&prefix={prefix}"),
        Vec::new(),
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "ListObjectsV2 of {bucket:?} under {prefix:?} answered {} {}",
        listed.status, listed.body
    );
    elements(&listed.body, "Key")
}

/// The unqualified ARN of the function `name` names, which is what a notification
/// configuration carries.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// RULE: a notification-sourced asynchronous event that the handler failed on writes its
/// invocation record to the bucket the function's `OnFailure` destination names, and one the
/// handler returned for writes nothing there.
#[tokio::test]
async fn a_notification_sourced_failure_writes_its_record_to_the_destination_bucket() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    let source = "notify-source-objects";
    let records = "notify-async-records";
    let function = "notify-async-failures";

    given_bucket(&router, source).await;
    given_bucket(&router, records).await;
    let role = given_execution_role(&router, "notify-async-exec").await;

    let created = lambda(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": function,
            "Role": role,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 10,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&handler_source())),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "CreateFunction answered {} {}",
        created.status, created.body
    );
    make_activation_due(&engine);

    // The grant Amazon S3 reads before it records the configuration, and again before it
    // delivers: without it no notification reaches the function at all.
    let granted = lambda(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/policy"),
        &json!({
            "StatementId": "s3-invoke",
            "Action": INVOKE_ACTION,
            "Principal": S3_PRINCIPAL,
            "SourceArn": format!("arn:aws:s3:::{source}"),
        }),
    )
    .await;
    assert_eq!(
        granted.status, 201,
        "AddPermission answered {} {}",
        granted.status, granted.body
    );

    // The records of this function's failed asynchronous invocations go to the other bucket.
    let configured = lambda(
        &router,
        "PUT",
        &format!("{EVENT_INVOKE_CONFIG_URI}/{function}/event-invoke-config"),
        &json!({
            "MaximumRetryAttempts": 0,
            "DestinationConfig": {
                "OnFailure": { "Destination": format!("arn:aws:s3:::{records}") },
            },
        }),
    )
    .await;
    assert_eq!(
        configured.status, 200,
        "PutFunctionEventInvokeConfig answered {} {}",
        configured.status, configured.body
    );

    let notification = format!(
        "<NotificationConfiguration xmlns=\"{XMLNS}\"><CloudFunctionConfiguration>\
         <Id>async-records</Id><CloudFunction>{arn}</CloudFunction>\
         <Event>s3:ObjectCreated:*</Event>\
         </CloudFunctionConfiguration></NotificationConfiguration>",
        arn = function_arn(function)
    );
    let wired = s3(
        &router,
        "PUT",
        &format!("/{source}?notification"),
        notification.into_bytes(),
    )
    .await;
    assert_eq!(
        wired.status, 200,
        "PutBucketNotificationConfiguration answered {} {}",
        wired.status, wired.body
    );

    // The object the handler REFUSES, and the one it handles. Each is a real write a client
    // makes, so the invocation that follows is the notification's own.
    let refused_key = format!("inbox/{POISON}.json");
    let handled_key = "inbox/accepted.json".to_string();
    for key in [&refused_key, &handled_key] {
        let written = s3(
            &router,
            "PUT",
            &format!("/{source}/{key}"),
            b"{\"body\": true}".to_vec(),
        )
        .await;
        assert_eq!(
            written.status, 200,
            "PutObject {key:?} answered {} {}",
            written.status, written.body
        );
    }

    // ONE record arrives, for the object the handler refused.
    let prefix = format!("{RECORD_KEY_ROOT}/{function}/");
    let deadline = Instant::now() + BUDGET;
    let keys = loop {
        let held = listed_keys(&router, records, &prefix).await;
        if !held.is_empty() {
            break held;
        }
        assert!(
            Instant::now() < deadline,
            "expected an invocation record under {prefix:?} of {records:?} within {BUDGET:?}, \
             got none"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    assert_eq!(
        keys.len(),
        1,
        "expected exactly one invocation record, got {keys:?}"
    );

    let read = s3(
        &router,
        "GET",
        &format!("/{records}/{}", keys[0]),
        Vec::new(),
    )
    .await;
    assert_eq!(
        read.status, 200,
        "GetObject {:?} answered {} {}",
        keys[0], read.status, read.body
    );
    let record = read.json();
    assert_eq!(
        record.pointer("/requestContext/condition"),
        Some(&json!(CONDITION_RETRIES_EXHAUSTED)),
        "expected the condition of an event whose attempts are spent, got {record}"
    );
    assert_eq!(
        record.pointer("/responseContext/functionError"),
        Some(&json!(FUNCTION_ERROR_UNHANDLED)),
        "expected the function error of the attempt that raised, got {record}"
    );
    // The record carries the EVENT the function was handed, which is the notification about
    // the object the handler refused — and only that one.
    let notified: Vec<String> = record
        .pointer("/requestPayload/Records")
        .and_then(Value::as_array)
        .map(|records| {
            records
                .iter()
                .filter_map(|entry| {
                    entry
                        .pointer("/s3/object/key")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        notified,
        vec![refused_key.clone()],
        "expected the record to carry the notification about {refused_key:?}, got {record}"
    );

    // And nothing else is written there: the object the handler handled leaves no record.
    let quiet = Instant::now() + QUIET_WINDOW;
    while Instant::now() < quiet {
        let held = listed_keys(&router, records, &prefix).await;
        assert_eq!(
            held, keys,
            "expected exactly one invocation record, got {held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE, over the other two things the record is independent of: how many attempts the event
/// is allowed before Lambda gives up on it — the allowance a configuration naming none carries
/// — and whether the destination bucket is the very bucket the notification came from, which
/// is one bucket serving both roles.
#[tokio::test]
async fn the_record_arrives_after_the_whole_attempt_ladder_and_into_the_source_bucket() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    // ONE bucket: the objects the notification is about and the records of the invocations
    // they failed sit in the same place, which is what a caller that configures its own bucket
    // as the destination asks for.
    let bucket = "notify-single-bucket";
    let function = "notify-ladder-failures";

    given_bucket(&router, bucket).await;
    let role = given_execution_role(&router, "notify-ladder-exec").await;

    let created = lambda(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": function,
            "Role": role,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 10,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&handler_source())),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "CreateFunction answered {} {}",
        created.status, created.body
    );
    make_activation_due(&engine);

    let granted = lambda(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/policy"),
        &json!({
            "StatementId": "s3-invoke",
            "Action": INVOKE_ACTION,
            "Principal": S3_PRINCIPAL,
            "SourceArn": format!("arn:aws:s3:::{bucket}"),
        }),
    )
    .await;
    assert_eq!(
        granted.status, 201,
        "AddPermission answered {} {}",
        granted.status, granted.body
    );

    // No `MaximumRetryAttempts`: the event gets the allowance a configuration naming none
    // carries, so the record follows a whole LADDER of attempts rather than one.
    let configured = lambda(
        &router,
        "PUT",
        &format!("{EVENT_INVOKE_CONFIG_URI}/{function}/event-invoke-config"),
        &json!({
            "DestinationConfig": {
                "OnFailure": { "Destination": format!("arn:aws:s3:::{bucket}") },
            },
        }),
    )
    .await;
    assert_eq!(
        configured.status, 200,
        "PutFunctionEventInvokeConfig answered {} {}",
        configured.status, configured.body
    );

    let notification = format!(
        "<NotificationConfiguration xmlns=\"{XMLNS}\"><CloudFunctionConfiguration>\
         <Id>async-records</Id><CloudFunction>{arn}</CloudFunction>\
         <Event>s3:ObjectCreated:*</Event>\
         <Filter><S3Key><FilterRule><Name>prefix</Name><Value>inbox/</Value></FilterRule>\
         </S3Key></Filter>\
         </CloudFunctionConfiguration></NotificationConfiguration>",
        arn = function_arn(function)
    );
    let wired = s3(
        &router,
        "PUT",
        &format!("/{bucket}?notification"),
        notification.into_bytes(),
    )
    .await;
    assert_eq!(
        wired.status, 200,
        "PutBucketNotificationConfiguration answered {} {}",
        wired.status, wired.body
    );

    let refused_key = format!("inbox/{POISON}.json");
    let written = s3(
        &router,
        "PUT",
        &format!("/{bucket}/{refused_key}"),
        b"{\"body\": true}".to_vec(),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "PutObject {refused_key:?} answered {} {}",
        written.status, written.body
    );

    // Every look brings a scheduled attempt FORWARD, so the ladder runs out inside this wait
    // instead of this suite sleeping through the published wait before each retry — which is
    // what waiting would do, without waiting.
    let prefix = format!("{RECORD_KEY_ROOT}/{function}/");
    let deadline = Instant::now() + BUDGET;
    let keys = loop {
        let held = listed_keys(&router, bucket, &prefix).await;
        if !held.is_empty() {
            break held;
        }
        assert!(
            Instant::now() < deadline,
            "expected an invocation record under {prefix:?} of {bucket:?} within {BUDGET:?}, \
             got none"
        );
        make_next_attempt_due(&engine);
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    assert_eq!(
        keys.len(),
        1,
        "expected exactly one invocation record, got {keys:?}"
    );

    let read = s3(&router, "GET", &format!("/{bucket}/{}", keys[0]), Vec::new()).await;
    assert_eq!(
        read.status, 200,
        "GetObject {:?} answered {} {}",
        keys[0], read.status, read.body
    );
    let record = read.json();
    assert_eq!(
        record.pointer("/requestContext/condition"),
        Some(&json!(CONDITION_RETRIES_EXHAUSTED)),
        "expected the condition of an event whose attempts are spent, got {record}"
    );
    // The handler ran for every attempt the allowance admits, which is what the record counts.
    let attempts = record
        .pointer("/requestContext/approximateInvokeCount")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    assert!(
        attempts > 1,
        "expected the record to count the whole ladder of attempts, got {record}"
    );
}
