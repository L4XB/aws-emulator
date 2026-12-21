// SPDX-License-Identifier: CC0-1.0

//! Renaming a stack's `AWS::CodePipeline::Pipeline` onto a name ANOTHER pipeline of the
//! account already holds, end to end over the wire each service speaks.
//!
//! RULE: a pipeline's `Name` is the value every CodePipeline call addresses it by, so a
//! declaration that changes it REPLACES the resource — and the replacement's create reaches
//! that service while every pipeline it already holds is still there. A name the account
//! already holds is therefore refused (`CreatePipeline` models `PipelineNameInUseException`
//! for exactly that), and a pipeline somebody else created is never one a deployment takes
//! over: the resource fails in the `AlreadyExists` class a client branches on, the stack rolls
//! back onto the pipeline it had, and the pipeline holding the name keeps its version, its
//! structure and its tags.
//!
//! The rows differ along WHO holds the name — a pipeline created outside any stack through
//! CodePipeline's own `CreatePipeline`, and a pipeline another live stack of the Region
//! manages — and along the holder's own shape (its stage list and its tag set), because what
//! refuses the replacement is the name being taken in the ACCOUNT rather than anything about
//! who took it or what they declared. Each holder answers with the diagnosis its own holder can
//! give: CloudFormation replaces the owning service's report with its own sentence naming the
//! STACK that manages the name, which is the half that service cannot say, and only for the
//! class a name in use falls in.
//!
//! No expected value is read out of the answer being checked: each holder's structure and tags
//! are what the row stated for it, and the version is the 1 a created pipeline carries.
//! Everything goes through the one router `harness.rs` builds, over each service's own wire —
//! awsQuery for CloudFormation, awsJson1.1 for CodePipeline.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    physical_name, resource_status, status,
};

use crate::harness::{
    call, create_stack, failed_resource_reason, member, physical_resource_id, router,
    settled_stack_status, xml_text, REGION,
};
use crate::lambda_function_stack_tags::tag_members;
use crate::stack_lifecycle::{acknowledging_iam, resource_event_statuses, ACCOUNT_ID};

/// The logical ids every template here declares its resources under.
const PIPELINE_LOGICAL_ID: &str = "Pipeline";
const STORE_LOGICAL_ID: &str = "Store";
const ROLE_LOGICAL_ID: &str = "PipelineRole";

/// The `X-Amz-Target` prefix CodePipeline's OPERATIONS.md records.
const CODEPIPELINE_TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The `HandlerErrorCode` class a resource handler puts a name already in use in — the one a
/// client branches on to rename the resource rather than to retry the deployment.
const ALREADY_EXISTS: &str = "AlreadyExists";

/// One CodePipeline request, over the awsJson1.1 wire its model declares.
async fn codepipeline(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/codepipeline/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://codepipeline.{REGION}.amazonaws.com/"))
        .header("host", format!("codepipeline.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{CODEPIPELINE_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization)
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed CodePipeline request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// What CodePipeline holds for the pipeline `name` names: its version and its stage names, as
/// the one read every assertion here is taken by.
async fn reported_pipeline(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> (i64, Vec<String>) {
    let (code, read) = codepipeline(router, "GetPipeline", &json!({ "name": name })).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetPipeline({name:?}) must answer 200, got {code} {read}"
    );
    let pipeline = read.get("pipeline").cloned().unwrap_or(Value::Null);
    let version = pipeline.get("version").and_then(Value::as_i64).unwrap_or(0);
    let stages = pipeline
        .get("stages")
        .and_then(Value::as_array)
        .map(|stages| {
            stages
                .iter()
                .map(|stage| {
                    stage
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    (version, stages)
}

/// The tags CodePipeline holds on the pipeline `name` names, as the map a client reads.
async fn held_tags(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> BTreeMap<String, String> {
    let arn = format!("arn:aws:codepipeline:{REGION}:{ACCOUNT_ID}:{name}");
    let (code, read) =
        codepipeline(router, "ListTagsForResource", &json!({ "resourceArn": arn })).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListTagsForResource({arn:?}) must answer 200, got {code} {read}"
    );
    read.get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some((
                        tag.get("key")?.as_str()?.to_string(),
                        tag.get("value")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A trust policy the declared role carries, so CodePipeline can assume it — without which
/// that service refuses the declaration outright.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "codepipeline.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    })
}

/// The stages a declaration of `stage_count` stages holds: a source stage and one deploy stage
/// per further stage, each writing into the artifact store the template names.
fn stages(stage_count: usize, store: Value) -> Vec<Value> {
    let mut declared = vec![json!({
        "Name": "Source",
        "Actions": [{
            "Name": "Fetch",
            "ActionTypeId": {
                "Category": "Source", "Owner": "AWS", "Provider": "S3", "Version": "1"
            },
            "Configuration": {
                "S3Bucket": store,
                "S3ObjectKey": "source.zip",
                "PollForSourceChanges": "false"
            },
            "OutputArtifacts": [{ "Name": "SourceOut" }],
            "RunOrder": 1
        }]
    })];
    for index in 1..stage_count {
        declared.push(json!({
            "Name": format!("Deploy{index}"),
            "Actions": [{
                "Name": format!("Ship{index}"),
                "ActionTypeId": {
                    "Category": "Deploy", "Owner": "AWS", "Provider": "S3", "Version": "1"
                },
                "Configuration": {
                    "BucketName": store,
                    "ObjectKey": format!("shipped-{index}.zip"),
                    "Extract": "false"
                },
                "InputArtifacts": [{ "Name": "SourceOut" }],
                "RunOrder": 1
            }]
        }));
    }
    declared
}

/// The stage names a declaration of `stage_count` stages reports, which is what the live
/// pipeline must still report wherever nothing changed it.
fn stage_names(stage_count: usize) -> Vec<String> {
    let mut names = vec!["Source".to_string()];
    for index in 1..stage_count {
        names.push(format!("Deploy{index}"));
    }
    names
}

/// The same stages as the MODEL spells their members, for the holder created through
/// CodePipeline's own API: a `PipelineDeclaration`'s members are lower camel case, where a
/// template states the same structure with each member's initial letter capitalised — which is
/// the one difference between the two declarations ([`stages`] builds the template's).
fn wire_stages(stage_count: usize, store: &str) -> Vec<Value> {
    let mut declared = vec![json!({
        "name": "Source",
        "actions": [{
            "name": "Fetch",
            "actionTypeId": {
                "category": "Source", "owner": "AWS", "provider": "S3", "version": "1"
            },
            "configuration": {
                "S3Bucket": store,
                "S3ObjectKey": "source.zip",
                "PollForSourceChanges": "false"
            },
            "outputArtifacts": [{ "name": "SourceOut" }],
            "runOrder": 1
        }]
    })];
    for index in 1..stage_count {
        declared.push(json!({
            "name": format!("Deploy{index}"),
            "actions": [{
                "name": format!("Ship{index}"),
                "actionTypeId": {
                    "category": "Deploy", "owner": "AWS", "provider": "S3", "version": "1"
                },
                "configuration": {
                    "BucketName": store,
                    "ObjectKey": format!("shipped-{index}.zip"),
                    "Extract": "false"
                },
                "inputArtifacts": [{ "name": "SourceOut" }],
                "runOrder": 1
            }]
        }));
    }
    declared
}

/// The template a stack deploys: the artifact store, the role the pipeline runs under, and the
/// pipeline itself under `pipeline` with `stage_count` stages.
fn template(
    stack: &str,
    pipeline: &str,
    stage_count: usize,
    tags: &[(&str, &str)],
) -> String {
    let mut properties = json!({
        "Name": pipeline,
        "RoleArn": { "Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"] },
        "ArtifactStore": { "Type": "S3", "Location": { "Ref": STORE_LOGICAL_ID } },
        "Stages": stages(stage_count, json!({ "Ref": STORE_LOGICAL_ID }))
    });
    if !tags.is_empty() {
        properties["Tags"] = Value::Array(
            tags.iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect(),
        );
    }
    json!({
        "Resources": {
            STORE_LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": format!("{stack}-store") }
            },
            ROLE_LOGICAL_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": format!("{stack}-role"),
                    "AssumeRolePolicyDocument": trust_policy()
                }
            },
            PIPELINE_LOGICAL_ID: {
                "Type": "AWS::CodePipeline::Pipeline",
                "Properties": properties
            }
        }
    })
    .to_string()
}

/// Deploy `body` as a new stack, wait for it to settle and answer the `StackId` it reported.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    body: &str,
) -> String {
    let (code, answered) =
        create_stack(router, stack, body, &acknowledging_iam(&tag_members(&[]))).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack({stack}) must be accepted, got {code} {answered}"
    );
    let stack_id = xml_text(&answered, "StackId").unwrap_or_default();
    let settled = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected {stack} to deploy, got {settled:?}"
    );
    stack_id
}

/// Create the holder pipeline through CodePipeline's OWN `CreatePipeline`, outside any stack:
/// the declaration the row states for it, with the tags it states beside it.
///
/// `role_arn` is a role CodePipeline can assume — that service refuses a declaration naming one
/// it cannot — so the holder runs under the role the stack under test already deployed.
async fn create_pipeline_directly(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    stage_count: usize,
    tags: &[(&str, &str)],
) {
    let request = json!({
        "pipeline": {
            "name": name,
            "roleArn": role_arn,
            "artifactStore": { "type": "S3", "location": format!("{name}-store") },
            "stages": wire_stages(stage_count, &format!("{name}-store"))
        },
        "tags": tags
            .iter()
            .map(|(key, value)| json!({ "key": key, "value": value }))
            .collect::<Vec<Value>>()
    });
    let (code, answered) = codepipeline(router, "CreatePipeline", &request).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreatePipeline({name:?}) must be accepted, got {code} {answered}"
    );
}

/// One row: who holds the name the rename asks for, and what that holder looks like.
struct Row {
    case: &'static str,
    /// The stack whose pipeline the update renames.
    stack: &'static str,
    /// The stack that manages the holder, or `None` where the holder was created outside any
    /// stack through CodePipeline's own API.
    holder_stack: Option<&'static str>,
    /// How many stages the holder's own declaration states, and the tags it carries.
    holder_stages: usize,
    holder_tags: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "the name is held by a pipeline created outside any stack",
        stack: "cpheld-outside",
        holder_stack: None,
        holder_stages: 3,
        holder_tags: &[("app", "orders"), ("tier", "gold")],
    },
    Row {
        case: "the name is held by a pipeline another live stack manages",
        stack: "cpheld-other-stack",
        holder_stack: Some("cpheld-holder-stack"),
        holder_stages: 2,
        holder_tags: &[],
    },
];

/// The name the holder of a row carries, and so the name its rename asks for.
fn held_name(row: &Row) -> String {
    format!("{}-holder", row.stack)
}

/// The name the renamed stack's own pipeline was deployed under.
fn deployed_name(row: &Row) -> String {
    format!("{}-flow", row.stack)
}

/// How many stages the renamed stack's own pipeline declares — two, so a holder that declares
/// a different number tells the two structures apart.
const DEPLOYED_STAGES: usize = 2;

#[tokio::test]
async fn a_rename_onto_a_held_pipeline_name_fails_and_leaves_the_holder_alone() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let held = held_name(row);
        let deployed_pipeline = deployed_name(row);

        // The stack under test, deployed under its own pipeline name.
        let body = template(row.stack, &deployed_pipeline, DEPLOYED_STAGES, &[]);
        deployed(&router, case, row.stack, &body).await;

        // The holder of the name, brought up the way this row states: through another stack of
        // the Region, or through CodePipeline's own API outside any stack.
        let holder_stack_id = match row.holder_stack {
            Some(holder_stack) => {
                let body = template(holder_stack, &held, row.holder_stages, row.holder_tags);
                Some(deployed(&router, case, holder_stack, &body).await)
            }
            None => {
                create_pipeline_directly(
                    &router,
                    case,
                    &held,
                    &format!("arn:aws:iam::{ACCOUNT_ID}:role/{}-role", row.stack),
                    row.holder_stages,
                    row.holder_tags,
                )
                .await;
                None
            }
        };

        // ...and the same template renaming its pipeline onto the name the holder has, which is
        // a change to the one value every call on a pipeline addresses it by.
        let renaming = template(row.stack, &held, DEPLOYED_STAGES, &[]);
        let mut members = vec![
            member("StackName", row.stack),
            member("TemplateBody", &renaming),
        ];
        members.extend(acknowledging_iam(&[]));
        let (code, answered) = call(&router, "UpdateStack", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack({}) must be accepted, got {code} {answered}",
            row.stack
        );

        // THE RULE: the replacement's create is refused, so the update does not go through.
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the rename to roll the stack back, got {settled:?}"
        );

        // ONE failure event on the logical resource, reported as an UPDATE of it.
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            PIPELINE_LOGICAL_ID,
            resource_status::UPDATE_FAILED,
        )
        .await;
        let statuses = resource_event_statuses(&router, case, row.stack, PIPELINE_LOGICAL_ID).await;
        let failures = statuses
            .iter()
            .filter(|reported| *reported == resource_status::UPDATE_FAILED)
            .count();
        assert_eq!(
            failures, 1,
            "case {case:?}: expected one {} event for {PIPELINE_LOGICAL_ID}, got {statuses:?}",
            resource_status::UPDATE_FAILED
        );
        // ...carrying the diagnosis whoever holds the name can give: CloudFormation's own
        // sentence naming the stack that manages it, or — for a name held outside every stack —
        // the provider's own report of the collision in the class a client branches on.
        match &holder_stack_id {
            Some(stack_id) => {
                let sentence = physical_name::already_exists_in_stack(&held, stack_id);
                assert!(
                    reason.contains(&sentence),
                    "case {case:?}: expected the failure to report {sentence:?}, got {reason:?}"
                );
            }
            None => {
                let sentence = format!("Pipeline '{held}' already exists");
                assert!(
                    reason.contains(&sentence),
                    "case {case:?}: expected the failure to report {sentence:?}, got {reason:?}"
                );
                assert!(
                    reason.contains(&format!("HandlerErrorCode: {ALREADY_EXISTS}")),
                    "case {case:?}: expected the failure to carry HandlerErrorCode: \
                     {ALREADY_EXISTS}, got {reason:?}"
                );
            }
        }

        // The stack is back on the pipeline it had: the resource keeps the name it was deployed
        // under, and CodePipeline still holds that pipeline with the structure it was created
        // with, at the version a created pipeline carries.
        let reported = physical_resource_id(&router, case, row.stack, PIPELINE_LOGICAL_ID).await;
        assert_eq!(
            reported, deployed_pipeline,
            "case {case:?}: expected {PIPELINE_LOGICAL_ID} to keep the pipeline it was deployed \
             under, got {reported:?}"
        );
        let (version, reported_stages) =
            reported_pipeline(&router, case, &deployed_pipeline).await;
        assert_eq!(
            (version, reported_stages),
            (1, stage_names(DEPLOYED_STAGES)),
            "case {case:?}: expected the stack's own pipeline to be untouched at version 1 with \
             {:?}",
            stage_names(DEPLOYED_STAGES)
        );

        // ...and the pipeline holding the name was never read into the stack nor rewritten: it
        // keeps its version, the structure its own declaration states and its own tags.
        let (version, reported_stages) = reported_pipeline(&router, case, &held).await;
        assert_eq!(
            (version, reported_stages),
            (1, stage_names(row.holder_stages)),
            "case {case:?}: expected the holder to be untouched at version 1 with {:?}",
            stage_names(row.holder_stages)
        );
        let tags = held_tags(&router, case, &held).await;
        let expected: BTreeMap<String, String> = row
            .holder_tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert!(
            expected.iter().all(|(key, value)| tags.get(key) == Some(value)),
            "case {case:?}: expected the holder to keep the tags {expected:?}, got {tags:?}"
        );
    }
}
