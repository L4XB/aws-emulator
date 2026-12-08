// SPDX-License-Identifier: CC0-1.0

//! What a stack reports as the `PhysicalResourceId` of a resource whose CREATE FAILED, and of
//! the resources its rollback then took down.
//!
//! RULE: a resource CloudFormation issued a create for keeps reporting the identifier it issued
//! that create under for the rest of the resource's lifecycle, whatever `ResourceStatus` the
//! resource is in — the failure the owning service's refusal left it in, and the deletion the
//! rollback then made. `StackResource$PhysicalResourceId` is "the name or unique identifier
//! that corresponds to a physical instance ID of a resource supported by CloudFormation", and
//! the identifier such a create is issued under is the resource's physical NAME: the one the
//! declaration stated, or the one CloudFormation generated for an unnamed resource
//! (`<stack name>-<logical id>-<unique id>`, the form the CloudFormation user guide publishes
//! for a resource it names itself). The member is absent only where no identifier was ever in
//! force: a create CloudFormation refused before issuing it to anybody, and one whose
//! identifier only the create's own ANSWER could have established — an id the owning service
//! assigns, or an ARN built around the declared name, which
//! `refused_create_leaves_no_physical_id.rs` is the table for.
//!
//! Why it matters: a client that walks a failed deployment to audit or clean up after it has
//! nothing but that identifier to key its follow-up calls on — the owning service's own read of
//! the torn-down resource, a tagging call, a log-group lookup. A resource reported with no
//! identifier at all is indistinguishable from one CloudFormation never attempted, so the
//! client either breaks on the missing member or silently reports a teardown it never checked.
//!
//! The rows differ along what the rule generalises over: whether the declaration NAMED the
//! resource or left CloudFormation to name it, which `ResourceStatus` the resource settles in
//! (the rollback's `DELETE_COMPLETE`, and the `CREATE_FAILED` a `DisableRollback` create rests
//! in), the resource TYPE and the service that refused it, and whether CloudFormation issued
//! the create at all — a declaration whose name another resource of the same stack already
//! holds is refused by CloudFormation itself, so that one resource reports no identifier while
//! the one it collided with reports its own.
//!
//! Every reader of the record is held to the same answer — `DescribeStackResources`,
//! `DescribeStackResource` and `ListStackResources` — because they all report the one record
//! the deployment wrote. Nothing here sleeps for a span the emulator owes: every wait polls for
//! the CONDITION under this target's shared deadlines.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::failed_resource_reason;
use crate::implicit_log_group_collision::refusal as json_refusal;
use crate::stack_declared_function_identity::{get_function, inline_source};
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, member, router, settled_stack, xml_blocks, xml_text,
    ACCOUNT_ID, REGION,
};

/// The logical ids the templates below declare.
const ROLE_LOGICAL_ID: &str = "ExecRole";
const FUNCTION_LOGICAL_ID: &str = "Fn";
const FIRST_PARAMETER_LOGICAL_ID: &str = "ParamFirst";
const SECOND_PARAMETER_LOGICAL_ID: &str = "ParamSecond";

/// The resource types the rows declare.
const ROLE_TYPE: &str = "AWS::IAM::Role";
const FUNCTION_TYPE: &str = "AWS::Lambda::Function";
const PARAMETER_TYPE: &str = "AWS::SSM::Parameter";

/// The runtime and handler every declared function carries, and so the language of its inline
/// source.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";

/// The service principal a function's execution role must grant `sts:AssumeRole` to for AWS
/// Lambda to be handed the role, and one it cannot be handed under: Amazon EC2's.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";
const EC2_PRINCIPAL: &str = "ec2.amazonaws.com";

/// How AWS Lambda refuses a read of a function it does not hold: the modelled
/// `ResourceNotFoundException` (httpError 404) and the fixed text of its message, whose one
/// variable part is the ARN of the function the request named.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const FUNCTION_NOT_FOUND_PREFIX: &str = "Function not found: ";

/// How many characters the unique segment of a name CloudFormation generated carries here, and
/// the alphabet it is written over.
///
/// The FORM is what the rule fixes — the user guide's `<stack name>-<logical id>-<unique id>`,
/// of which the unique segment is this emulator's own fixed-width hexadecimal run
/// (`state::template::naming_rules`) — because no request fixes those characters: they are
/// derived from the stack's id, which is minted per create.
const UNIQUE_SEGMENT_CHARS: usize = 12;

/// What the stack must report as one resource's `PhysicalResourceId`.
#[derive(Debug, Clone, Copy)]
enum Identity<'a> {
    /// Exactly the identifier the declaration itself stated.
    Stated(&'a str),
    /// The name CloudFormation generated for an unnamed resource, asserted on its FORM.
    Generated,
    /// No identifier at all: the member is absent, because none was ever in force.
    Absent,
}

/// One resource a row's stack must report, and what it must report about it.
struct Expected<'a> {
    logical_id: &'a str,
    resource_type: &'a str,
    /// The `ResourceStatus` the settled stack reports it at.
    status: &'a str,
    identity: Identity<'a>,
    /// The refusal the resource's own `CREATE_FAILED` event must carry, for a resource this
    /// deployment failed on.
    failure: Option<&'a str>,
    /// Whether AWS Lambda must then refuse a read of the reported identifier, which is the
    /// follow-up call the identifier exists for.
    probe_lambda: bool,
}

/// One row of the table.
struct Case<'a> {
    case: &'a str,
    stack: &'a str,
    template: String,
    /// What `CreateStack` carries beside the template.
    extra: Vec<(String, String)>,
    /// The `StackStatus` the stack settles on.
    settles_on: &'a str,
    resources: Vec<Expected<'a>>,
}

/// The trust policy a row's execution role is declared with: `sts:AssumeRole` granted to the ONE
/// service principal named.
fn trust_policy_for(principal: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": principal},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// A template declaring an execution role and one function that runs as it: the shape a client
/// deploys a function by, with the trust policy and the `FunctionName` the row states.
fn function_template(principal: &str, declared_name: Option<&str>) -> String {
    let mut properties = json!({
        "Runtime": RUNTIME,
        "Handler": HANDLER,
        "Role": {"Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"]},
        "Code": {"ZipFile": inline_source(RUNTIME)},
    });
    if let Some(name) = declared_name {
        properties["FunctionName"] = json!(name);
    }
    let mut resources = Map::new();
    resources.insert(
        ROLE_LOGICAL_ID.to_string(),
        json!({
            "Type": ROLE_TYPE,
            "Properties": {"AssumeRolePolicyDocument": trust_policy_for(principal)},
        }),
    );
    resources.insert(
        FUNCTION_LOGICAL_ID.to_string(),
        json!({"Type": FUNCTION_TYPE, "Properties": properties}),
    );
    json!({"Resources": Value::Object(resources)}).to_string()
}

/// A template whose two parameters resolve to ONE name: the second declaration asks for a name
/// the first resource of the same stack already holds, which CloudFormation refuses itself —
/// nothing is asked of AWS Systems Manager for it.
fn colliding_parameters_template(name: &str) -> String {
    let mut resources = Map::new();
    for (logical_id, value) in [
        (FIRST_PARAMETER_LOGICAL_ID, "first"),
        (SECOND_PARAMETER_LOGICAL_ID, "second"),
    ] {
        resources.insert(
            logical_id.to_string(),
            json!({
                "Type": PARAMETER_TYPE,
                "Properties": {"Name": name, "Type": "String", "Value": value},
            }),
        );
    }
    json!({"Resources": Value::Object(resources)}).to_string()
}

/// One resource as a reader of the record reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    resource_type: String,
    status: String,
    /// `None` where the reader reported no `PhysicalResourceId` member at all.
    physical_resource_id: Option<String>,
}

/// Read one resource out of an answer that carries a block per resource, by logical id.
fn reported_in(body: &str, logical_id: &str) -> Option<Reported> {
    xml_blocks(body, "member")
        .into_iter()
        .find(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|entry| Reported {
            resource_type: xml_text(&entry, "ResourceType").unwrap_or_default(),
            status: xml_text(&entry, "ResourceStatus").unwrap_or_default(),
            physical_resource_id: xml_text(&entry, "PhysicalResourceId"),
        })
}

/// What `DescribeStackResources` reports for one logical id.
async fn described_resources(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Reported {
    let (code, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources({stack}) must answer 200, got {code} {body}"
    );
    reported_in(&body, logical_id).unwrap_or_else(|| {
        panic!("case {case:?}: DescribeStackResources reported no {logical_id}, got {body}")
    })
}

/// What `DescribeStackResource` reports for one logical id — the single-resource reader, whose
/// `StackResourceDetail` is one block rather than a list.
async fn described_resource(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Reported {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource({stack}, {logical_id}) must answer 200, got \
         {code} {body}"
    );
    Reported {
        resource_type: xml_text(&body, "ResourceType").unwrap_or_default(),
        status: xml_text(&body, "ResourceStatus").unwrap_or_default(),
        physical_resource_id: xml_text(&body, "PhysicalResourceId"),
    }
}

/// What `ListStackResources` reports for one logical id.
async fn listed_resource(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Reported {
    let (code, body) = call(router, "ListStackResources", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListStackResources({stack}) must answer 200, got {code} {body}"
    );
    reported_in(&body, logical_id).unwrap_or_else(|| {
        panic!("case {case:?}: ListStackResources reported no {logical_id}, got {body}")
    })
}

/// Assert the identifier a reader reported is the one the row's rule asks for.
fn assert_identity(
    case: &str,
    reader: &str,
    logical_id: &str,
    stack: &str,
    identity: Identity<'_>,
    reported: Option<&str>,
) {
    match identity {
        Identity::Stated(stated) => assert_eq!(
            reported,
            Some(stated),
            "case {case:?}: {reader} must report {logical_id}'s stated identifier \
             {stated:?}, got {reported:?}"
        ),
        Identity::Generated => {
            let prefix = format!("{stack}-{logical_id}-");
            let unique = reported
                .and_then(|physical| physical.strip_prefix(&prefix))
                .map(str::to_string);
            let well_formed = unique.as_deref().is_some_and(|unique| {
                unique.len() == UNIQUE_SEGMENT_CHARS
                    && unique
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
            });
            assert!(
                well_formed,
                "case {case:?}: {reader} must report {logical_id}'s generated name \
                 {prefix:?} plus {UNIQUE_SEGMENT_CHARS} uppercase hexadecimal characters, got \
                 {reported:?}"
            );
        }
        Identity::Absent => assert_eq!(
            reported, None,
            "case {case:?}: {reader} must report no PhysicalResourceId for {logical_id}, whose \
             create was never issued, got {reported:?}"
        ),
    }
}

/// Assert AWS Lambda holds nothing under `function`, and refuses the read as its model declares
/// — the follow-up call a client makes with the identifier the stack reported.
async fn assert_no_function(router: &MultiServiceRouter, case: &str, function: &str) {
    let (code, body) = get_function(router, function).await;
    assert_eq!(
        code, 404,
        "case {case:?}: expected AWS Lambda to hold no function {function:?}, got {code} with \
         {body}"
    );
    let expected = (
        RESOURCE_NOT_FOUND.to_string(),
        format!(
            "{FUNCTION_NOT_FOUND_PREFIX}arn:aws:lambda:{REGION}:{ACCOUNT_ID}:function:{function}"
        ),
    );
    let answered = json_refusal(&body);
    assert_eq!(
        answered, expected,
        "case {case:?}: expected the modelled refusal {expected:?}, got {answered:?} ({body})"
    );
}

#[tokio::test]
async fn a_resource_cloudformation_acted_on_keeps_reporting_its_physical_id() {
    // The refusal AWS Lambda answers a create whose execution role it cannot be handed, which
    // is the resource's own failure: the fixed sentence that service words it with, which the
    // reason quotes inside CloudFormation's own handler envelope — asserted on that sentence
    // rather than on the whole envelope, whose request tokens are minted per call.
    let unassumable_role = "The role defined for the function cannot be assumed by Lambda.";
    let stated_function_name = "rolled-back-stated-function";
    let stated_parameter_name = "/rolled-back/collide";
    let cases = vec![
        Case {
            // The reported shape: a function CloudFormation named itself, refused by AWS
            // Lambda, taken down again by the rollback — the resource, and the role it was
            // declared to run as, both reported at `DELETE_COMPLETE`.
            case: "a generated function name, rolled back to DELETE_COMPLETE",
            stack: "rollback-keeps-generated-id",
            template: function_template(EC2_PRINCIPAL, None),
            extra: acknowledging_iam(&[]),
            settles_on: status::ROLLBACK_COMPLETE,
            resources: vec![
                Expected {
                    logical_id: FUNCTION_LOGICAL_ID,
                    resource_type: FUNCTION_TYPE,
                    status: resource_status::DELETE_COMPLETE,
                    identity: Identity::Generated,
                    failure: Some(unassumable_role),
                    probe_lambda: true,
                },
                Expected {
                    // The control beside it: a resource that really WAS created and then
                    // deleted by the same rollback goes on reporting its own identifier.
                    logical_id: ROLE_LOGICAL_ID,
                    resource_type: ROLE_TYPE,
                    status: resource_status::DELETE_COMPLETE,
                    identity: Identity::Generated,
                    failure: None,
                    probe_lambda: false,
                },
            ],
        },
        Case {
            // The same refusal with the name STATED, and `DisableRollback` leaving the failed
            // resource where it is: the identifier is reported at `CREATE_FAILED` too, so what
            // it does not depend on is the resource's status.
            case: "a stated function name, left at CREATE_FAILED by DisableRollback",
            stack: "failed-create-keeps-stated-id",
            template: function_template(EC2_PRINCIPAL, Some(stated_function_name)),
            extra: acknowledging_iam(&[member("DisableRollback", "true")]),
            settles_on: status::CREATE_FAILED,
            resources: vec![
                Expected {
                    logical_id: FUNCTION_LOGICAL_ID,
                    resource_type: FUNCTION_TYPE,
                    status: resource_status::CREATE_FAILED,
                    identity: Identity::Stated(stated_function_name),
                    failure: Some(unassumable_role),
                    probe_lambda: true,
                },
                Expected {
                    logical_id: ROLE_LOGICAL_ID,
                    resource_type: ROLE_TYPE,
                    status: resource_status::CREATE_COMPLETE,
                    identity: Identity::Generated,
                    failure: None,
                    probe_lambda: false,
                },
            ],
        },
        Case {
            // The other side of the rule: the second declaration's create was never ISSUED —
            // CloudFormation refused it itself, because the name belongs to the resource that
            // already holds it — so that resource reports NO identifier, while the one it
            // collided with reports the stated name it really held.
            case: "a name another resource of the stack holds, so no create was issued",
            stack: "collision-reports-no-id",
            template: colliding_parameters_template(stated_parameter_name),
            extra: Vec::new(),
            settles_on: status::ROLLBACK_COMPLETE,
            resources: vec![
                Expected {
                    logical_id: SECOND_PARAMETER_LOGICAL_ID,
                    resource_type: PARAMETER_TYPE,
                    status: resource_status::DELETE_COMPLETE,
                    identity: Identity::Absent,
                    failure: Some("already exists in stack"),
                    probe_lambda: false,
                },
                Expected {
                    logical_id: FIRST_PARAMETER_LOGICAL_ID,
                    resource_type: PARAMETER_TYPE,
                    status: resource_status::DELETE_COMPLETE,
                    identity: Identity::Stated(stated_parameter_name),
                    failure: None,
                    probe_lambda: false,
                },
            ],
        },
    ];

    for case in &cases {
        let router = router();
        let (code, created) =
            create_stack(&router, case.stack, &case.template, &case.extra).await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must answer 200, got {code}: {created}",
            case.case
        );
        let described = settled_stack(&router, case.case, case.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled, case.settles_on,
            "case {:?}: the stack must settle on {}, got {settled:?} with {described}",
            case.case, case.settles_on
        );

        for expected in &case.resources {
            // The record the three per-resource readers share: each must report the same
            // identifier for the resource, because each reports that one record.
            let describe_all =
                described_resources(&router, case.case, case.stack, expected.logical_id).await;
            let describe_one =
                described_resource(&router, case.case, case.stack, expected.logical_id).await;
            let listed = listed_resource(&router, case.case, case.stack, expected.logical_id).await;
            for (reader, reported) in [
                ("DescribeStackResources", &describe_all),
                ("DescribeStackResource", &describe_one),
                ("ListStackResources", &listed),
            ] {
                assert_eq!(
                    reported.resource_type, expected.resource_type,
                    "case {:?}: {reader} must report {}'s declared type, got {reported:?}",
                    case.case, expected.logical_id
                );
                assert_eq!(
                    reported.status, expected.status,
                    "case {:?}: {reader} must report {} at {}, got {reported:?}",
                    case.case, expected.logical_id, expected.status
                );
                assert_identity(
                    case.case,
                    reader,
                    expected.logical_id,
                    case.stack,
                    expected.identity,
                    reported.physical_resource_id.as_deref(),
                );
            }

            if let Some(refusal) = expected.failure {
                // ...and the resource really failed where the rule says it did: the reason its
                // own event carries is the refusal, so the identifier above is the one a
                // resource the deployment could not make goes on reporting.
                let reason = failed_resource_reason(
                    case.case,
                    &router,
                    REGION,
                    case.stack,
                    expected.logical_id,
                    resource_status::CREATE_FAILED,
                )
                .await;
                assert!(
                    reason.contains(refusal),
                    "case {:?}: {}'s CREATE_FAILED event must carry {refusal:?}, got {reason:?}",
                    case.case,
                    expected.logical_id
                );
            }

            if expected.probe_lambda {
                let function = describe_all
                    .physical_resource_id
                    .clone()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {:?}: {} must report an identifier to probe",
                            case.case, expected.logical_id
                        )
                    });
                assert_no_function(&router, case.case, &function).await;
            }
        }
    }
}

#[tokio::test]
async fn a_function_whose_role_lambda_can_assume_is_reported_created_under_the_same_identity() {
    // The positive control of the same rule, differing in ONE thing: the trust policy lets AWS
    // Lambda be handed the role, so the create is ACCEPTED — the identifier CloudFormation
    // issued it under is the one the completed stack reports, and AWS Lambda answers for it.
    let case = "a function whose execution role AWS Lambda can be handed";
    let stack = "created-function-keeps-its-id";
    let router = router();
    let template = function_template(LAMBDA_PRINCIPAL, None);
    let (code, created) = create_stack(&router, stack, &template, &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code}: {created}"
    );
    let described = settled_stack(&router, case, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?} with {described}"
    );

    let reported = described_resources(&router, case, stack, FUNCTION_LOGICAL_ID).await;
    assert_eq!(
        reported.status,
        resource_status::CREATE_COMPLETE,
        "case {case:?}: the function must be reported created, got {reported:?}"
    );
    assert_identity(
        case,
        "DescribeStackResources",
        FUNCTION_LOGICAL_ID,
        stack,
        Identity::Generated,
        reported.physical_resource_id.as_deref(),
    );
    let function = reported
        .physical_resource_id
        .clone()
        .expect("the generated name asserted just above");
    let (code, answered) = get_function(&router, &function).await;
    assert_eq!(
        code, 200,
        "case {case:?}: AWS Lambda must hold the function the stack reported as \
         {function:?}, got {code} with {answered}"
    );
}
