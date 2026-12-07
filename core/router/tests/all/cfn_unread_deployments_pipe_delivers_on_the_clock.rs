// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation-declared `AWS::Pipes::Pipe` does for a client that never READS the
//! stack it declared it in.
//!
//! RULE: how far a deployment has got is the EMULATOR's and never its reader's — a stack
//! operation reaches its terminal status, and every resource it declares reaches the state its
//! owning service brings it up into, on the CLOCK, whether or not anybody asks about it. So a
//! client that deploys a template declaring an Amazon SQS source, a Lambda forwarder and a pipe
//! wiring the two, and then addresses only the QUEUES — never `DescribeStacks`, never
//! `DescribeStackResources` — still has its record filtered by the declared
//! `SourceParameters.FilterCriteria`, handed to the declared target and consumed from the source.
//!
//! Every suite that already pins this chain
//! (`crate::cloudformation_deployed_pipe_filter_lambda_target`,
//! `crate::cfn_declared_pipe_filter_delivery_to_a_polling_client`,
//! `crate::cfn_declared_pipe_delivers_to_a_long_polling_consumer`) polls `DescribeStacks` every
//! few MILLISECONDS until the stack settles, and a reporting operation of CloudFormation
//! materialises what the clock owes before it answers — so those suites would all pass even if
//! the deployment only ever advanced inside a read. What is new here is a deployment driven by
//! NOTHING: this suite reaches the stack's queues through `sqs GetQueueUrl` on the names the
//! template declares, so between `CreateStack` and the delivery it makes no CloudFormation call
//! at all. The stack's own status and the pipe's `CurrentState` are read ONCE at the very end,
//! after the delivery they could have driven has already happened.
//!
//! Nothing here invokes the function: the only data-plane calls are the two `SendMessage`s that
//! put the records on the source queue and the long-polling, deleting reads of the result queue —
//! the consumer the deployed topology is observed through. Every body read back off that queue was
//! sent by the handler's own `boto3` call out of the batch the pipe handed it.
//!
//! The member names are the model's own
//! (`smithy_query(query="shape", shape="PipeSourceParameters,FilterCriteria,Filter,PipeTargetParameters,PipeTargetLambdaFunctionParameters")`).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element};

/// The Region every row deploys in.
///
/// `pub(crate)` here, with the request writers and the readers below it, because the sibling suite
/// [`crate::cfn_unnamed_pipe_filter_delivers_to_its_lambda_target`] asks the OTHER half of this
/// rule — when a stack may report a pipe created — of the same topology, and a second copy of the
/// wire helpers would drift from these.
pub(crate) const REGION: &str = "us-east-1";

/// The terminal `StackStatus` a deployment that succeeded settles to.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The `PipeState` a pipe whose `DesiredState` defaults comes to rest in: `CreatePipe$DesiredState`
/// is optional, and a pipe created without it runs.
pub(crate) const RUNNING: &str = "RUNNING";

/// The runtime, handler and timeout every row's function declares.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";
const FUNCTION_TIMEOUT: u64 = 30;

/// How long a wait for work NOBODY asked for — the deployment settling, the pipe resting, the
/// batch polled, the target invoked and the handler's own send landing — is given before it is
/// reported as never having happened. Every step is owed by the CLOCK, so each wait is on the
/// CONDITION, looked for again until it holds; this bound is generous slack whose only job is
/// that the wait TERMINATES. Nothing below asserts on elapsed time.
const BUDGET: Duration = Duration::from_secs(60);

/// How long the result queue is watched for a record the filter must have DROPPED, after
/// everything the rule owes has arrived. A pipe that was going to deliver it would have: it is
/// many times the poller's own interval.
const QUIET: Duration = Duration::from_secs(3);

/// How often a queue is looked at again while waiting.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The `WaitTimeSeconds` the consumer reads with: "The duration (in seconds) for which the call
/// waits for a message to arrive in the queue before returning. If a message is available, the
/// call returns sooner" (`ReceiveMessageRequest$WaitTimeSeconds`).
const LONG_POLL_SECONDS: i64 = 5;

/// The logical ids every row's template declares.
const SOURCE: &str = "SourceQueue";
const RESULT: &str = "ResultQueue";
const EXEC_ROLE: &str = "LambdaExecRole";
const FORWARDER: &str = "ForwarderFunction";
const PIPE_ROLE: &str = "PipeRole";
const PIPE: &str = "Pipe";

/// The environment variable the handler reads the result queue's url from. The emulator reads
/// none of it: it is the handler's own, passed to it by the declaration.
const RESULT_QUEUE_VARIABLE: &str = "RESULT_QUEUE_URL";

/// The calls an Amazon SQS source's stage makes on the source, which the pipe's execution role
/// has to admit for the pipe to poll at all. Source: AWS's documented required permissions for an
/// Amazon SQS pipe source.
const SOURCE_READS: [&str; 3] = [
    "sqs:ReceiveMessage",
    "sqs:DeleteMessage",
    "sqs:GetQueueAttributes",
];

/// The attributes that together say how many records a queue still HOLDS: the ones waiting on it
/// plus the ones a consumer has taken and not deleted.
const HELD_ATTRIBUTES: [&str; 2] = [
    "ApproximateNumberOfMessages",
    "ApproximateNumberOfMessagesNotVisible",
];

/// The handler every row deploys inline: it forwards the `body` of every record of the batch it
/// was handed to the result queue the declaration named it through its environment, as one message
/// each, through the AWS SDK its runtime supplies.
pub(crate) const FORWARDING_HANDLER: &str = r#"
import os

import boto3

CLIENT = boto3.client("sqs")


def handler(event, context):
    url = os.environ["RESULT_QUEUE_URL"]
    for record in event:
        CLIENT.send_message(QueueUrl=url, MessageBody=record["body"])
    return {"forwarded": len(event)}
"#;

/// The whole emulator as it is ASSEMBLED, on one engine (`aws_emulator_router::build_router`): the
/// pipe's own calls and the handler's SDK call are dispatched back into this same router, so the
/// queue this suite reads is the queue that run wrote.
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The signature is never checked here, as in every other suite of this crate; the credential
    // scope is what routes a request.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` whose credential scope names `service`, which is what routes the
/// request and what each handler reads its Region from.
pub(crate) fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One CloudFormation call over its awsQuery wire, as its status and its body verbatim.
pub(crate) async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One Amazon SQS call (`awsJson1_0`), as its status and parsed body.
pub(crate) async fn sqs(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization("sqs"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `DescribePipe` over EventBridge Pipes' own `restJson1` wire, on the URI that operation's
/// `@http` binding declares (`GET /v1/pipes/{Name}`).
pub(crate) async fn describe_pipe(router: &MultiServiceRouter, name: &str) -> Value {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("/v1/pipes/{name}"))
        .header("host", format!("pipes.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("pipes"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    serde_json::from_slice(response.body()).unwrap_or(Value::Null)
}

/// The url of the queue NAMED `name`, or `None` while no queue of that name exists yet.
///
/// The one way this suite reaches a declared resource: `GetQueueUrl` is an Amazon SQS call, so
/// polling it drives no CloudFormation progress of any kind.
async fn queue_url(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (status, answered) = sqs(router, "GetQueueUrl", &json!({ "QueueName": name })).await;
    if status != 200 {
        return None;
    }
    answered["QueueUrl"].as_str().map(str::to_string)
}

/// The urls of the two queues `source` and `result` name, once the deployment has created them —
/// waited for through Amazon SQS alone.
async fn queue_urls(
    router: &MultiServiceRouter,
    case: &str,
    source: &str,
    result: &str,
) -> (String, String) {
    let deadline = Instant::now() + BUDGET;
    loop {
        if let (Some(source), Some(result)) = (
            queue_url(router, source).await,
            queue_url(router, result).await,
        ) {
            return (source, result);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the deployment created no queues named {source:?} and {result:?} with \
             nobody reading the stack"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Send `body` to the queue at `url`.
pub(crate) async fn send(router: &MultiServiceRouter, case: &str, url: &str, body: &str) {
    let (status, answered) = sqs(
        router,
        "SendMessage",
        &json!({ "QueueUrl": url, "MessageBody": body }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SendMessage({url:?}) answered {status} {answered}"
    );
}

/// One long-polling read of up to ten messages at `url`, each one DELETED as it is read, which is
/// what the consumer of a result queue does.
async fn drained(router: &MultiServiceRouter, case: &str, url: &str, wait: i64) -> Vec<String> {
    let (status, answered) = sqs(
        router,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": wait,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage({url:?}) answered {status} {answered}"
    );
    let mut bodies = Vec::new();
    for message in answered["Messages"].as_array().cloned().unwrap_or_default() {
        bodies.push(message["Body"].as_str().unwrap_or_default().to_string());
        let (status, deleted) = sqs(
            router,
            "DeleteMessage",
            &json!({
                "QueueUrl": url,
                "ReceiptHandle": message["ReceiptHandle"].as_str().unwrap_or_default(),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteMessage({url:?}) answered {status} {deleted}"
        );
    }
    bodies
}

/// Every body read off `url` until each of `wanted` has been seen among them, or the budget
/// lapses.
async fn collected_until(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: &[String],
) -> BTreeSet<String> {
    let deadline = Instant::now() + BUDGET;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    loop {
        seen.extend(drained(router, case, url, LONG_POLL_SECONDS).await);
        if wanted.iter().all(|body| seen.contains(body)) || Instant::now() >= deadline {
            return seen;
        }
    }
}

/// Every body read off `url` over the whole of [`QUIET`], for the assertion that nothing more
/// arrives.
async fn collected_while_quiet(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> BTreeSet<String> {
    let until = Instant::now() + QUIET;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while Instant::now() < until {
        seen.extend(drained(router, case, url, 0).await);
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    seen
}

/// How many records the queue at `url` still HOLDS ([`HELD_ATTRIBUTES`]).
async fn held(router: &MultiServiceRouter, case: &str, url: &str) -> i64 {
    let (status, answered) = sqs(
        router,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": HELD_ATTRIBUTES }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueueAttributes({url:?}) answered {status} {answered}"
    );
    HELD_ATTRIBUTES
        .iter()
        .map(|attribute| {
            answered["Attributes"][attribute]
                .as_str()
                .unwrap_or_default()
                .parse()
                .unwrap_or(-1)
        })
        .sum()
}

/// Wait until the queue at `url` holds `want` records, answering what it held last.
async fn wait_for_held(router: &MultiServiceRouter, case: &str, url: &str, want: i64) -> i64 {
    let deadline = Instant::now() + BUDGET;
    loop {
        let counted = held(router, case, url).await;
        if counted == want || Instant::now() >= deadline {
            return counted;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The trust document a role one `service` principal acts as carries.
pub(crate) fn trust(service: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": service },
            "Action": "sts:AssumeRole",
        }],
    })
}

/// One row: the filter the declaration carries, the records sent to the source, and which of them
/// the filter admits.
struct Row {
    case: &'static str,
    /// The prefix every name this row's template declares carries, so two rows never share a
    /// resource.
    prefix: &'static str,
    /// `SourceParameters.FilterCriteria`'s patterns, each the JSON text `Filter$Pattern` carries,
    /// or empty for a declaration that states no `FilterCriteria` at all.
    patterns: &'static [&'static str],
    /// `SourceParameters.SqsQueueParameters.BatchSize`.
    batch_size: i64,
    /// The bodies sent to the source, each paired with whether the filter ADMITS it.
    records: &'static [(&'static str, bool)],
}

impl Row {
    fn stack(&self) -> String {
        format!("{}-stack", self.prefix)
    }

    fn source_queue(&self) -> String {
        format!("{}-source", self.prefix)
    }

    fn result_queue(&self) -> String {
        format!("{}-result", self.prefix)
    }

    fn pipe(&self) -> String {
        format!("{}-pipe", self.prefix)
    }

    /// The bodies the target must be handed, in no particular order.
    fn admitted(&self) -> Vec<String> {
        self.records
            .iter()
            .filter(|(_, admitted)| *admitted)
            .map(|(body, _)| (*body).to_string())
            .collect()
    }

    /// The bodies the filter must DROP.
    fn dropped(&self) -> Vec<String> {
        self.records
            .iter()
            .filter(|(_, admitted)| !*admitted)
            .map(|(body, _)| (*body).to_string())
            .collect()
    }

    /// The one template this row deploys: the source and result queues, a role for the forwarder
    /// and a role for the pipe, the forwarder itself, and the pipe wiring the source to it under
    /// this row's filter. The queues and the pipe are NAMED, so this suite reaches them without
    /// reading the stack.
    fn template(&self) -> String {
        let mut source_parameters = json!({
            "SqsQueueParameters": { "BatchSize": self.batch_size },
        });
        if !self.patterns.is_empty() {
            source_parameters["FilterCriteria"] = json!({
                "Filters": self
                    .patterns
                    .iter()
                    .map(|pattern| json!({ "Pattern": pattern }))
                    .collect::<Vec<Value>>(),
            });
        }
        json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                SOURCE: {
                    "Type": "AWS::SQS::Queue",
                    "Properties": { "QueueName": self.source_queue() },
                },
                RESULT: {
                    "Type": "AWS::SQS::Queue",
                    "Properties": { "QueueName": self.result_queue() },
                },
                EXEC_ROLE: {
                    "Type": "AWS::IAM::Role",
                    "Properties": {
                        "AssumeRolePolicyDocument": trust("lambda.amazonaws.com"),
                        "Policies": [{
                            "PolicyName": "forward-each-record",
                            "PolicyDocument": {
                                "Version": "2012-10-17",
                                "Statement": [
                                    {
                                        "Effect": "Allow",
                                        "Action": ["sqs:SendMessage"],
                                        "Resource": { "Fn::GetAtt": [RESULT, "Arn"] },
                                    },
                                    {
                                        "Effect": "Allow",
                                        "Action": [
                                            "logs:CreateLogGroup",
                                            "logs:CreateLogStream",
                                            "logs:PutLogEvents",
                                        ],
                                        "Resource": "*",
                                    },
                                ],
                            },
                        }],
                    },
                },
                FORWARDER: {
                    "Type": "AWS::Lambda::Function",
                    "Properties": {
                        "Runtime": RUNTIME,
                        "Handler": HANDLER,
                        "Timeout": FUNCTION_TIMEOUT,
                        "Role": { "Fn::GetAtt": [EXEC_ROLE, "Arn"] },
                        "Environment": {
                            "Variables": { RESULT_QUEUE_VARIABLE: { "Ref": RESULT } },
                        },
                        "Code": { "ZipFile": FORWARDING_HANDLER },
                    },
                },
                PIPE_ROLE: {
                    "Type": "AWS::IAM::Role",
                    "Properties": {
                        "AssumeRolePolicyDocument": trust("pipes.amazonaws.com"),
                        "Policies": [{
                            "PolicyName": "move-records",
                            "PolicyDocument": {
                                "Version": "2012-10-17",
                                "Statement": [
                                    {
                                        "Effect": "Allow",
                                        "Action": SOURCE_READS,
                                        "Resource": { "Fn::GetAtt": [SOURCE, "Arn"] },
                                    },
                                    {
                                        "Effect": "Allow",
                                        "Action": ["lambda:InvokeFunction"],
                                        "Resource": { "Fn::GetAtt": [FORWARDER, "Arn"] },
                                    },
                                ],
                            },
                        }],
                    },
                },
                PIPE: {
                    "Type": "AWS::Pipes::Pipe",
                    "Properties": {
                        "Name": self.pipe(),
                        "RoleArn": { "Fn::GetAtt": [PIPE_ROLE, "Arn"] },
                        "Source": { "Fn::GetAtt": [SOURCE, "Arn"] },
                        "SourceParameters": source_parameters,
                        "Target": { "Fn::GetAtt": [FORWARDER, "Arn"] },
                        "TargetParameters": {
                            "LambdaFunctionParameters": { "InvocationType": "REQUEST_RESPONSE" },
                        },
                    },
                },
            },
        })
        .to_string()
    }
}

/// The table. Its rows differ along what the rule generalises over: whether the declaration
/// carries a `FilterCriteria` at all, how many of the records sent it admits, and the `BatchSize`
/// they are polled under.
const ROWS: &[Row] = &[
    Row {
        case: "a clause on a field of the record's JSON body, one of two records admitted, \
               polled one at a time",
        prefix: "cfn-unread-pipe-filtered",
        patterns: &[r#"{"body":{"type":["keep"]}}"#],
        batch_size: 1,
        records: &[
            (r#"{"type":"drop","marker":"first"}"#, false),
            (r#"{"type":"keep","marker":"second"}"#, true),
        ],
    },
    Row {
        case: "no FilterCriteria at all, both records admitted, polled in one batch",
        prefix: "cfn-unread-pipe-unfiltered",
        patterns: &[],
        batch_size: 10,
        records: &[
            (r#"{"type":"drop","marker":"first"}"#, true),
            (r#"{"type":"keep","marker":"second"}"#, true),
        ],
    },
];

/// Drive one row: deploy it, and then observe it through its queues alone.
async fn drive(row: &Row) {
    let case = row.case;
    let router = build_router();
    let stack = row.stack();
    let (status, created) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", &stack),
            ("TemplateBody", &row.template()),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            ("Capabilities.member.2", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} {created}"
    );

    // From here to the delivery, not one CloudFormation call: the deployment's own progress is
    // this emulator's work and not its reader's.
    let (source, result) = queue_urls(&router, case, &row.source_queue(), &row.result_queue()).await;
    for (body, _) in row.records {
        send(&router, case, &source, body).await;
    }

    let admitted = row.admitted();
    let seen = collected_until(&router, case, &result, &admitted).await;
    for body in &admitted {
        if !seen.contains(body) {
            let described = describe_pipe(&router, &row.pipe()).await;
            let events = cloudformation(
                &router,
                "DescribeStackEvents",
                &[("StackName", &stack)],
            )
            .await
            .1;
            panic!(
                "case {case:?}: expected the admitted record {body:?} to reach the declared \
                 target, whose handler forwards it; the result queue held {seen:?}; the pipe \
                 reports {described}; the stack's events:\n{events}"
            );
        }
    }

    // ...and what the filter dropped reaches nothing, however long the result queue is watched.
    let quiet = collected_while_quiet(&router, case, &result).await;
    for body in row.dropped() {
        assert!(
            !seen.contains(&body) && !quiet.contains(&body),
            "case {case:?}: expected the dropped record {body:?} never to reach the target; the \
             result queue held {seen:?} and then {quiet:?}"
        );
    }

    // Every record the pipe polled is finished with its source — the admitted ones and the
    // dropped ones alike.
    let remaining = wait_for_held(&router, case, &source, 0).await;
    assert_eq!(
        remaining, 0,
        "case {case:?}: expected the source to be drained of every record the pipe polled, it \
         still holds {remaining}"
    );

    // ONLY NOW, with the delivery already made, is the stack read at all: what it reports is what
    // it had already reached with nobody looking.
    let (status, described) =
        cloudformation(&router, "DescribeStacks", &[("StackName", &stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStacks answered {status} {described}"
    );
    let reported = opt_element(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: expected the unread stack to have settled {CREATE_COMPLETE}, it reports \
         {reported:?}"
    );
    let pipe = describe_pipe(&router, &row.pipe()).await;
    let state = pipe["CurrentState"].as_str().unwrap_or_default();
    assert_eq!(
        state, RUNNING,
        "case {case:?}: expected the declared pipe {RUNNING}, it reports {pipe}"
    );
}

/// RULE, for a declaration carrying a `FilterCriteria`: the record it admits reaches the target
/// and the record it drops does not, for a client that never read the stack.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unread_deployments_filtered_pipe_delivers_what_its_pattern_admits() {
    drive(&ROWS[0]).await;
}

/// RULE, for a declaration carrying none: every record reaches the target, for the same client.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unread_deployments_pipe_without_a_filter_delivers_every_record() {
    drive(&ROWS[1]).await;
}
