// SPDX-License-Identifier: CC0-1.0

//! What a stack whose create one of its declared resources could not be made records for THAT
//! resource, read the way a client reads it: the stack's own event stream.
//!
//! RULE under test: **a stack whose create could not make one of its declared resources records
//! that resource's own failure as a stack event — `CREATE_FAILED` under the failing resource's
//! `LogicalResourceId`, carrying a `ResourceStatusReason` the owning service's refusal produced —
//! before the stack settles in its terminal rollback status.**
//! `StackEvent$ResourceStatusReason` is "Success/failure message associated with the resource",
//! and a rollback is only ever the consequence of such a failure, so a stack that reports
//! `ROLLBACK_COMPLETE` and nothing else leaves a client with no way to tell WHICH declaration the
//! services would not take.
//!
//! The row this suite carries is the one whose service has no other suite in this crate's target:
//! an `AWS::Lambda::Function` asking for a runtime AWS Lambda does not offer. The sibling rows of
//! the same rule live beside it, each over a wider table of its own service's refusals:
//! `lambda_event_source_mapping_refused_reason.rs` (a mapping over an event source of a service no
//! mapping polls, a function name this endpoint holds nothing under, and four more) and
//! `dynamodb_table_key_schema_declaration.rs` (a table keyed on an attribute its
//! `AttributeDefinitions` do not define). Together they are the rule over the three services a
//! stream-processing pipeline's declarations are refused by.
//!
//! The CONTROL row is what makes the failing one a refusal of that declaration rather than a
//! template nothing could deploy: the same estate with a runtime Lambda does offer reaches
//! `CREATE_COMPLETE`, so every other declaration of the failing row is one the services take.
//!
//! AWS Lambda and IAM are mounted beside CloudFormation by this crate's own harness, on the one
//! engine every suite here shares, so the suite lives in this crate's target rather than in the
//! router's: that target links every service crate of the workspace and every router suite and is
//! at the limit the x86-64 release can link, and a suite this crate's own target can carry adds
//! nothing to it.
//!
//! Every observation is one a client makes: `DescribeStacks` for the terminal status and
//! `DescribeStackEvents` for the per-resource reason.

use serde_json::{json, Value};

use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    create_stack, failed_resource_reason, quoted_and_class, router, settled_stack_status, REGION,
};
use crate::stack_lifecycle::acknowledging_iam;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids the template declares its two resources under.
const ROLE_ID: &str = "ExecRole";
const FUNCTION_ID: &str = "Fn";

/// A runtime AWS Lambda does not offer: no member of that service's `Runtime` enum spells a
/// version of this name, so the declaration names a runtime no function can be created on.
const UNOFFERED_RUNTIME: &str = "python2.6";

/// A runtime it does offer, which the control row declares and nothing else about the estate
/// changes with.
const OFFERED_RUNTIME: &str = "python3.12";

/// The `HandlerErrorCode` class a refusal of the REQUEST falls in: one of the CloudFormation
/// model's own `HandlerErrorCode` values.
const INVALID_REQUEST: &str = "InvalidRequest";

/// A template declaring the execution role a function needs and one function on `runtime`.
fn pipeline_template(function: &str, runtime: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {
                                "Service":
                                    service_com_amazonaws_lambda_awsgirapiservice::state::EXECUTION_ROLE_PRINCIPAL,
                            },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            FUNCTION_ID: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": function,
                    "Runtime": runtime,
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": [ROLE_ID, "Arn"]},
                    "Code": {"ZipFile": "def handler(event, context):\n    return 1\n"},
                },
            },
        },
    })
    .to_string()
}

/// Deploy `template` as `stack` and answer the terminal status the stack settled in.
async fn deployed(
    case: &str,
    stack: &str,
    template: &str,
) -> (MultiServiceRouter, String) {
    let router = router();
    let (code, created) = create_stack(&router, stack, template, &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    (router, settled)
}

/// RULE: the failing declaration's own resource records `CREATE_FAILED` with the reason the
/// owning service's refusal produced, and the stack then rolls back — while the same estate on a
/// runtime that service offers deploys, which is what makes the first a refusal of that one
/// declaration.
#[tokio::test]
async fn a_declaration_the_owning_service_refuses_records_its_own_reason() {
    let case = "a function asking for a runtime AWS Lambda does not offer";
    let stack = "pipeline-diag-unoffered-runtime";
    let (router, settled) = deployed(
        case,
        stack,
        &pipeline_template("pipeline-diag-consumer", UNOFFERED_RUNTIME),
    )
    .await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "case {case:?}: expected the refused create to roll back, got {settled:?}"
    );

    let reason = failed_resource_reason(
        case,
        &router,
        REGION,
        stack,
        FUNCTION_ID,
        resource_status::CREATE_FAILED,
    )
    .await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert!(
        !quoted.is_empty(),
        "case {case:?}: expected the failed resource's reason to quote the owning service's \
         refusal, got {reason:?}"
    );
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in {reason:?}"
    );

    let control = "a function on a runtime it does offer";
    let (_router, settled) = deployed(
        control,
        "pipeline-diag-offered-runtime",
        &pipeline_template("pipeline-diag-offered", OFFERED_RUNTIME),
    )
    .await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {control:?}: expected the same estate on an offered runtime to deploy, got \
         {settled:?}"
    );
}

/// The declaration this suite refuses is a VALUE of the `Runtime` property and nothing else:
/// both rows declare the same two resources, the same role, handler and code, so what separates
/// them is the runtime alone.
#[test]
fn the_two_rows_differ_in_the_runtime_alone() {
    let refused: Value = serde_json::from_str(&pipeline_template("fn", UNOFFERED_RUNTIME))
        .expect("a template this suite wrote");
    let offered: Value = serde_json::from_str(&pipeline_template("fn", OFFERED_RUNTIME))
        .expect("a template this suite wrote");
    let runtime_of = |template: &Value| {
        template["Resources"][FUNCTION_ID]["Properties"]["Runtime"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(
        (runtime_of(&refused), runtime_of(&offered)),
        (UNOFFERED_RUNTIME.to_string(), OFFERED_RUNTIME.to_string()),
        "case \"the declared runtimes\": expected the two rows to declare the two runtimes"
    );
    let without_runtime = |mut template: Value| {
        template["Resources"][FUNCTION_ID]["Properties"]
            .as_object_mut()
            .expect("the function's properties")
            .remove("Runtime");
        template
    };
    assert_eq!(
        without_runtime(refused),
        without_runtime(offered),
        "case \"everything but the runtime\": expected the rest of the estate to be identical"
    );
}
