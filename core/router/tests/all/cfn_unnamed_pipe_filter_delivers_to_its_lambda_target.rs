// SPDX-License-Identifier: CC0-1.0

//! WHEN a stack may report an `AWS::Pipes::Pipe` created: not before that pipe is POLLING.
//!
//! RULE: a resource is reported created once the service that owns it reports it settled, so by
//! the instant a deployment reaches `CREATE_COMPLETE` every pipe it declared has already reached
//! the state its `DesiredState` asked for — and a client that acts the moment the stack says so
//! is acting on a live pipe. A record sent to the source only after that instant is therefore
//! polled, filtered by the declared `SourceParameters.FilterCriteria`, handed to the declared
//! target and consumed from the source, with no further wait of any kind.
//!
//! This is the half of the rule the sibling suites do not pin.
//! `crate::cloudformation_deployed_pipe_filter_lambda_target` and
//! `crate::cfn_declared_pipe_filter_delivery_to_a_polling_client` both WAIT for the pipe to report
//! `RUNNING` after the stack settles, so a deployment that reported its pipe created while that
//! pipe was still coming up would pass either of them; here `DescribePipe` is read ONCE, straight
//! after the terminal `StackStatus`, and its answer has to be `RUNNING` already — and only then are
//! the records sent, so the delivery that follows is the work of a pipe the stack had already
//! reported live. The other half — that the deployment gets there with NOBODY reading it — is
//! `crate::cfn_unread_deployments_pipe_delivers_on_the_clock`, whose wire helpers, trust document
//! and forwarding handler this suite takes rather than copying.
//!
//! The declaration is the one a client writes when it lets CloudFormation name everything: no pipe
//! `Name`, no `QueueName`, no `FunctionName`, no `RoleName` and no `DesiredState`, deployed with
//! both IAM capabilities.
//!
//! Nothing in this suite invokes the function: the only data-plane calls are the `SendMessage`s
//! that put the records on the source queue and the reads of the result queue. Every body read
//! back off the result queue was sent by the handler's own `boto3` call out of the batch the pipe
//! handed it.
//!
//! The member names are the model's own
//! (`smithy_query(query="shape", shape="PipeSourceParameters,FilterCriteria,Filter,PipeTargetParameters,PipeTargetLambdaFunctionParameters")`).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::cfn_unread_deployments_pipe_delivers_on_the_clock::{
    build_router, cloudformation, describe_pipe, send, sqs, trust, FORWARDING_HANDLER, RUNNING,
};
use crate::query_wire::{opt_element, outputs_of, physical_ids_of};

/// The terminal `StackStatus` a deployment that succeeded settles to.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// How long a wait for work nothing asked for — the deployment settling, the batch polled, the
/// target invoked and the handler's own send landing — is given before it is reported as never
/// having happened. Every step is owed by the CLOCK, so each wait is on the CONDITION, looked for
/// again until it holds; this bound is generous slack whose only job is that the wait TERMINATES.
/// Nothing here asserts on elapsed time.
const BUDGET: Duration = Duration::from_secs(60);

/// How long the result queue is watched for a record the filter must have DROPPED, after
/// everything the rule owes has arrived.
const QUIET: Duration = Duration::from_secs(3);

/// How often a stack or a queue is looked at again while waiting.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The logical ids the template declares.
const SOURCE: &str = "SourceQueue";
const RESULT: &str = "ResultQueue";
const EXEC_ROLE: &str = "LambdaExecRole";
const FORWARDER: &str = "ForwarderFunction";
const PIPE_ROLE: &str = "PipeRole";
const PIPE: &str = "Pipe";

/// The outputs it publishes.
const SOURCE_URL_OUTPUT: &str = "SourceQueueUrl";
const RESULT_URL_OUTPUT: &str = "ResultQueueUrl";

/// The environment variable the handler reads the result queue's url from; the emulator reads
/// none of it, it is the handler's own.
const RESULT_QUEUE_VARIABLE: &str = "RESULT_QUEUE_URL";

/// The stack as it reads once its operation has reached a TERMINAL status, polled rather than
/// slept for: how many spans the deployment takes is its own to decide.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks answered {status} {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack {stack:?} never reached a terminal status, last \
             {reported:?}; its events:\n{}",
            cloudformation(router, "DescribeStackEvents", &[("StackName", stack)])
                .await
                .1
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One `ReceiveMessage` of up to ten messages at `url`, left on the queue: `VisibilityTimeout: 0`
/// takes no checkout, so a later look sees them again and nothing this suite reads is hidden from
/// the next assertion.
async fn receive_now(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<String> {
    let (status, answered) = sqs(
        router,
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10, "VisibilityTimeout": 0 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {answered}"
    );
    answered["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Every body seen at `url` until each of `wanted` has been seen, or the budget lapses.
async fn collected_until(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: &[String],
) -> BTreeSet<String> {
    let deadline = Instant::now() + BUDGET;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    loop {
        seen.extend(receive_now(router, case, url).await);
        if wanted.iter().all(|body| seen.contains(body)) || Instant::now() >= deadline {
            return seen;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Every body seen at `url` over the whole of [`QUIET`].
async fn collected_while_quiet(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> BTreeSet<String> {
    let until = Instant::now() + QUIET;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while Instant::now() < until {
        seen.extend(receive_now(router, case, url).await);
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    seen
}

/// The one template this suite deploys: two queues, a role and a function, a role for the pipe,
/// and the pipe — and not one declared name among them.
fn template(pattern: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            SOURCE: { "Type": "AWS::SQS::Queue" },
            RESULT: { "Type": "AWS::SQS::Queue" },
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
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": [EXEC_ROLE, "Arn"] },
                    "Timeout": 30,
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
                                    "Action": [
                                        "sqs:ReceiveMessage",
                                        "sqs:DeleteMessage",
                                        "sqs:GetQueueAttributes",
                                    ],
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
                    "RoleArn": { "Fn::GetAtt": [PIPE_ROLE, "Arn"] },
                    "Source": { "Fn::GetAtt": [SOURCE, "Arn"] },
                    "SourceParameters": {
                        "SqsQueueParameters": { "BatchSize": 1 },
                        "FilterCriteria": { "Filters": [{ "Pattern": pattern }] },
                    },
                    "Target": { "Fn::GetAtt": [FORWARDER, "Arn"] },
                    "TargetParameters": {
                        "LambdaFunctionParameters": { "InvocationType": "REQUEST_RESPONSE" },
                    },
                },
            },
        },
        "Outputs": {
            SOURCE_URL_OUTPUT: { "Value": { "Ref": SOURCE } },
            RESULT_URL_OUTPUT: { "Value": { "Ref": RESULT } },
        },
    })
    .to_string()
}

/// RULE: at the instant the deployment reports `CREATE_COMPLETE`, the pipe it declared is ALREADY
/// `RUNNING` — read once, with no wait — and the record its declared pattern admits, sent only
/// then, reaches the Lambda target, whose own forward is what the client sees; the record it drops
/// never does.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_settled_deployment_reports_a_pipe_that_is_already_polling() {
    let case = "a declaration that names nothing, one of two records admitted";
    let router = build_router();
    let stack = "cfn-unnamed-pipe-filter-stack";
    let keep = r#"{"type":"keep","marker":"keep-marker"}"#;
    let dropped = r#"{"type":"drop","marker":"drop-marker"}"#;

    let (status, created) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &template(r#"{"body":{"type":["keep"]}}"#)),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            ("Capabilities.member.2", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} {created}"
    );

    let described = settled_stack(&router, case, stack).await;
    let reported = opt_element(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: expected the stack {CREATE_COMPLETE}, it settled {reported:?}; its \
         events:\n{}",
        cloudformation(&router, "DescribeStackEvents", &[("StackName", stack)])
            .await
            .1
    );

    let outputs = outputs_of(&described);
    let source = outputs
        .get(SOURCE_URL_OUTPUT)
        .unwrap_or_else(|| panic!("case {case:?}: no {SOURCE_URL_OUTPUT} among {outputs:?}"))
        .clone();
    let result = outputs
        .get(RESULT_URL_OUTPUT)
        .unwrap_or_else(|| panic!("case {case:?}: no {RESULT_URL_OUTPUT} among {outputs:?}"))
        .clone();

    // The pipe's own name is the physical id CloudFormation decided for a declaration that states
    // none.
    let (status, resources) =
        cloudformation(&router, "DescribeStackResources", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackResources answered {status} {resources}"
    );
    let ids = physical_ids_of(&resources);
    let pipe = ids
        .get(PIPE)
        .unwrap_or_else(|| panic!("case {case:?}: no physical id for {PIPE} among {ids:?}"))
        .clone();

    // Read ONCE, with no wait of any kind: a stack that reports a pipe created reports a pipe that
    // is polling.
    let described_pipe = describe_pipe(&router, &pipe).await;
    assert_eq!(
        described_pipe["CurrentState"].as_str().unwrap_or_default(),
        RUNNING,
        "case {case:?}: expected the declared pipe {pipe:?} {RUNNING} as soon as its stack \
         reported the resource created, it reports {described_pipe}"
    );

    send(&router, case, &source, dropped).await;
    send(&router, case, &source, keep).await;

    let seen = collected_until(&router, case, &result, &[keep.to_string()]).await;
    if !seen.contains(keep) {
        let reported_pipe = describe_pipe(&router, &pipe).await;
        panic!(
            "case {case:?}: expected the admitted record {keep:?} to reach the target, whose \
             handler forwards it; the result queue held {seen:?}; the pipe reports {reported_pipe}"
        );
    }

    let quiet = collected_while_quiet(&router, case, &result).await;
    assert!(
        !seen.contains(dropped) && !quiet.contains(dropped),
        "case {case:?}: expected the dropped record {dropped:?} never to reach the target; the \
         result queue held {seen:?} and then {quiet:?}"
    );
}
