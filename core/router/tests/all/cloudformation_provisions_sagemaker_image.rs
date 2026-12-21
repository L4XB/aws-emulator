// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack provisions the custom Amazon SageMaker AI IMAGE its template declares,
//! a revised declaration is applied to the image that exists, and deleting the stack takes the
//! image away again.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is one a template may
//! declare, and a declaration of it is deployed by calling the service that OWNS the type — so
//! the submit is answered with a stack id, what the stack publishes for the resource is the
//! identifier that service answered, and a create that service cannot carry through FAILS the
//! resource with that service's own reason and rolls the stack back, never a
//! `Template format error: Unrecognized resource types` refusal of the submit.**
//! `AWS::SageMaker::Image` is where every half of that bites:
//!
//! * the image is addressed by its `ImageName` in every SageMaker call that reaches it
//!   (`DescribeImage`, `UpdateImage`, `DeleteImage`, and `CreateImageVersion` beside them), so a
//!   stack that reported one created while nothing created it publishes a handle every one of
//!   those calls refuses;
//! * `CreateImage` is ACCEPTED whatever the `ImageRoleArn` names and that service builds the
//!   image under the role, so an image whose role the account holds nothing under comes up
//!   `CREATE_FAILED` with SageMaker's own `FailureReason` — which is what the failing resource's
//!   `ResourceStatusReason` has to carry and what rolls the stack back.
//!
//! Three crates have to agree for that to hold (CloudFormation makes the calls, SageMaker serves
//! them, IAM holds the role the image is built under), so the suite lives here rather than in
//! any one of them.
//!
//! The rows differ along what the rule generalises over: which of the type's optional properties
//! the declaration carries (none, the description and the display name, the tag list), the shape
//! of the image's name (hyphenated and dotted), which published return value the output reads
//! (`Ref` and `Fn::GetAtt ImageArn`), and the template spelling (JSON, and YAML with the
//! short-form intrinsics). Every expected value is computed here from what the row declared or
//! read back from the owning service, never from the answer being checked.
//!
//! Every wait polls the CONDITION the rule states; nothing sleeps for a span or asserts how long
//! a step took.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery encoder and the XML/Outputs readers this suite needs already exist in the test
// binary's shared modules; they are shared rather than copied.
use crate::cloudformation_provisions_stack_resources::{outputs_of, xml_text};
use crate::query_wire::{blocks_of, elements, form_encode};

/// The region every request here is signed for, and so the region the stack's resources and
/// their ARNs belong to.
const REGION: &str = "us-west-2";

/// The account id every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// How long a case waits for a stack to reach the status the rule says it reaches.
///
/// GENEROUS on purpose: the only thing under test is WHICH status the stack reaches, never how
/// fast it gets there, so the deadline leaves room for a loaded host and the case polls for the
/// condition rather than sleeping for a span.
const STATUS_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll below waits between two reads of the stack.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The statuses no further transition takes a stack out of: a stack resting in one of these has
/// settled, so a wait for a DIFFERENT one is over — and reporting that straight away is what
/// makes a case that the rule does not hold fail with the stack's own account of why rather than
/// at a deadline.
const SETTLED_STATUSES: &[&str] = &[
    "CREATE_COMPLETE",
    "DELETE_COMPLETE",
    "DELETE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
    "UPDATE_COMPLETE",
    "UPDATE_ROLLBACK_COMPLETE",
];

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The status SageMaker serves a usable image in, and the one it settles an image it could not
/// build into (`ImageStatus`, in that service's own model).
const CREATED: &str = "CREATED";
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
    );
    // An image is BUILT UNDER an IAM role, so the service that holds that role is part of what
    // the stack reaches: whether SageMaker can assume it is what decides the image's own status.
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: this router runs with request authentication
/// off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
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
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Call one SageMaker operation over the awsJson1_1 wire its model declares.
async fn sagemaker(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("api.sagemaker.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("SageMaker.{operation}"))
        .header("authorization", authorization("sagemaker"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The image SageMaker holds under `name`, and the status its read answered.
async fn describe_image(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    sagemaker(router, "DescribeImage", &json!({ "ImageName": name })).await
}

/// Create a stack from `template` and answer its id, failing the case with the response body
/// when the submit is refused — which is the defect this suite pins.
async fn create_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
    extra: &[(&str, &str)],
) -> String {
    let mut members: Vec<(&str, &str)> = vec![
        ("StackName", stack_name),
        ("TemplateBody", template),
        // Every row declares an IAM role beside the image, and some of them name it:
        // `CAPABILITY_NAMED_IAM` is the stronger acknowledgement, which covers both.
        ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
    ];
    members.extend_from_slice(extra);
    let (status, body) = cloudformation(router, "CreateStack", &members).await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected a type AWS publishes to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    xml_text(&body, "StackId").unwrap_or_else(|| panic!("case {case:?}: no <StackId> in {body}"))
}

/// The stack `stack` names, as the response body.
async fn describe_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks for {stack:?}, got {status} with \
         body {body}"
    );
    body
}

/// Read the stack until it reports `wanted`, and answer the body that did.
///
/// The CONDITION is what is waited for, never a span: a stack whose image is still coming up in
/// SageMaker is read again — which is also what drives the deployment's own next pass — until it
/// rests in the status the rule says it reaches, settles in another one, or
/// [`STATUS_DEADLINE`] passes.
async fn stack_resting_in(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    wanted: &str,
) -> String {
    let deadline = Instant::now() + STATUS_DEADLINE;
    loop {
        let body = describe_stack(router, case, stack).await;
        let status = xml_text(&body, "StackStatus").unwrap_or_default();
        if status == wanted {
            return body;
        }
        assert!(
            !SETTLED_STATUSES.contains(&status.as_str()),
            "case {case:?}: expected the stack to reach {wanted:?}, it settled in {status:?} \
             with body {body}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stack to reach {wanted:?}, got {status:?} with body \
             {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The physical resource id the stack reports for one of its logical resources — the handle a
/// client reads off the stack and calls the owning service with.
async fn physical_resource_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "DescribeStackResource",
        &[("StackName", stack), ("LogicalResourceId", logical_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResource for {logical_id:?}, got \
         {status} with body {body}"
    );
    xml_text(&body, "PhysicalResourceId")
        .unwrap_or_else(|| panic!("case {case:?}: no <PhysicalResourceId> in {body}"))
}

/// The `ResourceStatusReason` of every event in which `logical_id` reached `reported` — where a
/// resource an owning service could not bring up records that service's own account of why.
async fn reasons_for(
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
    reported: &str,
) -> Vec<String> {
    let (status, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeStackEvents, got {status} with body {body}"
    );
    blocks_of(&body, "member")
        .into_iter()
        .filter(|event| {
            elements(event, "LogicalResourceId").iter().any(|id| id == logical_id)
                && elements(event, "ResourceStatus").iter().any(|s| s == reported)
        })
        .flat_map(|event| elements(event, "ResourceStatusReason"))
        .collect()
}

/// The ARN an image of `name` carries in this emulator, as the modelled `ImageArn` pattern
/// spells it (`^arn:aws(-[\w]+)*:sagemaker:.+:[0-9]{12}:image/…$`).
fn image_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT_ID}:image/{name}")
}

/// The trust document the role an image is built under carries: SageMaker assumes the role, so
/// its own service principal is the one admitted.
fn sagemaker_trust_document() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "sagemaker.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    })
}

/// The logical ids this suite's templates declare their resources under.
const IMAGE: &str = "StudioImage";
const ROLE: &str = "ImageRole";

/// One row of the table: the image a template declares, and what the rule says the stack must
/// then have created in SageMaker.
struct Row {
    case: &'static str,
    /// The template body, built from the image name the row runs under.
    template: fn(&str) -> String,
    /// The name the row's template gives the image.
    image_name: fn(&str) -> String,
    /// The description and the display name the declaration asks for, where it states them.
    description: Option<&'static str>,
    display_name: Option<&'static str>,
    /// The tags the declaration asks for, as the pairs a read of the image reports.
    tags: &'static [(&'static str, &'static str)],
}

/// The rows: one axis per thing the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "the required pair alone, read through Ref",
        template: |stack| {
            json!({
                "Resources": {
                    ROLE: {
                        "Type": "AWS::IAM::Role",
                        "Properties": {
                            "RoleName": format!("{stack}-role"),
                            "AssumeRolePolicyDocument": sagemaker_trust_document()
                        }
                    },
                    IMAGE: {
                        "Type": "AWS::SageMaker::Image",
                        "Properties": {
                            "ImageName": format!("{stack}-image"),
                            "ImageRoleArn": { "Fn::GetAtt": [ROLE, "Arn"] }
                        }
                    }
                },
                "Outputs": {
                    "Image": { "Value": { "Ref": IMAGE } },
                    "RoleArn": { "Value": { "Fn::GetAtt": [ROLE, "Arn"] } }
                }
            })
            .to_string()
        },
        image_name: |stack| format!("{stack}-image"),
        description: None,
        display_name: None,
        tags: &[],
    },
    Row {
        case: "every optional property and a tag list, read through Fn::GetAtt ImageArn",
        template: |stack| {
            json!({
                "Resources": {
                    ROLE: {
                        "Type": "AWS::IAM::Role",
                        "Properties": { "AssumeRolePolicyDocument": sagemaker_trust_document() }
                    },
                    IMAGE: {
                        "Type": "AWS::SageMaker::Image",
                        "Properties": {
                            "ImageName": format!("{stack}.image.1"),
                            "ImageRoleArn": { "Fn::GetAtt": [ROLE, "Arn"] },
                            "ImageDescription": "the team's base image",
                            "ImageDisplayName": "Base image",
                            "Tags": [{ "Key": "owner", "Value": "studio" }]
                        }
                    }
                },
                "Outputs": {
                    "Image": { "Value": { "Fn::GetAtt": [IMAGE, "ImageArn"] } },
                    "RoleArn": { "Value": { "Fn::GetAtt": [ROLE, "Arn"] } }
                }
            })
            .to_string()
        },
        image_name: |stack| format!("{stack}.image.1"),
        description: Some("the team's base image"),
        display_name: Some("Base image"),
        tags: &[("owner", "studio")],
    },
    Row {
        case: "a display name alone, in YAML with the short-form intrinsics",
        template: |stack| {
            [
                "Resources:".to_string(),
                format!("  {ROLE}:"),
                "    Type: AWS::IAM::Role".to_string(),
                "    Properties:".to_string(),
                "      AssumeRolePolicyDocument:".to_string(),
                "        Version: '2012-10-17'".to_string(),
                "        Statement:".to_string(),
                "          - Effect: Allow".to_string(),
                "            Principal:".to_string(),
                "              Service: sagemaker.amazonaws.com".to_string(),
                "            Action: sts:AssumeRole".to_string(),
                format!("  {IMAGE}:"),
                "    Type: AWS::SageMaker::Image".to_string(),
                "    Properties:".to_string(),
                format!("      ImageName: {stack}-yaml-image"),
                format!("      ImageRoleArn: !GetAtt {ROLE}.Arn"),
                "      ImageDisplayName: Declared in YAML".to_string(),
                "Outputs:".to_string(),
                "  Image:".to_string(),
                format!("    Value: !GetAtt {IMAGE}.ImageArn"),
                "  RoleArn:".to_string(),
                format!("    Value: !GetAtt {ROLE}.Arn"),
                String::new(),
            ]
            .join("\n")
        },
        image_name: |stack| format!("{stack}-yaml-image"),
        description: None,
        display_name: Some("Declared in YAML"),
        tags: &[],
    },
];

/// RULE: a stack's `AWS::SageMaker::Image` is created in SageMaker itself, so the submit is
/// answered with a stack id, the identifier the stack publishes is the ARN that service answered
/// for the image, every declared property reaches that image, and the stack's deletion takes it
/// away.
#[tokio::test]
async fn a_stack_provisions_its_sagemaker_image() {
    let router = build_router();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack_name = format!("image-stack-{index}");
        let template = (row.template)(&stack_name);
        let stack_id = create_stack(&router, case, &stack_name, &template, &[]).await;

        // A new image is answered `CREATING`, so the stack's creation is still open when the
        // create answers: the case waits for the CONDITION the rule states.
        let body = stack_resting_in(&router, case, &stack_name, "CREATE_COMPLETE").await;
        let name = (row.image_name)(&stack_name);
        let expected_arn = image_arn(&name);

        // What the stack PUBLISHES is the ARN SageMaker answered for the image, under its `Ref`
        // and under the one attribute the type publishes alike.
        let outputs = outputs_of(&body);
        let published = outputs
            .get("Image")
            .unwrap_or_else(|| panic!("case {case:?}: no Image output in {body}"))
            .clone();
        assert_eq!(
            published, expected_arn,
            "case {case:?}: expected the published identifier to be {expected_arn:?}, got \
             {published:?}"
        );
        let tracked = physical_resource_id(&router, case, &stack_name, IMAGE).await;
        assert_eq!(
            tracked, expected_arn,
            "case {case:?}: expected the tracked physical id to be {expected_arn:?}, got \
             {tracked:?}"
        );

        // ...and the image really is in SageMaker, under the name the declaration gave it, built
        // under the role the stack created and in the status that service serves a usable image
        // in.
        let (status, described) = describe_image(&router, &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected SageMaker to hold the image {name:?}, got {status} with \
             body {described}"
        );
        for (member, expected) in [
            ("ImageArn", Some(expected_arn.as_str())),
            ("ImageName", Some(name.as_str())),
            ("ImageStatus", Some(CREATED)),
            ("Description", row.description),
            ("DisplayName", row.display_name),
        ] {
            let actual = described.get(member).and_then(Value::as_str);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member} to be {expected:?}, got {actual:?} in \
                 {described}"
            );
        }
        let role_arn = outputs
            .get("RoleArn")
            .unwrap_or_else(|| panic!("case {case:?}: no RoleArn output in {body}"));
        assert_eq!(
            described.get("RoleArn").and_then(Value::as_str),
            Some(role_arn.as_str()),
            "case {case:?}: expected the image to be built under the stack's role {role_arn:?}, \
             got {described}"
        );

        // The tags the declaration asked for are on the image that service holds, beside the
        // ones CloudFormation itself gave it.
        let (status, listed) = sagemaker(
            &router,
            "ListTags",
            &json!({ "ResourceArn": expected_arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListTags, got {status} with body {listed}"
        );
        let reported_tags = listed
            .get("Tags")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (key, value) in row.tags {
            let found = reported_tags.iter().any(|tag| {
                tag.get("Key").and_then(Value::as_str) == Some(*key)
                    && tag.get("Value").and_then(Value::as_str) == Some(*value)
            });
            assert!(
                found,
                "case {case:?}: expected the declared tag {key:?}={value:?} on the image, got \
                 {listed}"
            );
        }

        // Deleting the stack deletes the image: the handle the stack published resolves to
        // nothing once the stack is gone.
        let (status, deleted) =
            cloudformation(&router, "DeleteStack", &[("StackName", &stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
        );
        stack_resting_in(&router, case, &stack_id, "DELETE_COMPLETE").await;
        let (status, gone) = describe_image(&router, &name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the image to be gone with the stack, got {status} with \
             body {gone}"
        );
    }
}

/// RULE: a create the owning service accepts and then cannot carry through fails the RESOURCE
/// with that service's own reason and rolls the stack back — never a refusal of the submit, and
/// never a stack reported `CREATE_COMPLETE`.
///
/// The rows differ along how the declared role fails to let SageMaker build the image: a role
/// the account holds nothing under, and a role it HOLDS whose trust document admits another
/// service's principal only.
#[tokio::test]
async fn an_image_whose_role_sagemaker_cannot_assume_rolls_the_stack_back() {
    let router = build_router();

    // (case, the principal the declared role admits, or `None` for a role nobody holds)
    let rows: &[(&str, Option<&str>)] = &[
        ("a role the account holds nothing under", None),
        ("a role that trusts another service only", Some("ec2.amazonaws.com")),
    ];

    for (index, (case, trusted)) in rows.iter().enumerate() {
        let stack_name = format!("doomed-image-{index}");
        let image_name = format!("{stack_name}-image");
        let absent_role = format!("arn:aws:iam::{ACCOUNT_ID}:role/absent-image-role-{index}");
        let mut resources = json!({
            IMAGE: {
                "Type": "AWS::SageMaker::Image",
                "Properties": {
                    "ImageName": image_name,
                    "ImageRoleArn": absent_role
                }
            }
        });
        if let Some(principal) = trusted {
            // The role is REALLY created, in IAM, by the stack itself, so what SageMaker
            // resolves is a trust document that account holds.
            resources[ROLE] = json!({
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": principal },
                            "Action": "sts:AssumeRole"
                        }]
                    }
                }
            });
            resources[IMAGE]["Properties"]["ImageRoleArn"] =
                json!({ "Fn::GetAtt": [ROLE, "Arn"] });
        }
        let template = json!({
            "Resources": resources,
            "Outputs": { "Image": { "Value": { "Ref": IMAGE } } }
        })
        .to_string();
        let stack_id = create_stack(&router, case, &stack_name, &template, &[]).await;

        // The stack cannot be carried through, so it ends rolled back — with the image's own
        // failure recorded on the resource that did not come up.
        stack_resting_in(&router, case, &stack_id, "ROLLBACK_COMPLETE").await;
        let reasons = reasons_for(&router, &stack_id, IMAGE, "CREATE_FAILED").await;
        let role_named = if trusted.is_some() {
            format!("arn:aws:iam::{ACCOUNT_ID}:role/")
        } else {
            absent_role.clone()
        };
        assert!(
            reasons.iter().any(|reason| {
                reason.contains("Unable to assume role with RoleArn") && reason.contains(&role_named)
            }),
            "case {case:?}: expected the failing resource to carry SageMaker's own reason naming \
             the role, got {reasons:?}"
        );

        // And the rollback took the failed image away: nothing is left behind reporting a
        // resource the stack no longer has.
        let (status, gone) = describe_image(&router, &image_name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the failed image to be gone with the rollback, got {status} \
             with body {gone}"
        );
    }
}

/// RULE: a revised declaration of a property the owning service publishes a call to change is
/// applied to the resource that EXISTS rather than replacing it — and a property the revision no
/// longer states is taken away rather than left in force.
#[tokio::test]
async fn a_revised_image_declaration_is_applied_in_place() {
    let router = build_router();
    let case = "a revised description, display name and role";
    let stack_name = "image-update-stack";
    let image_name = format!("{stack_name}-image");

    let template = |properties: Value| {
        json!({
            "Resources": {
                ROLE: {
                    "Type": "AWS::IAM::Role",
                    "Properties": { "AssumeRolePolicyDocument": sagemaker_trust_document() }
                },
                "SecondRole": {
                    "Type": "AWS::IAM::Role",
                    "Properties": { "AssumeRolePolicyDocument": sagemaker_trust_document() }
                },
                IMAGE: { "Type": "AWS::SageMaker::Image", "Properties": properties }
            },
            "Outputs": {
                "Image": { "Value": { "Ref": IMAGE } },
                "SecondRoleArn": { "Value": { "Fn::GetAtt": ["SecondRole", "Arn"] } }
            }
        })
        .to_string()
    };

    let created = template(json!({
        "ImageName": image_name,
        "ImageRoleArn": { "Fn::GetAtt": [ROLE, "Arn"] },
        "ImageDescription": "the first description",
        "ImageDisplayName": "First"
    }));
    let stack_id = create_stack(&router, case, stack_name, &created, &[]).await;
    let body = stack_resting_in(&router, case, stack_name, "CREATE_COMPLETE").await;
    let second_role = outputs_of(&body)
        .get("SecondRoleArn")
        .unwrap_or_else(|| panic!("case {case:?}: no SecondRoleArn output in {body}"))
        .clone();

    // The revision keeps the image's NAME — so the same image is addressed — restates its
    // description, moves it onto the other role and stops stating a display name at all.
    let revised = template(json!({
        "ImageName": image_name,
        "ImageRoleArn": { "Fn::GetAtt": ["SecondRole", "Arn"] },
        "ImageDescription": "the second description"
    }));
    let (status, updated) = cloudformation(
        &router,
        "UpdateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", &revised),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {updated}"
    );
    stack_resting_in(&router, case, &stack_id, "UPDATE_COMPLETE").await;

    let (status, described) = describe_image(&router, &image_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the image to still be the one the stack created, got {status} \
         with body {described}"
    );
    for (member, expected) in [
        ("ImageName", Some(image_name.as_str())),
        ("Description", Some("the second description")),
        ("RoleArn", Some(second_role.as_str())),
        // The property the revision no longer states is left with NO value, which is what a
        // client then reads for it.
        ("DisplayName", None),
    ] {
        let actual = described.get(member).and_then(Value::as_str);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {member} to be {expected:?}, got {actual:?} in {described}"
        );
    }
    assert_ne!(
        described.get("ImageStatus").and_then(Value::as_str),
        Some(CREATE_FAILED),
        "case {case:?}: expected the updated image to be usable, got {described}"
    );
}
