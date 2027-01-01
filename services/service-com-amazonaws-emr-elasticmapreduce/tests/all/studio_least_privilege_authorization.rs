// SPDX-License-Identifier: CC0-1.0

//! Whether the IAM policies in force on the CALLER let it create a Studio, hand Amazon EMR a
//! role and act on the resources this service holds — end to end over the wire.
//!
//! THE RULE under test: a caller may perform an action of this service only where an
//! identity-based policy in force on it ALLOWS that action on the resource the request
//! addresses — the cluster or Studio its body names, and for a create the resource it would
//! mint — so a request outside a grant's resources or outside its conditions is refused with
//! HTTP 400 `AccessDeniedException` carrying IAM's own sentence, and nothing is created,
//! deleted or queued. Two things a request does beside its own action are decided the same
//! way: writing tags through a create asks for this service's tagging action as well, and
//! naming a role the service will act as asks for `iam:PassRole` on that role ("to pass a role
//! to a service, a user must have permission to pass the role to the service").
//!
//! The rows span what the rule generalises over: WHICH of the three things a create asks for
//! the documents withhold, whether the create carries tags at all, which resources a grant is
//! scoped to (the very one addressed, another of the same kind, another Region's), whether a
//! grant is narrowed by a `Condition` over the runtime role the call names, and whether a
//! statement says `Deny` rather than nothing — over the Studio plane (`CreateStudio`,
//! `DeleteStudio`), the legacy job-flow plane (`AddJobFlowSteps`) and the session-credential
//! plane (`GetClusterSessionCredentials`).
//!
//! The fixture is the one the cluster-scoped suite builds
//! (`crate::cluster_scoped_authorization`): Amazon EMR, IAM and the token service on ONE
//! engine, as the router mounts them, with every role, every policy, every session and every
//! call going over the wire.

use serde_json::{json, Value};

use crate::cluster_scoped_authorization::{
    assumed_role, cluster_arn, error_code, error_message, given_cluster_with_security_configuration,
    given_launch_roles, runtime_roles_document, Emulator, REGION,
};
use crate::step_input_read_authorization::iam_ok;

/// The security configuration the cluster of the resource rows is launched with, which is what
/// lets a step of that cluster run under the runtime role one row names.
const RUNTIME_ROLE_CONFIGURATION: &str = "runtime-roles";

/// The error code and status this service refuses an unauthorized request with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The role an EMR Studio of this suite assumes, written in IAM so the create's own
/// resolution of it finds what a client created, and named on the request by its ARN.
const STUDIO_SERVICE_ROLE: &str = "emr-studio-authz-service";

/// The role a Studio's users assume, named on the request by its NAME — the other form the
/// Studio surface takes a role in, so the pass of it is decided on the ARN this account holds
/// a role of that name under.
const STUDIO_USER_ROLE: &str = "emr-studio-authz-user";

/// A role of the account no request of this suite hands over, which a grant scoped to it
/// therefore covers nothing of.
const OTHER_ROLE: &str = "emr-studio-authz-other";

/// The runtime role the step submissions and the session-credential call below name, and one
/// the account holds that none of them names.
const RUNTIME_ROLE: &str = "emr-authz-runtime";
const OTHER_RUNTIME_ROLE: &str = "emr-authz-other-runtime";

/// This service's condition key for the runtime role a call names.
const EXECUTION_ROLE_KEY: &str = "elasticmapreduce:ExecutionRoleArn";

/// The actions each decision below is taken on.
const CREATE_STUDIO_ACTION: &str = "elasticmapreduce:CreateStudio";
const DELETE_STUDIO_ACTION: &str = "elasticmapreduce:DeleteStudio";
const ADD_TAGS_ACTION: &str = "elasticmapreduce:AddTags";
const ADD_STEPS_ACTION: &str = "elasticmapreduce:AddJobFlowSteps";
const SESSION_CREDENTIALS_ACTION: &str = "elasticmapreduce:GetClusterSessionCredentials";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The tag every tagged create of this suite passes.
const TAG_KEY: &str = "stage";
const TAG_VALUE: &str = "review";

/// IAM's two reason clauses, which are what tells a refusal reached on an explicit `Deny`
/// from one reached because nothing allowed the action.
fn no_policy_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}
const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// The ARN of the role `name` of this account, which is what a pass of it is decided on.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// The ARN of the Studio `studio_id` of this account in [`REGION`], and the ARN a create of a
/// Studio is decided on — the kind of resource it would mint, with the wildcard where the id
/// it has not been given yet stands.
fn studio_arn(studio_id: &str) -> String {
    format!(
        "arn:aws:elasticmapreduce:{REGION}:{}:studio/{studio_id}",
        engine::emulator_account_id()
    )
}

/// One identity-policy document holding `statements`.
fn document(statements: Vec<Value>) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// An `Allow` of `action` on `resource`, narrowed by `condition` where one is given.
fn allow(action: &str, resource: &str, condition: Option<Value>) -> Value {
    statement("Allow", action, resource, condition)
}

/// A `Deny` of `action` on `resource`, narrowed by `condition` where one is given.
fn deny(action: &str, resource: &str, condition: Option<Value>) -> Value {
    statement("Deny", action, resource, condition)
}

fn statement(effect: &str, action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({ "Effect": effect, "Action": action, "Resource": resource });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// A clause comparing the runtime role the call names with the role `name`.
fn runtime_role_clause(name: &str) -> Value {
    json!({ "StringEquals": { EXECUTION_ROLE_KEY: role_arn(name) } })
}

/// Create the role `name` in IAM, trusted by the Amazon EMR service principal — the roles a
/// request of this suite hands over, which the Studio create resolves for itself.
async fn given_role(aws: &Emulator, name: &str) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "elasticmapreduce.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam_ok(
        &aws.router,
        name,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
}

/// The `CreateStudio` body every row of the first table sends: the members the operation
/// requires, with every network id in the form Amazon EC2 gives that resource, the service
/// role named by its ARN and the user role by its name — carrying [`TAG_KEY`] when `tagged`.
fn studio_body(name: &str, tagged: bool) -> Value {
    let mut body = json!({
        "Name": name,
        "AuthMode": "SSO",
        "VpcId": "vpc-0a1b2c3d",
        "SubnetIds": ["subnet-0a1b2c3d"],
        "ServiceRole": role_arn(STUDIO_SERVICE_ROLE),
        "UserRole": STUDIO_USER_ROLE,
        "WorkspaceSecurityGroupId": "sg-0a1b2c3d",
        "EngineSecurityGroupId": "sg-1a2b3c4d",
        "DefaultS3Location": "s3://emr-studio/backup/",
    });
    if tagged {
        body["Tags"] = json!([{ "Key": TAG_KEY, "Value": TAG_VALUE }]);
    }
    body
}

/// The ids of the Studios this account holds, read with the account's own credential.
async fn studio_ids(aws: &Emulator) -> Vec<String> {
    let listed = aws.emr_ok("ListStudios", json!({})).await;
    listed["Studios"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|studio| studio["StudioId"].as_str().map(str::to_string))
        .collect()
}

/// Assert `answered` is this service's authorization refusal of `action` on `resource`, worded
/// in IAM's own sentence closed by `reason`.
fn assert_refused(
    case: &str,
    status: u16,
    answered: &Value,
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) {
    assert_eq!(
        (status, error_code(answered)),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED.to_string()),
        "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {status} with \
         {answered}"
    );
    let expected = format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} {reason}"
    );
    assert_eq!(
        error_message(answered),
        expected,
        "case {case:?}: expected IAM's own sentence, got {answered}"
    );
}

/// What one row of the create table expects of the create it sends.
#[derive(Clone, Copy)]
enum CreateOutcome {
    /// The create is served, and the Studio it asked for is written.
    Served,
    /// The create is refused because nothing in force allowed the action named.
    Unallowed(Asked),
    /// The create is refused by an explicit `Deny` about the action named.
    Denied(Asked),
}

/// One thing a request asks IAM for, which a refusal names the action and the resource of.
#[derive(Clone, Copy)]
enum Asked {
    /// The create's own action, on the Studio it would mint.
    CreateStudio,
    /// The tagging action a tagged create performs, on the Studio it would mint.
    TagOnCreate,
    /// The pass of the Studio's service role, on that role's own ARN.
    PassServiceRole,
    /// The pass of the Studio's user role, on that role's own ARN.
    PassUserRole,
}

impl Asked {
    /// The action and the resource a refusal of this names.
    fn named(self) -> (String, String) {
        match self {
            Self::CreateStudio => (CREATE_STUDIO_ACTION.to_string(), studio_arn("*")),
            Self::TagOnCreate => (ADD_TAGS_ACTION.to_string(), studio_arn("*")),
            Self::PassServiceRole => {
                (PASS_ROLE_ACTION.to_string(), role_arn(STUDIO_SERVICE_ROLE))
            }
            Self::PassUserRole => (PASS_ROLE_ACTION.to_string(), role_arn(STUDIO_USER_ROLE)),
        }
    }
}

/// One row of the create table: the document in force on the session, whether the create it
/// sends carries tags, and what the create must then answer.
struct CreateRow {
    case: &'static str,
    /// Names the row's role, and the Studio its create asks for.
    name: &'static str,
    /// The statements the row's document holds.
    statements: fn() -> Vec<Value>,
    /// Whether the create passes tags.
    tagged: bool,
    expect: CreateOutcome,
}

fn create_rows() -> Vec<CreateRow> {
    vec![
        CreateRow {
            case: "every action of this service and the pass of both roles",
            name: "studio-authz-all",
            statements: || {
                vec![
                    allow("elasticmapreduce:*", "*", None),
                    allow(PASS_ROLE_ACTION, "*", None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Served,
        },
        CreateRow {
            case: "the create and the pass scoped to exactly the roles handed over",
            name: "studio-authz-scoped",
            statements: || {
                vec![
                    allow(CREATE_STUDIO_ACTION, &studio_arn("*"), None),
                    allow(ADD_TAGS_ACTION, &studio_arn("*"), None),
                    allow(PASS_ROLE_ACTION, &role_arn(STUDIO_SERVICE_ROLE), None),
                    allow(PASS_ROLE_ACTION, &role_arn(STUDIO_USER_ROLE), None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Served,
        },
        CreateRow {
            case: "the create and the pass but not the tagging action",
            name: "studio-authz-no-tags",
            statements: || {
                vec![
                    allow(CREATE_STUDIO_ACTION, "*", None),
                    allow(PASS_ROLE_ACTION, "*", None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Unallowed(Asked::TagOnCreate),
        },
        CreateRow {
            case: "the create and the pass, on a create that passes no tag at all",
            name: "studio-authz-untagged",
            statements: || {
                vec![
                    allow(CREATE_STUDIO_ACTION, "*", None),
                    allow(PASS_ROLE_ACTION, "*", None),
                ]
            },
            tagged: false,
            expect: CreateOutcome::Served,
        },
        CreateRow {
            case: "the create and the tagging action but no pass at all",
            name: "studio-authz-no-pass",
            statements: || vec![allow("elasticmapreduce:*", "*", None)],
            tagged: true,
            expect: CreateOutcome::Unallowed(Asked::PassServiceRole),
        },
        CreateRow {
            case: "a pass scoped to another role of the account",
            name: "studio-authz-other-role",
            statements: || {
                vec![
                    allow("elasticmapreduce:*", "*", None),
                    allow(PASS_ROLE_ACTION, &role_arn(OTHER_ROLE), None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Unallowed(Asked::PassServiceRole),
        },
        CreateRow {
            case: "a pass of the service role alone, with the user role left out",
            name: "studio-authz-service-role-only",
            statements: || {
                vec![
                    allow("elasticmapreduce:*", "*", None),
                    allow(PASS_ROLE_ACTION, &role_arn(STUDIO_SERVICE_ROLE), None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Unallowed(Asked::PassUserRole),
        },
        CreateRow {
            case: "the pass and the tagging action but not the create",
            name: "studio-authz-no-create",
            statements: || {
                vec![
                    allow(ADD_TAGS_ACTION, "*", None),
                    allow(PASS_ROLE_ACTION, "*", None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Unallowed(Asked::CreateStudio),
        },
        CreateRow {
            case: "the create scoped to the Studios of another Region",
            name: "studio-authz-other-region",
            statements: || {
                vec![
                    allow(
                        CREATE_STUDIO_ACTION,
                        &format!(
                            "arn:aws:elasticmapreduce:eu-central-1:{}:studio/*",
                            engine::emulator_account_id()
                        ),
                        None,
                    ),
                    allow(ADD_TAGS_ACTION, "*", None),
                    allow(PASS_ROLE_ACTION, "*", None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Unallowed(Asked::CreateStudio),
        },
        CreateRow {
            case: "a deny of the create beside a grant of everything",
            name: "studio-authz-deny-create",
            statements: || {
                vec![
                    allow("*", "*", None),
                    deny(CREATE_STUDIO_ACTION, &studio_arn("*"), None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Denied(Asked::CreateStudio),
        },
        CreateRow {
            case: "a deny of the pass of the service role beside a grant of everything",
            name: "studio-authz-deny-pass",
            statements: || {
                vec![
                    allow("*", "*", None),
                    deny(PASS_ROLE_ACTION, &role_arn(STUDIO_SERVICE_ROLE), None),
                ]
            },
            tagged: true,
            expect: CreateOutcome::Denied(Asked::PassServiceRole),
        },
    ]
}

/// RULE: a Studio create asks IAM for three things — the create itself on the Studio it would
/// mint, the tagging action where it passes tags, and `iam:PassRole` on every role it hands
/// Amazon EMR — so withholding any one of them refuses the create and no Studio is written.
#[tokio::test]
async fn creating_a_studio_needs_the_create_the_tag_write_and_the_pass_of_each_role() {
    let aws = Emulator::new();
    for role in [STUDIO_SERVICE_ROLE, STUDIO_USER_ROLE, OTHER_ROLE] {
        given_role(&aws, role).await;
    }
    let mut held = studio_ids(&aws).await;
    let mut served_once: Option<String> = None;
    for row in create_rows() {
        let principal = assumed_role(&aws, row.name, document((row.statements)())).await;
        let (status, answered) = aws
            .emr_as(
                &principal.access_key_id,
                "CreateStudio",
                studio_body(row.name, row.tagged),
            )
            .await;
        match row.expect {
            CreateOutcome::Served => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the create to be served, got {status} with {answered}",
                    row.case
                );
                let studio_id = answered["StudioId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {:?}: a served create answers a StudioId, got {answered}",
                            row.case
                        )
                    })
                    .to_string();
                held.push(studio_id.clone());
                if row.tagged {
                    served_once.get_or_insert(studio_id);
                }
            }
            CreateOutcome::Unallowed(asked) | CreateOutcome::Denied(asked) => {
                let (action, resource) = asked.named();
                let reason = match row.expect {
                    CreateOutcome::Denied(_) => EXPLICIT_DENY.to_string(),
                    _ => no_policy_allows(&action),
                };
                assert_refused(
                    row.case,
                    status,
                    &answered,
                    &principal.arn,
                    &action,
                    &resource,
                    &reason,
                );
            }
        }
        // The account grew by exactly the Studio a served create wrote, whatever order the
        // listing reports them in.
        let mut listed = studio_ids(&aws).await;
        listed.sort();
        let mut expected = held.clone();
        expected.sort();
        assert_eq!(
            listed, expected,
            "case {:?}: expected the account to hold {expected:?}, got {listed:?}",
            row.case
        );
    }

    // What a served create wrote reads back through `DescribeStudio`: the Studio itself, the
    // role it was handed, and the tag the tag write put on it.
    let studio_id = served_once.expect("a tagged create is served");
    let described = aws
        .emr_ok("DescribeStudio", json!({ "StudioId": &studio_id }))
        .await;
    let studio = &described["Studio"];
    assert_eq!(
        (
            studio["StudioId"].as_str(),
            studio["StudioArn"].as_str(),
            studio["ServiceRole"].as_str(),
        ),
        (
            Some(studio_id.as_str()),
            Some(studio_arn(&studio_id).as_str()),
            Some(role_arn(STUDIO_SERVICE_ROLE).as_str()),
        ),
        "case \"the Studio a served create wrote\": got {described}"
    );
    assert_eq!(
        studio["Tags"],
        json!([{ "Key": TAG_KEY, "Value": TAG_VALUE }]),
        "case \"the tags a served create wrote\": got {described}"
    );
}

/// What one row of the addressed-resource table expects of the call it makes.
#[derive(Clone, Copy)]
enum Expect {
    /// The call is served, and what it asked for happened.
    Served,
    /// The call is refused because nothing in force allowed the action it names.
    Unallowed,
    /// The call is refused by an explicit `Deny` about the action it names.
    Denied,
}

/// Which call a row of the second table makes.
#[derive(Clone, Copy)]
enum Call {
    /// A step submission naming the cluster, carrying the runtime role where the row names
    /// one.
    AddSteps { runtime_role: Option<&'static str> },
    /// A session-credential mint naming the cluster and a runtime role.
    SessionCredentials { runtime_role: &'static str },
    /// A delete naming the Studio.
    DeleteStudio,
}

/// One row of the addressed-resource table: the document in force on the session, the call it
/// makes, and what that call must answer.
struct ResourceRow {
    case: &'static str,
    /// Names the row's role.
    name: &'static str,
    /// The statements the row's document holds, built over the ARN of the resource the call
    /// addresses.
    statements: fn(&str) -> Vec<Value>,
    call: Call,
    expect: Expect,
}

fn resource_rows() -> Vec<ResourceRow> {
    vec![
        ResourceRow {
            case: "a grant of the submission on the cluster's own ARN",
            name: "steps-on-this-cluster",
            statements: |arn| vec![allow(ADD_STEPS_ACTION, arn, None)],
            call: Call::AddSteps { runtime_role: None },
            expect: Expect::Served,
        },
        ResourceRow {
            case: "a grant of the submission scoped to another cluster",
            name: "steps-on-another-cluster",
            statements: |_| {
                vec![allow(ADD_STEPS_ACTION, &cluster_arn("j-ELSEWHERE"), None)]
            },
            call: Call::AddSteps { runtime_role: None },
            expect: Expect::Unallowed,
        },
        ResourceRow {
            case: "a grant of another action of this service on the cluster",
            name: "steps-another-action",
            statements: |arn| vec![allow("elasticmapreduce:DescribeCluster", arn, None)],
            call: Call::AddSteps { runtime_role: None },
            expect: Expect::Unallowed,
        },
        ResourceRow {
            case: "a deny of the submission on the cluster beside a grant of everything",
            name: "steps-denied",
            statements: |arn| vec![allow("*", "*", None), deny(ADD_STEPS_ACTION, arn, None)],
            call: Call::AddSteps { runtime_role: None },
            expect: Expect::Denied,
        },
        ResourceRow {
            case: "a grant conditioned on the runtime role the submission names",
            name: "steps-runtime-role",
            statements: |arn| {
                vec![allow(
                    ADD_STEPS_ACTION,
                    arn,
                    Some(runtime_role_clause(RUNTIME_ROLE)),
                )]
            },
            call: Call::AddSteps {
                runtime_role: Some(RUNTIME_ROLE),
            },
            expect: Expect::Served,
        },
        ResourceRow {
            case: "a grant conditioned on a runtime role the submission does not name",
            name: "steps-other-runtime-role",
            statements: |arn| {
                vec![allow(
                    ADD_STEPS_ACTION,
                    arn,
                    Some(runtime_role_clause(OTHER_RUNTIME_ROLE)),
                )]
            },
            call: Call::AddSteps {
                runtime_role: Some(RUNTIME_ROLE),
            },
            expect: Expect::Unallowed,
        },
        ResourceRow {
            case: "a grant conditioned on a runtime role, on a submission naming none",
            name: "steps-no-runtime-role",
            statements: |arn| {
                vec![allow(
                    ADD_STEPS_ACTION,
                    arn,
                    Some(runtime_role_clause(RUNTIME_ROLE)),
                )]
            },
            call: Call::AddSteps { runtime_role: None },
            expect: Expect::Unallowed,
        },
        ResourceRow {
            case: "a deny of the session credentials conditioned on the runtime role named",
            name: "session-credentials-denied",
            statements: |_| {
                vec![
                    allow("*", "*", None),
                    deny(
                        SESSION_CREDENTIALS_ACTION,
                        "*",
                        Some(runtime_role_clause(RUNTIME_ROLE)),
                    ),
                ]
            },
            call: Call::SessionCredentials {
                runtime_role: RUNTIME_ROLE,
            },
            expect: Expect::Denied,
        },
        ResourceRow {
            case: "a grant of the delete scoped to another Studio",
            name: "delete-another-studio",
            statements: |_| vec![allow(DELETE_STUDIO_ACTION, &studio_arn("es-ELSEWHERE"), None)],
            call: Call::DeleteStudio,
            expect: Expect::Unallowed,
        },
        ResourceRow {
            case: "a deny naming the Studio's own ARN beside a grant of everything",
            name: "delete-denied-studio",
            statements: |arn| {
                vec![allow("*", "*", None), deny(DELETE_STUDIO_ACTION, arn, None)]
            },
            call: Call::DeleteStudio,
            expect: Expect::Denied,
        },
        ResourceRow {
            case: "a grant of the delete on the Studio's own ARN",
            name: "delete-this-studio",
            statements: |arn| vec![allow(DELETE_STUDIO_ACTION, arn, None)],
            call: Call::DeleteStudio,
            expect: Expect::Served,
        },
    ]
}

/// RULE: a request naming a resource this service holds is decided against THAT resource —
/// its own ARN, under the condition keys the call fixes — so a grant scoped to another
/// resource, or narrowed by a `Condition` the call does not satisfy, leaves the request to
/// IAM's default deny and the resource is left exactly as it was.
///
/// One cluster throughout, and one fresh Studio per delete, so the step queue and the Studio
/// read after each row are the ones that row's call left.
#[tokio::test]
async fn acting_on_a_resource_this_service_holds_is_decided_against_that_resource() {
    let aws = Emulator::new();
    given_launch_roles(&aws).await;
    for role in [STUDIO_SERVICE_ROLE, STUDIO_USER_ROLE] {
        given_role(&aws, role).await;
    }
    // One row's submission NAMES a runtime role, which a cluster serves only when its security
    // configuration enables runtime roles, so the cluster is launched with one; the rows that
    // name none are unaffected by it.
    aws.emr_ok(
        "CreateSecurityConfiguration",
        json!({
            "Name": RUNTIME_ROLE_CONFIGURATION,
            "SecurityConfiguration": runtime_roles_document(),
        }),
    )
    .await;
    let (cluster_id, _group_id) = given_cluster_with_security_configuration(
        &aws,
        "addressed-resource",
        Some(RUNTIME_ROLE_CONFIGURATION),
    )
    .await;
    for row in resource_rows() {
        // The Studio a delete addresses is created per row with the account's own credential,
        // which no identity-based policy bounds, so each delete starts from a Studio that is
        // there.
        let studio_id = match row.call {
            Call::DeleteStudio => Some(
                aws.emr_ok("CreateStudio", studio_body(row.name, false))
                    .await["StudioId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {:?}: the fixture Studio is created", row.case))
                    .to_string(),
            ),
            _ => None,
        };
        let (action, addressed) = match row.call {
            Call::AddSteps { .. } => (ADD_STEPS_ACTION, cluster_arn(&cluster_id)),
            Call::SessionCredentials { .. } => {
                (SESSION_CREDENTIALS_ACTION, cluster_arn(&cluster_id))
            }
            Call::DeleteStudio => (
                DELETE_STUDIO_ACTION,
                studio_arn(studio_id.as_deref().unwrap_or_default()),
            ),
        };
        let (operation, body) = match row.call {
            Call::AddSteps { runtime_role } => {
                let mut body = json!({
                    "JobFlowId": &cluster_id,
                    "Steps": [{
                        "Name": row.name,
                        "HadoopJarStep": {
                            "Jar": "command-runner.jar",
                            "Args": ["echo", "authorized"],
                        },
                    }],
                });
                if let Some(runtime_role) = runtime_role {
                    body["ExecutionRoleArn"] = json!(role_arn(runtime_role));
                }
                ("AddJobFlowSteps", body)
            }
            Call::SessionCredentials { runtime_role } => (
                "GetClusterSessionCredentials",
                json!({
                    "ClusterId": &cluster_id,
                    "ExecutionRoleArn": role_arn(runtime_role),
                }),
            ),
            Call::DeleteStudio => (
                "DeleteStudio",
                json!({ "StudioId": studio_id.clone().unwrap_or_default() }),
            ),
        };
        let queued_before = queued_steps(&aws, &cluster_id).await;
        let principal = assumed_role(&aws, row.name, document((row.statements)(&addressed))).await;
        let (status, answered) = aws
            .emr_as(&principal.access_key_id, operation, body)
            .await;
        match row.expect {
            Expect::Served => assert_eq!(
                status, 200,
                "case {:?}: expected {operation} to be served, got {status} with {answered}",
                row.case
            ),
            Expect::Unallowed => assert_refused(
                row.case,
                status,
                &answered,
                &principal.arn,
                action,
                &addressed,
                &no_policy_allows(action),
            ),
            Expect::Denied => assert_refused(
                row.case,
                status,
                &answered,
                &principal.arn,
                action,
                &addressed,
                EXPLICIT_DENY,
            ),
        }
        let served = matches!(row.expect, Expect::Served);
        // What the call asked for happened exactly where it was served: the step reached the
        // cluster's queue, and the Studio is gone from the account.
        if let Call::AddSteps { .. } = row.call {
            let queued = queued_steps(&aws, &cluster_id).await;
            let expected = queued_before + usize::from(served);
            assert_eq!(
                queued, expected,
                "case {:?}: expected the cluster to hold {expected} steps, got {queued}",
                row.case
            );
        }
        if let Some(studio_id) = &studio_id {
            let held = studio_ids(&aws).await.contains(studio_id);
            assert_eq!(
                held, !served,
                "case {:?}: expected the Studio {} the account, got {held}",
                row.case,
                if served { "gone from" } else { "still held by" }
            );
        }
    }
}

/// How many steps the cluster `cluster_id` holds, read with the account's own credential.
async fn queued_steps(aws: &Emulator, cluster_id: &str) -> usize {
    let listed = aws
        .emr_ok("ListSteps", json!({ "ClusterId": cluster_id }))
        .await;
    listed["Steps"].as_array().map_or(0, Vec::len)
}
