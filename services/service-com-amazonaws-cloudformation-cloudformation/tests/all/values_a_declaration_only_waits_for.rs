// SPDX-License-Identifier: CC0-1.0

//! What a declaration that only WAITS for another resource reaches its owning service with.
//!
//! RULE under test: **a resolved property value carries an identifier another resource's owning
//! service assigned only where the intrinsic that produced the value READS that resource — a
//! `Ref`, an `Fn::GetAtt` or an `Fn::Sub` variable naming it. A declaration that merely
//! `DependsOn` a resource reads nothing of it, so every value it composed for itself — an
//! `Fn::Sub` or an `Fn::Join` over pseudo-parameters, template parameters and its own literal
//! characters — reaches the owning service exactly as the declaration resolved.**
//!
//! `DependsOn` "specifies that the creation of a specific resource follows another", which is an
//! ORDER and not a reading: CloudFormation substitutes a resource's identifier into the values a
//! reference to it produced, and leaves every other character of a template's own strings as
//! written. The two are told apart per VALUE, not per declaration: the same declaration may wait
//! for a resource, write a string of its own that happens to address it, and read its published
//! attribute, and each of the three reaches the owning service as what it is.
//!
//! Why it matters: a client writes an address out of the pseudo-parameters because that is the
//! address it wants stored — a container image on this account's ECR registry host, the same
//! reference parked in a parameter for a deploy script to read — and adds `DependsOn` so the
//! repository exists first. A value silently rewritten to an address nothing in the template
//! asked for diverges from the template the client authored, and every later reading of it (which
//! account and Region the reference names, whether the deployed revision still matches its
//! template) is wrong.
//!
//! The rows differ along what the rule generalises over: WHICH intrinsic composed the value
//! (`Fn::Sub`, `Fn::Join`, none at all), what it substituted (both pseudo-parameters, a template
//! parameter beside them), how the reference is qualified (a tag, a digest), and — the other side
//! of the rule — a value whose intrinsic really does read the resource, which carries what that
//! service published. The same rows are asserted through TWO owning services and two property
//! shapes, Amazon ECS's `containerDefinitions[].image` and AWS Systems Manager's parameter
//! `Value`, so the rule is read off the provisioning walk rather than off one resource type.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_and_ecs_service_resources::{ecs, json_call};
use crate::harness::{
    create_stack, member, physical_resource_id, router, settled_stack_status, stack_event_reasons,
    REGION,
};
use crate::update_rollback_recovery::ssm;

/// The account every resource of this stack is created in, which is what `${AWS::AccountId}`
/// resolves to; `${AWS::Region}` resolves to the Region every call here is signed for.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// Amazon ECR's awsJson version and the service shape its `X-Amz-Target` names an operation
/// under (`sigv4Name: ecr`, service shape `AmazonEC2ContainerRegistry_V20150921`, `awsJson1_1`).
const ECR_JSON: &str = "application/x-amz-json-1.1";
const ECR_TARGET_PREFIX: &str = "AmazonEC2ContainerRegistry_V20150921";

/// The status a stack that deployed settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The repository the stack declares and every row's reference is written against.
const REPOSITORY: &str = "waits-for-repo";

/// The tag the stack supplies for the `${ImageTag}` the parameterised row names.
const SUPPLIED_TAG: &str = "2026-02";

/// The digest form a reference may be qualified by instead of a tag.
const DIGEST: &str = "@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The task execution role the revision names: Amazon ECS refuses a Fargate registration whose
/// container pulls from Amazon ECR without one ("Fargate requires task definition to have
/// execution role ARN to support ECR images"). It is no part of the rule under test.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/ecs-waits-for-repo")
}

/// This account's ECR registry host as a template writes it out of the pseudo-parameters, with
/// `path` as the reference after the authority.
fn declared_registry_reference(path: &str) -> String {
    format!("${{AWS::AccountId}}.dkr.ecr.${{AWS::Region}}.amazonaws.com/{path}")
}

/// The same reference once the two pseudo-parameters have resolved.
fn resolved_registry_reference(path: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/{path}")
}

/// Where the expected value comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The declaration as it resolves: the template's own string, with the pseudo-parameters and
    /// the template parameters it names substituted and nothing else changed. The `bool` is
    /// whether the resolved reference is written on an Amazon ECR registry host, whose first four
    /// labels a client reads the owning account and the Region out of.
    AsDeclared { registry_form: bool },
    /// The address Amazon ECR itself announced for the repository, which is what a value whose
    /// intrinsic READS the repository has to carry.
    Announced,
}

/// One row: the value the template states, and what the owning service must report for it.
struct Row {
    case: &'static str,
    /// The logical name the value is carried under — a container name in the revision, and the
    /// suffix of the parameter name in Systems Manager.
    slot: &'static str,
    /// The property value as the template states it: a literal, or an intrinsic document.
    declared: Value,
    /// The value the declaration resolves to, for an [`Expected::AsDeclared`] row.
    resolved: String,
    expected: Expected,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an Fn::Sub over both pseudo-parameters, a tag",
            slot: "sub-pseudo-tag",
            declared: json!({
                "Fn::Sub": declared_registry_reference(&format!("{REPOSITORY}:latest"))
            }),
            resolved: resolved_registry_reference(&format!("{REPOSITORY}:latest")),
            expected: Expected::AsDeclared {
                registry_form: true,
            },
        },
        Row {
            case: "an Fn::Sub over both pseudo-parameters, a digest",
            slot: "sub-pseudo-digest",
            declared: json!({
                "Fn::Sub": declared_registry_reference(&format!("{REPOSITORY}{DIGEST}"))
            }),
            resolved: resolved_registry_reference(&format!("{REPOSITORY}{DIGEST}")),
            expected: Expected::AsDeclared {
                registry_form: true,
            },
        },
        Row {
            case: "an Fn::Join composing the same authority out of two Refs",
            slot: "join-pseudo",
            declared: json!({
                "Fn::Join": [
                    "",
                    [
                        {"Ref": "AWS::AccountId"},
                        ".dkr.ecr.",
                        {"Ref": "AWS::Region"},
                        format!(".amazonaws.com/{REPOSITORY}:1.4"),
                    ],
                ]
            }),
            resolved: resolved_registry_reference(&format!("{REPOSITORY}:1.4")),
            expected: Expected::AsDeclared {
                registry_form: true,
            },
        },
        Row {
            case: "an Fn::Sub naming a template parameter beside the pseudo-parameters",
            slot: "sub-parameter",
            declared: json!({
                "Fn::Sub": declared_registry_reference(&format!("{REPOSITORY}:${{ImageTag}}"))
            }),
            resolved: resolved_registry_reference(&format!("{REPOSITORY}:{SUPPLIED_TAG}")),
            expected: Expected::AsDeclared {
                registry_form: true,
            },
        },
        Row {
            case: "no intrinsic at all, the registry host written out",
            slot: "literal",
            declared: json!(resolved_registry_reference(&format!("{REPOSITORY}:pinned"))),
            resolved: resolved_registry_reference(&format!("{REPOSITORY}:pinned")),
            expected: Expected::AsDeclared {
                registry_form: true,
            },
        },
        Row {
            case: "no intrinsic at all, a public registry",
            slot: "public",
            declared: json!("public.ecr.aws/docker/library/busybox:latest"),
            resolved: "public.ecr.aws/docker/library/busybox:latest".to_string(),
            expected: Expected::AsDeclared {
                registry_form: false,
            },
        },
        Row {
            case: "an Fn::Sub that READS the repository's published address",
            slot: "reads-the-repository",
            declared: json!({"Fn::Sub": "${Repo.RepositoryUri}:latest"}),
            resolved: String::new(),
            expected: Expected::Announced,
        },
    ]
}

/// The name of the Systems Manager parameter carrying `slot`'s value.
fn parameter_name(slot: &str) -> String {
    format!("/waits-for-repo/{slot}")
}

/// The logical id of the Systems Manager parameter carrying `slot`'s value: a logical id is
/// alphanumeric, so the slot's hyphens are dropped.
fn parameter_logical_id(slot: &str) -> String {
    format!("Param{}", slot.replace('-', ""))
}

/// The template the table deploys: the repository, one Amazon ECS revision whose containers are
/// the rows and which only WAITS for that repository, and one Systems Manager parameter per row
/// carrying the same value — each of those that composes its value for itself likewise only
/// waiting for the repository.
fn table_template(rows: &[Row]) -> String {
    let containers: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "Name": row.slot,
                "Image": row.declared.clone(),
                // "All tasks must have at least one essential container"
                // (`ContainerDefinition$essential`); which containers a revision cannot live
                // without is nothing this table is about.
                "Essential": true,
            })
        })
        .collect();
    let mut resources = json!({
        "Repo": {
            "Type": "AWS::ECR::Repository",
            "Properties": {"RepositoryName": REPOSITORY},
        },
        "TaskDef": {
            "Type": "AWS::ECS::TaskDefinition",
            // The whole point of the table: the revision WAITS for the repository and, bar one
            // container, reads nothing of it.
            "DependsOn": ["Repo"],
            "Properties": {
                "Family": "waits-for-repo-family",
                "RequiresCompatibilities": ["FARGATE"],
                "NetworkMode": "awsvpc",
                "Cpu": "256",
                "Memory": "512",
                "ExecutionRoleArn": execution_role_arn(),
                "ContainerDefinitions": containers,
            },
        },
    });
    let declarations = resources
        .as_object_mut()
        .expect("the template's resources are an object");
    for row in rows {
        declarations.insert(
            parameter_logical_id(row.slot),
            json!({
                "Type": "AWS::SSM::Parameter",
                "DependsOn": ["Repo"],
                "Properties": {
                    "Name": parameter_name(row.slot),
                    "Type": "String",
                    "Value": row.declared.clone(),
                },
            }),
        );
    }
    json!({
        "Parameters": {"ImageTag": {"Type": "String"}},
        "Resources": resources,
    })
    .to_string()
}

/// The `Parameters.member.N.*` pairs the stack is created with.
fn supplied() -> Vec<(String, String)> {
    vec![
        member("Parameters.member.1.ParameterKey", "ImageTag"),
        member("Parameters.member.1.ParameterValue", SUPPLIED_TAG),
    ]
}

/// The `image` Amazon ECS itself reports for the container `container` of the revision `arn`.
async fn held_image(router: &MultiServiceRouter, case: &str, arn: &str, container: &str) -> String {
    let (code, answered) = ecs(
        router,
        "DescribeTaskDefinition",
        &json!({"taskDefinition": arn}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from DescribeTaskDefinition({arn}), got {code} with \
         {answered}"
    );
    let definitions = answered["taskDefinition"]["containerDefinitions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let found = definitions
        .iter()
        .find(|definition| definition["name"].as_str() == Some(container))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a container definition named {container:?} on {arn}, got \
                 {answered}"
            )
        });
    found["image"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an image on the container {container:?}, got {found}")
        })
        .to_string()
}

/// The `Value` AWS Systems Manager itself reports for the parameter carrying `slot`'s value.
async fn held_parameter(router: &MultiServiceRouter, case: &str, slot: &str) -> String {
    let name = parameter_name(slot);
    let (code, answered) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from GetParameter({name}), got {code} with {answered}"
    );
    answered["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a value for the parameter {name:?}, got {answered}")
        })
        .to_string()
}

/// The `repositoryUri` Amazon ECR itself announces for `name`.
async fn announced_repository_uri(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (code, answered) = json_call(
        router,
        "ecr",
        ECR_JSON,
        &format!("{ECR_TARGET_PREFIX}.DescribeRepositories"),
        &json!({"repositoryNames": [name]}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from DescribeRepositories({name}), got {code} with \
         {answered}"
    );
    answered["repositories"][0]["repositoryUri"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a repositoryUri for {name:?}, got {answered}")
        })
        .to_string()
}

/// Assert that `value`'s authority is an Amazon ECR registry host of this account: the account
/// id, the two fixed labels and the Region, then a non-empty zone the registry is served in —
/// the layout `AuthorizationData$proxyEndpoint` states for a registry URL
/// (`https://aws_account_id.dkr.ecr.region.amazonaws.com`), with no port.
fn assert_registry_authority(case: &str, value: &str) {
    let (authority, _) = value.split_once('/').unwrap_or_else(|| {
        panic!("case {case:?}: expected a reference carrying an authority and a path, got {value:?}")
    });
    let labels: Vec<&str> = authority.split('.').collect();
    assert!(
        labels.len() > 4
            && labels[..4] == [ACCOUNT, "dkr", "ecr", REGION]
            && labels[4..].iter().all(|label| !label.is_empty()),
        "case {case:?}: expected the authority of {value:?} to be \
         {ACCOUNT}.dkr.ecr.{REGION}.<zone>, got {authority:?}"
    );
    assert!(
        !authority.contains(':'),
        "case {case:?}: expected no port on the registry authority of {value:?}, got {authority:?}"
    );
}

#[tokio::test]
async fn a_declaration_that_only_waits_for_a_resource_keeps_the_values_it_composed_itself() {
    let stack = "values-a-declaration-only-waits-for";
    let rows = rows();
    let router = router();
    let case = "the stack the table deploys";
    let (status, body) = create_stack(&router, stack, &table_template(&rows), &supplied()[..]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: expected the stack to create, got {settled:?} because {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );

    let revision = physical_resource_id(&router, case, stack, "TaskDef").await;
    let announced = announced_repository_uri(&router, case, REPOSITORY).await;
    for row in &rows {
        let case = row.case;
        let expected = match row.expected {
            Expected::AsDeclared { .. } => row.resolved.clone(),
            // Whatever that address IS, is Amazon ECR's to publish: this row is pinned by
            // equality with what that service announced.
            Expected::Announced => format!("{announced}:latest"),
        };
        // ...as Amazon ECS holds it, on the revision that only WAITS for the repository.
        let image = held_image(&router, case, &revision, row.slot).await;
        assert_eq!(
            image, expected,
            "case {case:?}: expected Amazon ECS to report the image {expected:?}, got {image:?}"
        );
        // ...and as AWS Systems Manager holds the same value, so the rule is the walk's and not
        // one resource type's.
        let parameter = held_parameter(&router, case, row.slot).await;
        assert_eq!(
            parameter, expected,
            "case {case:?}: expected Systems Manager to report the value {expected:?}, got \
             {parameter:?}"
        );
        if row.expected
            == (Expected::AsDeclared {
                registry_form: true,
            })
        {
            assert_registry_authority(case, &image);
            assert_registry_authority(case, &parameter);
        }
    }
}
