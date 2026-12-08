// SPDX-License-Identifier: CC0-1.0

//! What AWS Systems Manager tells a client that calls on an association by an id nothing holds
//! any more — after a CloudFormation stack delete removed the association the stack had
//! created.
//!
//! The RULE under test, one level above the recorded case: **a Systems Manager call that
//! addresses ONE association by its `AssociationId` and resolves no association is refused
//! `AssociationDoesNotExist` (a client error, HTTP 400) whose message is "Association
//! <AssociationId> does not exist." — fixed text around the one variable part, the id the
//! REQUEST carried, copied as it was sent.** The sentence does not depend on which operation
//! was called, on how the association came to be gone, or on whether an association of that id
//! ever existed: a client that confirms a teardown by matching the text, or that reads the id
//! back out of the message for its report, gets the same sentence either way.
//!
//! Why this suite lives beside the router rather than in the Systems Manager crate: the route
//! the rule was reported on crosses two services. CloudFormation deploys an
//! `AWS::SSM::Association`, whose physical id is the `AssociationId` Systems Manager's own
//! `CreateAssociation` minted, and the stack delete removes it through that service's own
//! `DeleteAssociation` — so the id a client then calls with is one the stack published and one
//! Systems Manager really held, and the refusal is read on the assembled emulator a client
//! talks to.
//!
//! The rows differ along what the rule generalises over: the association the id belongs to
//! (three the stack declared, differing in the document applied, the schedule and the tag
//! selection targeted), the operation the id is sent to (every Systems Manager call that
//! addresses one association by its id — the read, the version listing, the two
//! execution reads, the update and the delete), the route by which the id resolves to nothing
//! (a stack delete, this service's own delete, and an id no create ever minted), and the form
//! of the id as sent (lower-case and upper-case hexadecimal, both admitted by the modelled
//! `AssociationId` pattern `^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-\
//! [0-9a-fA-F]{12}$`).
//!
//! Nothing here waits a fixed time: the stack's own provisioning is a stored due instant, so
//! the deployment is LOOKED AT AGAIN until it settles or [`DEADLINE`] passes, and no assertion
//! is made about elapsed time.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element, outputs_of};

/// The Region every request below is signed for, which is where each call's Region comes from.
const REGION: &str = "us-east-1";

/// How long a wait on a condition another service's clock owes may take before it is a failure
/// rather than a hang, and how often to look again. Generous on purpose: the outcome must not
/// depend on how fast the host runs.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The stack this suite deploys and then tears down.
const STACK: &str = "ssm-association-teardown";

/// The error Systems Manager answers for an association it does not hold.
const ASSOCIATION_DOES_NOT_EXIST: &str = "AssociationDoesNotExist";

/// A well-formed `AssociationExecutionId` for the one id-addressed read that also requires an
/// execution: the association is what resolves to nothing, so the execution named never
/// matters.
const SOME_EXECUTION_ID: &str = "11111111-2222-4333-8444-555555555555";

/// The sentence the rule requires. Its fixed text is the requirement; `association_id` is the
/// request's own value.
fn does_not_exist(association_id: &str) -> String {
    format!("Association {association_id} does not exist.")
}

/// The emulator as it is ASSEMBLED, on one engine: CloudFormation's own in-process calls reach
/// the Systems Manager that owns the association.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // Signatures are not what this suite is about; the router still reads the SigV4 credential
    // scope, which is what routes a request and where its Region comes from.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`. The signature is
/// never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One CloudFormation action over its awsQuery wire, answered with the status and the XML body.
async fn cfn(router: &MultiServiceRouter, action: &str, members: &[(&str, &str)]) -> (u16, String) {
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
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// One Systems Manager operation over its awsJson1_1 wire, answered with the status and the
/// parsed body.
async fn ssm(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ssm.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonSSM.{operation}"))
        .header("authorization", authorization("ssm"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The wire error code of a refusal body (`__type`, without its shape namespace).
fn error_code(body: &Value) -> String {
    let rendered = body["__type"].as_str().unwrap_or("<no __type>");
    rendered
        .split('#')
        .next_back()
        .unwrap_or(rendered)
        .to_string()
}

/// The message a refusal carries. A modelled error of this service renders it as `Message`
/// (the model's own member name) and the front-door refusal as `message`, so one accessor
/// reads either.
fn error_message(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// Every Systems Manager call that addresses ONE association by its id, each with the request
/// that names `association_id` — the operations the rule covers, from the modelled inputs
/// whose `AssociationId` is `@required` or is the association's only handle
/// (`smithy_query(operation="DescribeAssociation,ListAssociationVersions,\
/// DescribeAssociationExecutions,DescribeAssociationExecutionTargets,UpdateAssociation,\
/// DeleteAssociation")`). The reads come first, so the two writes cannot be what made a later
/// row's association gone.
fn id_addressed_calls(association_id: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("DescribeAssociation", json!({ "AssociationId": association_id })),
        (
            "ListAssociationVersions",
            json!({ "AssociationId": association_id }),
        ),
        (
            "DescribeAssociationExecutions",
            json!({ "AssociationId": association_id }),
        ),
        (
            "DescribeAssociationExecutionTargets",
            json!({ "AssociationId": association_id, "ExecutionId": SOME_EXECUTION_ID }),
        ),
        ("UpdateAssociation", json!({ "AssociationId": association_id })),
        ("DeleteAssociation", json!({ "AssociationId": association_id })),
    ]
}

/// The template this suite deploys: three State Manager associations, differing in the document
/// they apply, the schedule they are applied on and the tag selection they target. Each
/// publishes the `AssociationId` Systems Manager minted for it, which is what this type's `Ref`
/// resolves to.
const TEMPLATE: &str = r#"{
 "AWSTemplateFormatVersion": "2010-09-09",
 "Resources": {
  "AgentUpdate": {
   "Type": "AWS::SSM::Association",
   "Properties": {
    "Name": "AWS-UpdateSSMAgent",
    "AssociationName": "teardown-agent-update",
    "Targets": [ { "Key": "tag:Name", "Values": [ "ssm-association-teardown-node" ] } ],
    "ScheduleExpression": "rate(30 minutes)"
   }
  },
  "PatchScan": {
   "Type": "AWS::SSM::Association",
   "Properties": {
    "Name": "AWS-RunPatchBaseline",
    "Parameters": { "Operation": [ "Scan" ] },
    "Targets": [ { "Key": "tag:Patch Group", "Values": [ "ssm-association-teardown-prod" ] } ]
   }
  },
  "WeeklyAgentUpdate": {
   "Type": "AWS::SSM::Association",
   "Properties": {
    "Name": "AWS-UpdateSSMAgent",
    "Targets": [ { "Key": "tag:Fleet", "Values": [ "ssm-association-teardown-fleet" ] } ],
    "ScheduleExpression": "cron(0 2 ? * SUN *)"
   }
  }
 },
 "Outputs": {
  "AgentUpdateId": { "Value": { "Ref": "AgentUpdate" } },
  "PatchScanId": { "Value": { "Ref": "PatchScan" } },
  "WeeklyAgentUpdateId": { "Value": { "Ref": "WeeklyAgentUpdate" } }
 }
}"#;

/// One row of the deployed table: the association the stack declared and the output carrying
/// the id Systems Manager minted for it.
const DECLARED: &[(&str, &str)] = &[
    (
        "an association applying the agent update on a schedule",
        "AgentUpdateId",
    ),
    (
        "an association applying a patch scan with parameters and no schedule",
        "PatchScanId",
    ),
    (
        "an association applying the agent update on a cron schedule",
        "WeeklyAgentUpdateId",
    ),
];

/// Deploy [`TEMPLATE`] and look again until the stack reaches a terminal status, which must be
/// `CREATE_COMPLETE`; answer its `StackId` and its outputs.
async fn deployed(router: &MultiServiceRouter) -> (String, BTreeMap<String, String>) {
    let (status, body) = cfn(
        router,
        "CreateStack",
        &[("StackName", STACK), ("TemplateBody", TEMPLATE)],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateStack({STACK:?}) must be accepted, got {status} with {body}"
    );
    let stack_id = opt_element(&body, "StackId").unwrap_or_default();
    assert!(
        !stack_id.is_empty(),
        "CreateStack({STACK:?}) must publish a StackId, got {body}"
    );

    let deadline = Instant::now() + DEADLINE;
    loop {
        let (code, answer) = cfn(router, "DescribeStacks", &[("StackName", &stack_id)]).await;
        assert_eq!(
            code, 200,
            "DescribeStacks({STACK:?}) must answer, got {code} with {answer}"
        );
        let reported = opt_element(&answer, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            let (_, events) = cfn(router, "DescribeStackEvents", &[("StackName", &stack_id)]).await;
            assert_eq!(
                reported, "CREATE_COMPLETE",
                "the stack must reach CREATE_COMPLETE, got {reported:?}; its events were {events}"
            );
            return (stack_id, outputs_of(&answer));
        }
        assert!(
            Instant::now() < deadline,
            "the stack must reach a terminal status; it last reported {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One stack output, or a panic naming what the stack reported.
fn output(outputs: &BTreeMap<String, String>, key: &str) -> String {
    outputs
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("the stack must report the output {key}, got {outputs:?}"))
}

/// Delete the stack and look again until it reports `DELETE_COMPLETE`.
async fn torn_down(router: &MultiServiceRouter, stack_id: &str) {
    let (status, body) = cfn(router, "DeleteStack", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "DeleteStack({STACK:?}) must be accepted, got {status} with {body}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (code, answer) = cfn(router, "DescribeStacks", &[("StackName", stack_id)]).await;
        let reported = if code == 200 {
            opt_element(&answer, "StackStatus").unwrap_or_default()
        } else {
            String::new()
        };
        if reported == "DELETE_COMPLETE" {
            return;
        }
        assert!(
            reported.ends_with("_IN_PROGRESS"),
            "the teardown must be in progress or complete, got {reported:?} with {answer}"
        );
        assert!(
            Instant::now() < deadline,
            "the stack must reach DELETE_COMPLETE; it last reported {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Assert that `operation` refuses the request naming `association_id` with the rule's status,
/// error class and sentence.
async fn refused_naming_the_id(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    association_id: &str,
) {
    let (status, answered) = ssm(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must be refused, got {status} with {answered}"
    );
    let code = error_code(&answered);
    assert_eq!(
        code, ASSOCIATION_DOES_NOT_EXIST,
        "case {case:?}: {operation} must answer {ASSOCIATION_DOES_NOT_EXIST}, got {code:?} in \
         {answered}"
    );
    let expected = does_not_exist(association_id);
    let message = error_message(&answered);
    assert_eq!(
        message, expected,
        "case {case:?}: {operation} must state {expected:?}, got {message:?}"
    );
}

/// RULE: every Systems Manager call that addresses one association by its id answers
/// "Association <AssociationId> does not exist." once the association is gone — here for each
/// association a CloudFormation stack created and its delete removed, under the id the stack
/// published.
///
/// The premise is checked first, so the refusals below are about an association that really
/// was there: each published id resolves its association while the stack holds it.
#[tokio::test]
async fn every_lookup_of_a_stack_removed_association_names_the_id_it_resolved_nothing_for() {
    let router = build_router();
    let (stack_id, outputs) = deployed(&router).await;

    let association_ids: Vec<(&str, String)> = DECLARED
        .iter()
        .map(|(case, key)| (*case, output(&outputs, key)))
        .collect();

    // The premise: each id the stack published is one Systems Manager holds, read back through
    // its own `DescribeAssociation`.
    for (case, association_id) in &association_ids {
        let (status, answered) = ssm(
            &router,
            "DescribeAssociation",
            &json!({ "AssociationId": association_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the stack's association {association_id} must be held, got {status} \
             with {answered}"
        );
        let reported = answered["AssociationDescription"]["AssociationId"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            reported, association_id,
            "case {case:?}: expected the association {association_id:?}, got {reported:?} in \
             {answered}"
        );
    }

    torn_down(&router, &stack_id).await;

    // THE RULE, for every association the stack removed and every call that addresses one by
    // its id.
    for (case, association_id) in &association_ids {
        for (operation, body) in id_addressed_calls(association_id) {
            refused_naming_the_id(&router, case, operation, &body, association_id).await;
        }
    }
}

/// The same rule where the association never belonged to a stack: an id this service's own
/// create minted and its own delete removed, and an id no create ever minted, in both the
/// lower-case and the upper-case hexadecimal form the modelled pattern admits. The sentence is
/// the same, so it reports what the store holds rather than how the id came to resolve nothing.
#[tokio::test]
async fn the_same_sentence_answers_an_id_gone_by_any_other_route() {
    let router = build_router();

    // An association created and then deleted through Systems Manager's own calls.
    let (status, created) = ssm(
        &router,
        "CreateAssociation",
        &json!({
            "Name": "AWS-UpdateSSMAgent",
            "Targets": [ { "Key": "tag:Name", "Values": [ "ssm-association-teardown-node" ] } ],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateAssociation must be served, got {status} with {created}"
    );
    let own = created["AssociationDescription"]["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create reports an AssociationId, got {created}"))
        .to_string();
    let (status, deleted) = ssm(
        &router,
        "DeleteAssociation",
        &json!({ "AssociationId": own }),
    )
    .await;
    assert_eq!(
        status, 200,
        "DeleteAssociation must be served, got {status} with {deleted}"
    );

    // (case, the id sent)
    let rows: [(&str, &str); 4] = [
        ("an id this service's own delete removed", own.as_str()),
        (
            "an id no create ever minted",
            "00000000-0000-4000-8000-000000000000",
        ),
        (
            "an id no create ever minted, in upper-case hexadecimal",
            "ABCDEF01-2345-4678-89AB-CDEF01234567",
        ),
        (
            "another id no create ever minted",
            "7f3b1c2d-4e5f-4a6b-8c9d-0e1f2a3b4c5d",
        ),
    ];

    for (case, association_id) in rows {
        for (operation, body) in id_addressed_calls(association_id) {
            refused_naming_the_id(&router, case, operation, &body, association_id).await;
        }
    }
}
