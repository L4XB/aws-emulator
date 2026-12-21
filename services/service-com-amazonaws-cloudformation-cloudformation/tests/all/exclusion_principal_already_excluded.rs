// SPDX-License-Identifier: CC0-1.0

//! What a stack reports ON ITSELF when a declared `AWS::ECR::PullTimeUpdateExclusion` names a
//! principal the private registry ALREADY excludes, end to end over the awsQuery wire.
//!
//! RULE: a name conflict CloudFormation itself establishes about a resource that was ALREADY
//! THERE when a stack operation began is a failure of the checks it runs BEFORE provisioning,
//! whichever stage of the operation reached it — the pre-deployment existence check that reads
//! the owning service, or the deployment itself over CloudFormation's own record of which stack
//! holds which name — so the stack's own `CREATE_FAILED` event reports it as the ONE summary
//! every pre-deployment validation reports (`DetailedStatus` `VALIDATION_FAILED`, the count of
//! errors the checks found and the pointer at `DescribeEvents`), while each finding's own
//! diagnosis stays on the `NAME_CONFLICT_VALIDATION` result `DescribeEvents` carries for the
//! resource it was applied to. The resource that was already there is untouched by the refused
//! deployment.
//!
//! Why it matters: a client reads the stack-level failure reason to learn why a rollback
//! happened, and whether to call `DescribeEvents` for the per-resource detail — which is
//! exactly what that sentence instructs. With no such event the rollback is unexplained.
//!
//! The rows differ along what the rule generalises over: WHO holds the principal (another live
//! stack of the Region that published it through `Fn::GetAtt` of the role it declares, another
//! live stack that declared the ARN literally, and a client that registered it outside any
//! stack — which is the stage that fails before anything is asked of the registry), the FORM of
//! the principal (a role, a role under an IAM path, a user), and HOW MANY declarations of one
//! create collide, which is the summary's one variable part.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::early_validation::{
    already_exists, resource_path, validation_failure_summary, NAME_CONFLICT_VALIDATION,
    VALIDATION_FAILED,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::ECR_PULL_TIME_UPDATE_EXCLUSION;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{settled_stack_status, stack_own_events, StackOwnEvent};
use crate::provisioned_ecr_repository::ecr;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, member, output_value, router, xml_blocks, xml_text,
    ACCOUNT_ID, REGION,
};

/// `StackEvent$DetailedStatus` for an operation a pre-deployment validation failed, from the
/// model's `DetailedStatus` enum (`smithy_query(query="shape", shape="DetailedStatus")` lists
/// `[CONFIGURATION_COMPLETE, VALIDATION_FAILED]`).
const DETAILED_VALIDATION_FAILED: &str = "VALIDATION_FAILED";

/// `OperationEvent$EventType` for a validation that failed, from the model's `EventType` enum,
/// and `OperationEvent$ValidationFailureMode` for one whose failure FAILED the operation rather
/// than warning about it (the enum's `[FAIL, WARN]`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";
const HANDLED_BY_FAILING: &str = "FAIL";

/// The type's ONE property, which is the member `RegisterPullTimeUpdateExclusion` takes
/// (`smithy_query(query="operation", operation="RegisterPullTimeUpdateExclusion")`).
const PRINCIPAL_PROPERTY: &str = "PrincipalArn";

/// The member `ListPullTimeUpdateExclusions` answers the registry's exclusion list in.
const REPORTED_EXCLUSIONS: &str = "pullTimeUpdateExclusions";

/// The principals the rows name, each inside `PrincipalArn`'s modelled pattern
/// `^arn:aws(-[a-z]+)*:iam::[0-9]{12}:(role|user)/[\w+=,.@-]+(/[\w+=,.@-]+)*$`
/// (`smithy_query(query="operation", operation="RegisterPullTimeUpdateExclusion")`).
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:role/{name}")
}

fn user_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:user/{name}")
}

/// The trust policy the roles below are declared with: a document carrying a `Statement`, whose
/// principal is the service the exclusion is about.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "ecr.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// A template declaring one exclusion per `(logical id, principal)` pair.
fn exclusions(declared: &[(&str, String)]) -> String {
    let resources: serde_json::Map<String, Value> = declared
        .iter()
        .map(|(logical_id, principal)| {
            (
                (*logical_id).to_string(),
                json!({
                    "Type": ECR_PULL_TIME_UPDATE_EXCLUSION,
                    "Properties": {PRINCIPAL_PROPERTY: principal},
                }),
            )
        })
        .collect();
    json!({"Resources": resources}).to_string()
}

/// The CONTROL stack of the recorded shape: an `AWS::IAM::Role` the registry may assume and an
/// exclusion whose principal is read off that role with `Fn::GetAtt`, publishing the role's ARN
/// as an output — so the principal the duplicate below asks for again is one this stack
/// resolved rather than one any template spelled.
fn role_and_its_exclusion(role_name: &str) -> String {
    json!({
        "Resources": {
            "Role": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": role_name,
                    "AssumeRolePolicyDocument": trust_policy(),
                },
            },
            "Exclusion": {
                "Type": ECR_PULL_TIME_UPDATE_EXCLUSION,
                "Properties": {PRINCIPAL_PROPERTY: {"Fn::GetAtt": ["Role", "Arn"]}},
            },
        },
        "Outputs": {"RoleArn": {"Value": {"Fn::GetAtt": ["Role", "Arn"]}}},
    })
    .to_string()
}

/// How the principals a row contests came to be excluded.
enum Held {
    /// Another live stack of the Region manages them: the control stack of the recorded shape,
    /// which declares the role and reads its ARN with `Fn::GetAtt`.
    RoleDeclaringStack { role_name: &'static str },
    /// Another live stack of the Region manages them, each spelled in its own template.
    AnotherStack(&'static [&'static str]),
    /// A client registered it through Amazon ECR's own wire, so no stack of the Region manages
    /// it at all.
    Client(&'static str),
}

/// One row: who holds the contested principals, and the create that asks for them again.
struct Row {
    case: &'static str,
    /// The stack name prefix the row's stacks are created under.
    stack: &'static str,
    held: Held,
    /// `(logical id, principal name)` for every exclusion the refused create declares, in the
    /// order the template declares them — every one of which must collide.
    declared: &'static [(&'static str, &'static str)],
    /// Whether the row's principals are user ARNs rather than role ARNs.
    users: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a principal another live stack publishes through Fn::GetAtt of the role it \
                   declares",
            stack: "exclusion-conflict-getatt",
            held: Held::RoleDeclaringStack {
                role_name: "exclusion-conflict-runner",
            },
            declared: &[("Exclusion2", "exclusion-conflict-runner")],
            users: false,
        },
        Row {
            case: "a role under an IAM path another live stack declares literally",
            stack: "exclusion-conflict-path",
            held: Held::AnotherStack(&["platform/ci/exclusion-conflict-deployer"]),
            declared: &[("Excluded", "platform/ci/exclusion-conflict-deployer")],
            users: false,
        },
        Row {
            case: "two declarations of one create, each under a user principal another live \
                   stack holds",
            stack: "exclusion-conflict-two",
            held: Held::AnotherStack(&["exclusion-conflict-first", "exclusion-conflict-second"]),
            declared: &[
                ("First", "exclusion-conflict-first"),
                ("Second", "exclusion-conflict-second"),
            ],
            users: true,
        },
        Row {
            case: "a principal a client registered outside any stack, which the pre-deployment \
                   existence check itself fails",
            stack: "exclusion-conflict-client",
            held: Held::Client("exclusion-conflict-unmanaged"),
            declared: &[("Excluded", "exclusion-conflict-unmanaged")],
            users: false,
        },
    ]
}

impl Row {
    /// The ARN form this row's principals take.
    fn principal(&self, name: &str) -> String {
        if self.users {
            user_arn(name)
        } else {
            role_arn(name)
        }
    }

    /// Every principal the refused create declares, in declaration order.
    fn contested(&self) -> Vec<String> {
        self.declared
            .iter()
            .map(|(_, name)| self.principal(name))
            .collect()
    }
}

/// The exclusion list the registry reports, which is the whole of it: the list is bounded at
/// `PullTimeUpdateExclusionList`'s own `@length(max: 100)`
/// (`smithy_query(query="shape", shape="PullTimeUpdateExclusionList")`) and a page carries up
/// to that many, so one read answers every entry.
async fn registered(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (code, body) = ecr(router, "ListPullTimeUpdateExclusions", &json!({})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListPullTimeUpdateExclusions must answer 200, got {code}: {body}"
    );
    let mut listed: Vec<String> = body[REPORTED_EXCLUSIONS]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    listed.sort();
    listed
}

/// One validation RESULT `DescribeEvents` reports, as the members an existence check records.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ValidationResult {
    logical_id: String,
    resource_type: String,
    event_type: String,
    name: String,
    status: String,
    failure_mode: String,
    path: String,
    reason: String,
}

/// Every validation result `DescribeEvents` carries for one stack's operation.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<ValidationResult> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeEvents({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "ValidationName").is_some())
        .map(|event| ValidationResult {
            logical_id: xml_text(event, "LogicalResourceId").unwrap_or_default(),
            resource_type: xml_text(event, "ResourceType").unwrap_or_default(),
            event_type: xml_text(event, "EventType").unwrap_or_default(),
            name: xml_text(event, "ValidationName").unwrap_or_default(),
            status: xml_text(event, "ValidationStatus").unwrap_or_default(),
            failure_mode: xml_text(event, "ValidationFailureMode").unwrap_or_default(),
            path: xml_text(event, "ValidationPath").unwrap_or_default(),
            reason: xml_text(event, "ValidationStatusReason").unwrap_or_default(),
        })
        .collect()
}

/// Make the row's principals excluded the way the row says, and answer them.
async fn given(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let case = row.case;
    match row.held {
        Held::RoleDeclaringStack { role_name } => {
            let holder = format!("{}-owner", row.stack);
            let (code, body) = create_stack(
                router,
                &holder,
                &role_and_its_exclusion(role_name),
                &acknowledging_iam(&[]),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: the holding stack must be accepted, got {code} {body}"
            );
            let settled = settled_stack_status(case, router, REGION, &holder).await;
            assert_eq!(
                settled,
                status::CREATE_COMPLETE,
                "case {case:?}: the holding stack must complete, got {settled:?}"
            );
            // The principal is the one THAT stack resolved: the ARN its own role carries,
            // which it publishes as an output.
            let (code, described) =
                call(router, "DescribeStacks", &[member("StackName", &holder)]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: DescribeStacks({holder}) must answer 200, got {code} {described}"
            );
            let published = output_value(&described, "RoleArn").unwrap_or_else(|| {
                panic!("case {case:?}: expected the holding stack to publish the role's ARN, \
                        got {described}")
            });
            assert_eq!(
                published,
                role_arn(role_name),
                "case {case:?}: expected the declared role's ARN, got {published:?}"
            );
            vec![published]
        }
        Held::AnotherStack(names) => {
            let holder = format!("{}-owner", row.stack);
            let declared: Vec<(&str, String)> = names
                .iter()
                .enumerate()
                .map(|(index, name)| (HOLDER_LOGICAL_IDS[index], row.principal(name)))
                .collect();
            let (code, body) = create_stack(router, &holder, &exclusions(&declared), &[]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the holding stack must be accepted, got {code} {body}"
            );
            let settled = settled_stack_status(case, router, REGION, &holder).await;
            assert_eq!(
                settled,
                status::CREATE_COMPLETE,
                "case {case:?}: the holding stack must complete, got {settled:?}"
            );
            declared
                .into_iter()
                .map(|(_, principal)| principal)
                .collect()
        }
        Held::Client(name) => {
            let principal = row.principal(name);
            let (code, body) = ecr(
                router,
                "RegisterPullTimeUpdateExclusion",
                &json!({"principalArn": principal}),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: the registry must accept the client's own register, got {code}: \
                 {body}"
            );
            vec![principal]
        }
    }
}

/// The logical ids a holding stack declares its exclusions under, one per principal it holds.
const HOLDER_LOGICAL_IDS: &[&str] = &["HeldOne", "HeldTwo"];

/// RULE: see the module docs — the stack's own `CREATE_FAILED` event carries the pre-deployment
/// validation summary for every name conflict CloudFormation established about a principal that
/// was already excluded, the per-resource diagnosis stays on the `NAME_CONFLICT_VALIDATION`
/// result, and the exclusions that were already there survive the refused deployment.
#[tokio::test]
async fn a_principal_already_excluded_fails_the_create_as_a_validation() {
    for row in rows() {
        let case = row.case;
        // One registry per row: the exclusion list a row asserts is the whole of what that
        // row's stacks and clients put there.
        let router = router();
        let mut held = given(&router, &row).await;
        held.sort();

        let declared: Vec<(&str, String)> = row
            .declared
            .iter()
            .map(|(logical_id, name)| (*logical_id, row.principal(name)))
            .collect();
        let (code, body) = create_stack(&router, row.stack, &exclusions(&declared), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused create to be rolled back, got {settled:?}"
        );

        // The stack's own account of the operation: ONE failed event, carrying the summary over
        // the validations that failed and the detailed status a validation failure has.
        let own = stack_own_events(&router, case, row.stack).await;
        let failed: Vec<StackOwnEvent> = own
            .iter()
            .filter(|event| event.resource_status == resource_status::CREATE_FAILED)
            .cloned()
            .collect();
        let expected = StackOwnEvent {
            resource_status: resource_status::CREATE_FAILED.to_string(),
            detailed_status: DETAILED_VALIDATION_FAILED.to_string(),
            reason: validation_failure_summary(row.declared.len()),
        };
        assert_eq!(
            failed,
            vec![expected.clone()],
            "case {case:?}: expected exactly the stack's own failure event {expected:?}, got \
             {own:?}"
        );
        // ...and no event of the stack repeats one finding's own wording, which is what a
        // client reading the stack's reason would otherwise be handed instead of the count and
        // the pointer.
        for principal in row.contested() {
            let diagnosis = already_exists(ECR_PULL_TIME_UPDATE_EXCLUSION, &principal);
            assert!(
                !own.iter().any(|event| event.reason.contains(&diagnosis)),
                "case {case:?}: expected no event of the stack to carry the finding's own \
                 wording {diagnosis:?}, got {own:?}"
            );
        }

        // The detail the summary points at: one name-conflict result per colliding
        // declaration, naming which identifier of which type is already there and the element
        // of the template it was applied to.
        let results = validation_results(&router, case, row.stack).await;
        for (logical_id, principal) in &declared {
            let wanted = ValidationResult {
                logical_id: (*logical_id).to_string(),
                resource_type: ECR_PULL_TIME_UPDATE_EXCLUSION.to_string(),
                event_type: VALIDATION_ERROR.to_string(),
                name: NAME_CONFLICT_VALIDATION.to_string(),
                status: VALIDATION_FAILED.to_string(),
                failure_mode: HANDLED_BY_FAILING.to_string(),
                path: resource_path(logical_id),
                reason: already_exists(ECR_PULL_TIME_UPDATE_EXCLUSION, principal),
            };
            assert!(
                results.contains(&wanted),
                "case {case:?}: expected the existence check's own result {wanted:?}, got \
                 {results:?}"
            );
        }
        assert_eq!(
            results.len(),
            row.declared.len(),
            "case {case:?}: expected one validation result per colliding declaration, got \
             {results:?}"
        );

        // ...and the registry is exactly what it was: a refused deployment registers nothing
        // and deregisters nothing, so the exclusions that were already there are still there.
        let after = registered(&router, case).await;
        assert_eq!(
            after, held,
            "case {case:?}: expected Amazon ECR to still exclude exactly {held:?}, got {after:?}"
        );
    }
}
