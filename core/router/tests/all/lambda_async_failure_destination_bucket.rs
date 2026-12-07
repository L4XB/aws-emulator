// SPDX-License-Identifier: CC0-1.0

//! The invocation RECORD an Amazon S3 notification's asynchronous invocation earns when the
//! function's failure destination is an Amazon S3 BUCKET, end to end over the ASSEMBLED
//! router.
//!
//! The rule under test: **an asynchronous-invocation configuration belongs to the function at
//! a qualifier, so the destination its `DestinationConfig$OnFailure` names — "the destination
//! configuration for failed invocations" — is written for every event that reaches that
//! function asynchronously, whatever queued it; a BUCKET destination takes that record as ONE
//! OBJECT of the bucket its ARN names, under the published layout for these records
//! (`aws/lambda/async/<function name>/YYYY/MM/DD/…`), and an event whose handler RETURNED
//! leaves nothing at a failure destination.**
//!
//! Four crates have to agree for that to hold — S3 publishes the notification and holds the
//! bucket the record lands in, Lambda runs the handler and writes the record, IAM and AWS STS
//! answer for the execution role the write is signed as, and CloudFormation installs the role
//! and the function — so the suite lives here: a crate-local suite can only ever see one side
//! of it.
//!
//! The rows differ along what the rule generalises over: what the handler did with the object
//! the notification was about (it refuses one key and handles another), which is read inside
//! the handler out of the event's own record.
//!
//! Every request below is dispatched through a BOXED future, and the whole case runs on a
//! sized thread ([`crate::s3_notification_invokes_its_lambda_target::driven`]), for the reason
//! that suite states: the assembled router's dispatch future carries the whole emulator's
//! handler state inline, and this chain nests several of them.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, outputs_of};
use crate::s3_notification_invokes_its_lambda_target::{
    build_router, create_bucket, driven, query, s3,
};

/// The `StackStatus` the deployed stack must reach.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The XML namespace a client's S3 payload carries.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The service principal Amazon S3 publishes notifications under, and the action it performs on
/// a function destination.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
/// See [`S3_PRINCIPAL`].
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// Where `PutFunctionEventInvokeConfig` is bound.
const EVENT_INVOKE_CONFIG_URI: &str = "/2019-09-25/functions";

/// The fixed path the key of an asynchronous invocation's record begins with inside the
/// destination bucket.
const RECORD_KEY_ROOT: &str = "aws/lambda/async";

/// The `requestContext.condition` of a record of an event whose attempts are spent, and the
/// `FunctionError` an invocation whose handler raised reports.
const CONDITION_RETRIES_EXHAUSTED: &str = "RetriesExhausted";
/// See [`CONDITION_RETRIES_EXHAUSTED`].
const FUNCTION_ERROR_UNHANDLED: &str = "Unhandled";

/// The marker in an object's KEY the handler refuses the object for. Nothing in the emulator
/// reads it: it is read by the handler, out of the event's own record.
const POISON: &str = "poison";

/// How long this suite waits for work the clock owes — the stack's resources coming up, the
/// notification being published, the attempt being made and the record that follows it — and
/// how often it looks while waiting.
const WAIT: Duration = Duration::from_secs(90);
/// See [`WAIT`].
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// How long the suite keeps looking before concluding nothing more was written: well past the
/// span the record that WAS owed takes to arrive, since it is already there by then.
const QUIET_WINDOW: Duration = Duration::from_secs(5);

/// The handler the function runs: it reads the key of each record of the notification it was
/// handed and RAISES for a key carrying [`POISON`], so a refused object is one it was really
/// handed.
const JUDGING_HANDLER: &str = r#"
MARKER = "poison"


def handler(event, context):
    keys = [record["s3"]["object"]["key"] for record in event["Records"]]
    for key in keys:
        if MARKER in key:
            raise RuntimeError("the handler cannot process " + key)
    return {"handled": keys}
"#;

/// A stack declaring the execution role, the function and the grant Amazon S3 needs to invoke
/// it for the bucket `source`.
fn handler_stack(source: &str) -> Value {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "HandlerRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    // The invocation record is written as a session of THIS role, so the role
                    // has to grant the object write it is.
                    "Policies": [{
                        "PolicyName": "write-the-record",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["s3:PutObject", "logs:*"],
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            "Handler": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": ["HandlerRole", "Arn"] },
                    "Timeout": 30,
                    // The inline source CloudFormation archives into the deployment package,
                    // which is how a function whose handler is written here comes to exist.
                    "Code": { "ZipFile": JUDGING_HANDLER },
                },
            },
            "InvokePermission": {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "FunctionName": { "Fn::GetAtt": ["Handler", "Arn"] },
                    "Action": INVOKE_ACTION,
                    "Principal": S3_PRINCIPAL,
                    "SourceArn": format!("arn:aws:s3:::{source}"),
                },
            },
        },
        "Outputs": {
            "FunctionArn": { "Value": { "Fn::GetAtt": ["Handler", "Arn"] } },
            "FunctionName": { "Value": { "Ref": "Handler" } },
        },
    })
}

/// Create the stack, wait for `CREATE_COMPLETE`, and answer the `(FunctionArn, FunctionName)`
/// it publishes.
async fn deployed_function(
    router: &MultiServiceRouter,
    stack: &str,
    template: &Value,
) -> (String, String) {
    let (status, body) = query(
        router,
        "cloudformation",
        "2010-05-15",
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &template.to_string()),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateStack({stack:?}) must be accepted, got {status} with {body}"
    );
    let deadline = Instant::now() + WAIT;
    let reported = loop {
        let reported =
            crate::cloudformation_firehose_stream_stabilisation::stack_status(router, stack).await;
        if reported.0 == CREATE_COMPLETE {
            break reported;
        }
        assert!(
            Instant::now() < deadline,
            "the stack must reach {CREATE_COMPLETE} within {WAIT:?}, got {:?} with {}",
            reported.0,
            reported.1
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    let outputs = outputs_of(&reported.1);
    let arn = outputs
        .get("FunctionArn")
        .cloned()
        .expect("the stack must output the function's ARN");
    let name = outputs
        .get("FunctionName")
        .cloned()
        .expect("the stack must output the function's name");
    (arn, name)
}

/// One Lambda control-plane call over its own restJson1 routes, answered with the status and
/// the body as text.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &Value,
) -> (u16, String) {
    let payload = serde_json::to_vec(body).expect("the request body serializes");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            crate::s3_notification_invokes_its_lambda_target::authorization("lambda"),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// Every key the bucket holds under `prefix` right now, as `ListObjectsV2` reports them.
async fn listed_keys(router: &MultiServiceRouter, bucket: &str, prefix: &str) -> Vec<String> {
    let answer = s3(
        router,
        "GET",
        &format!("/{bucket}?list-type=2&prefix={prefix}"),
        "",
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "ListObjectsV2({bucket:?}, {prefix:?}) must succeed, got {} with {}",
        answer.status, answer.body
    );
    elements(&answer.body, "Key")
}

#[test]
fn a_notification_sourced_failure_writes_its_record_to_the_destination_bucket() {
    driven("async-bucket-destination", || {
        Box::pin(async {
            let router = build_router();
            let case = "a bucket failure destination";
            let source = "xsvc-notify-source";
            let records = "xsvc-notify-records";
            create_bucket(&router, case, source).await;
            create_bucket(&router, case, records).await;

            let (function_arn, function) =
                deployed_function(&router, "xsvc-async-records", &handler_stack(source)).await;

            // The records of this function's failed asynchronous invocations go to the other
            // bucket, and one attempt is all an event gets.
            let (status, body) = lambda(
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
                status, 200,
                "PutFunctionEventInvokeConfig must succeed, got {status} with {body}"
            );

            let notification = format!(
                "<NotificationConfiguration xmlns=\"{S3_XMLNS}\">\
                 <CloudFunctionConfiguration><Id>async-records</Id>\
                 <CloudFunction>{function_arn}</CloudFunction>\
                 <Event>s3:ObjectCreated:*</Event>\
                 </CloudFunctionConfiguration></NotificationConfiguration>"
            );
            let wired = s3(
                &router,
                "PUT",
                &format!("/{source}?notification"),
                &notification,
            )
            .await;
            assert_eq!(
                wired.status, 200,
                "PutBucketNotificationConfiguration({source:?}) must succeed, got {} with {}",
                wired.status, wired.body
            );

            // The object the handler REFUSES, and the one it handles.
            let refused_key = format!("inbox/{POISON}.json");
            for key in [refused_key.as_str(), "inbox/accepted.json"] {
                let written = s3(&router, "PUT", &format!("/{source}/{key}"), "{}").await;
                assert_eq!(
                    written.status, 200,
                    "PutObject({source:?}, {key:?}) must succeed, got {} with {}",
                    written.status, written.body
                );
            }

            let prefix = format!("{RECORD_KEY_ROOT}/{function}/");
            let deadline = Instant::now() + WAIT;
            let keys = loop {
                let held = listed_keys(&router, records, &prefix).await;
                if !held.is_empty() {
                    break held;
                }
                assert!(
                    Instant::now() < deadline,
                    "expected one invocation record under {prefix:?} of {records:?} within \
                     {WAIT:?}, got none"
                );
                tokio::time::sleep(LOOK_AGAIN).await;
            };
            assert_eq!(
                keys.len(),
                1,
                "expected exactly one invocation record, got {keys:?}"
            );
            assert!(
                keys[0].starts_with(&prefix),
                "expected a key under {prefix:?}, got {:?}",
                keys[0]
            );

            let read = s3(&router, "GET", &format!("/{records}/{}", keys[0]), "").await;
            assert_eq!(
                read.status, 200,
                "GetObject({records:?}, {:?}) must succeed, got {} with {}",
                keys[0], read.status, read.body
            );
            let record: Value = serde_json::from_str(&read.body).unwrap_or_else(|error| {
                panic!(
                    "the object must hold the invocation record ({error}), got {}",
                    read.body
                )
            });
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
            // The record carries the EVENT the function was handed, which is the notification
            // about the object the handler refused — and only that one.
            let notified: Vec<String> = record
                .pointer("/requestPayload/Records")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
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
                "expected the record to carry the notification about {refused_key:?}, got \
                 {record}"
            );

            // And nothing else is written there: the object the handler handled leaves no
            // record.
            let quiet = Instant::now() + QUIET_WINDOW;
            while Instant::now() < quiet {
                let held = listed_keys(&router, records, &prefix).await;
                assert_eq!(
                    held, keys,
                    "expected exactly one invocation record, got {held:?}"
                );
                tokio::time::sleep(LOOK_AGAIN).await;
            }
        })
    });
}
