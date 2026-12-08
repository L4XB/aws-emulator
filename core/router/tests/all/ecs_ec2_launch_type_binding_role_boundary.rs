// SPDX-License-Identifier: CC0-1.0

//! The EC2-LAUNCH-TYPE service-creation path end to end: the IAM ROLE boundary that decides
//! whether a service's load-balancer binding can be made at all, over the capacity a launched
//! Amazon EC2 host gives its cluster.
//!
//! THE RULE: `CreateService$role` is "the name or full Amazon Resource Name (ARN) of the IAM role
//! that allows Amazon ECS to make calls to your load balancer on your behalf", so a create that
//! hands a role over has its `loadBalancers` binding validated UNDER that role: Amazon ECS
//! assumes it and performs the Elastic Load Balancing actions a registration performs — reading
//! the target group back, which is what validates the binding, and registering a target into
//! it. Whenever the permissions in force on that role (its identity-based documents, capped by
//! the permissions boundary attached to it) do not admit EVERY one of those actions on the group
//! the entry names, the binding could not be validated: the create is refused with HTTP 400 and
//! `InvalidParameterException`, no service is created, and the group stays empty. Whenever they
//! do — and when the create hands over NO role, taking the Amazon ECS service-linked role, which
//! carries them — the identical create is admitted and the service's task becomes exactly one
//! registered target of that group. Either form the member takes, a bare role name or the full
//! ARN, names the same role and so earns the same answer.
//!
//! The capacity the table runs on is a PRECONDITION it asserts rather than a rule of its own
//! ([`given_active_capacity`]): a running instance of the account whose user data configures the
//! container agent with a cluster of the account is an `ACTIVE`, agent-connected container
//! instance of that cluster with no client call in between, which is what the EC2 launch type
//! places on. The FLEET reading of that rule is
//! [`super::ecs_ec2_launched_fleet_registers_as_capacity`]'s and is not repeated here.
//!
//! Why the suite lives beside the router: the host and the network are Amazon EC2's, launched
//! through its own `RunInstances`; the registration it earns is Amazon ECS's; the load balancer,
//! the target groups and the registrations are Elastic Load Balancing v2's; and the role and the
//! documents in force on it are IAM's. Everything is driven through the real operations on one
//! engine, so what is asserted is what each service persisted.
//!
//! The rows span what the rule generalises over — WHICH permissions the role carries (every
//! action of the service, only the registration without the read that validates the group,
//! nothing of the service at all, an allow capped away by the role's permissions boundary, and
//! no role at all) crossed with the FORM the member names the role in (a bare role name or the
//! full ARN).
//!
//! What this suite is NOT: `all/ecs_service_binding_is_validated_under_its_role.rs` drives the
//! same rule through CLOUDFORMATION — whether a stack declaring such a service completes or rolls
//! back — and spans the grant SHAPES there (both actions named on the group, every action named
//! on another group, an allow beside an explicit deny). This suite drives the RAW operation
//! sequence instead, with no stack anywhere in it: `RunInstances` into the cluster,
//! `DescribeContainerInstances` polled to `ACTIVE`, `CreateService`, `ListServices` and
//! `DescribeTargetHealth` — and adds the two dimensions neither existing suite carries, the FORM
//! the `role` member names the role in and a role whose grant its PERMISSIONS BOUNDARY caps
//! away. Grant shapes the CloudFormation suite already spans are not repeated here.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoder and element readers this test crate keeps for awsQuery suites
// (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{element, elements, form_encode};

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The API versions the query-wire services this suite drives publish.
const EC2_API_VERSION: &str = "2016-11-15";
const ELBV2_API_VERSION: &str = "2015-12-01";
const IAM_API_VERSION: &str = "2010-05-08";

/// The `X-Amz-Target` prefix of the one awsJson service this suite drives.
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";

/// `InvalidParameterException$message` Amazon ECS refuses a binding it could not validate
/// with, read from the Amazon ECS crate that owns the sentence so the suite and the service
/// cannot word it differently.
const UNVALIDATED: &str =
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::UNVALIDATED_TARGET_GROUP_MESSAGE;

/// The error code that refusal carries, and the status it is answered with.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const REFUSED_STATUS: u16 = 400;

/// The container-instance status a registered, usable host reports.
const ACTIVE: &str = "ACTIVE";

/// The cluster, the task-definition family and the container every row runs, and the load
/// balancer the groups a binding names hang off.
const CLUSTER: &str = "ecsec2boundary";
const FAMILY: &str = "ecsec2boundary";
const CONTAINER: &str = "app";
const LOAD_BALANCER: &str = "ecsec2boundary-alb";

/// The AMI the host boots. Well-formed (`ami-<17 hexadecimal digits>`), which is all a launch
/// needs: which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The instance type the host is — room for every admitted row's task at once.
const INSTANCE_TYPE: &str = "m5.large";

/// How long a wait keeps looking before it calls the move it waits on stalled, and how long it
/// leaves between looks. Every wait ends on its CONDITION; the deadline is only there so a move
/// that never happens fails the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// How many looks the ONE shared window at the end of the table takes over every refused row's
/// group at once. Together with [`LOOK_AGAIN_AFTER`] a window several times the span a
/// registration this emulator owes falls due in, so the emptiness the table asserts is one that
/// HELD rather than one read too early — without each row paying for a window of its own.
const SHARED_QUIET_LOOKS: usize = 30;

/// Which permissions one row's role carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Permissions {
    /// No role at all: the create takes the Amazon ECS service-linked role.
    NoRole,
    /// Every action of Elastic Load Balancing v2 on every resource — the grant AWS's own
    /// service-role policy makes.
    EveryElbAction,
    /// The registration alone: the read that validates the group is missing.
    RegisterOnly,
    /// Another service's actions only.
    NothingOfElb,
    /// Every action allowed, capped away by a permissions boundary that admits none of them.
    CappedByBoundary,
}

/// How a row's `role` member names the role it hands over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reference {
    /// The bare role name.
    Name,
    /// The full Amazon Resource Name IAM minted.
    Arn,
}

/// One row: the permissions its role carries, the form its `role` member names it in, whether
/// the binding can be validated, and the names its own resources take so no two rows collide in
/// the services that hold them.
struct Row {
    case: &'static str,
    permissions: Permissions,
    reference: Reference,
    /// Whether the binding can be validated, so the create is admitted.
    admitted: bool,
    role: &'static str,
    service: &'static str,
    group: &'static str,
    /// The listener port that forwards to this row's group: only a listener can send traffic to
    /// a group, which is what lets a service bind it.
    port: u16,
}

const ROWS: &[Row] = &[
    Row {
        case: "every Elastic Load Balancing action, the role named by its full ARN",
        permissions: Permissions::EveryElbAction,
        reference: Reference::Arn,
        admitted: true,
        role: "ecsEc2BoundaryEveryArn",
        service: "ecsec2everyarn",
        group: "ecsec2bnd-everyarn",
        port: 80,
    },
    Row {
        case: "every Elastic Load Balancing action, the role named by its bare name",
        permissions: Permissions::EveryElbAction,
        reference: Reference::Name,
        admitted: true,
        role: "ecsEc2BoundaryEveryName",
        service: "ecsec2everyname",
        group: "ecsec2bnd-everyname",
        port: 81,
    },
    Row {
        case: "no role at all: the Amazon ECS service-linked role",
        permissions: Permissions::NoRole,
        reference: Reference::Arn,
        admitted: true,
        role: "ecsEc2BoundaryNoRole",
        service: "ecsec2norole",
        group: "ecsec2bnd-norole",
        port: 82,
    },
    Row {
        case: "nothing of Elastic Load Balancing at all, the role named by its full ARN",
        permissions: Permissions::NothingOfElb,
        reference: Reference::Arn,
        admitted: false,
        role: "ecsEc2BoundaryNothing",
        service: "ecsec2nothing",
        group: "ecsec2bnd-nothing",
        port: 83,
    },
    Row {
        case: "the registration without the read that validates the group, the role named by \
               its bare name",
        permissions: Permissions::RegisterOnly,
        reference: Reference::Name,
        admitted: false,
        role: "ecsEc2BoundaryRegister",
        service: "ecsec2register",
        group: "ecsec2bnd-register",
        port: 84,
    },
    Row {
        case: "an allow capped away by the role's permissions boundary, the role named by its \
               bare name",
        permissions: Permissions::CappedByBoundary,
        reference: Reference::Name,
        admitted: false,
        role: "ecsEc2BoundaryCapped",
        service: "ecsec2capped",
        group: "ecsec2bnd-capped",
        port: 85,
    },
];

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them — the CLASSIC Elastic Load Balancing front door
/// included, since the two Elastic Load Balancing models share one endpoint and one signing name
/// there.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request; no signature is checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
    )
}

/// Call one operation of a service whose model declares a form-encoded query wire, answered with
/// its status and XML body.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One query-wire call that must succeed, answered with its XML body.
async fn ok_query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
    case: &str,
) -> String {
    let (status, body) = query(router, signing_name, version, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {signing_name} {action}, got {status} with body {body}"
    );
    body
}

/// One Amazon EC2 call that must succeed.
async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
    case: &str,
) -> String {
    ok_query(router, "ec2", EC2_API_VERSION, action, members, case).await
}

/// One Elastic Load Balancing v2 call that must succeed.
async fn elbv2(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
    case: &str,
) -> String {
    ok_query(
        router,
        "elasticloadbalancingv2",
        ELBV2_API_VERSION,
        action,
        members,
        case,
    )
    .await
}

/// One IAM call that must succeed.
async fn iam(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
    case: &str,
) -> String {
    ok_query(router, "iam", IAM_API_VERSION, action, members, case).await
}

/// Call one Amazon ECS operation, answered with its status and parsed body.
async fn ecs(router: &MultiServiceRouter, operation: &str, request: Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ECS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("ecs"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Amazon ECS call that must succeed.
async fn ok_ecs(router: &MultiServiceRouter, operation: &str, request: Value, case: &str) -> Value {
    let (status, parsed) = ecs(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ECS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// The trust policy every role below carries: the principal Amazon ECS assumes a service's role
/// as, which is what lets it be assumed at all.
fn ecs_trust() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The inline policy one row's role carries, or `None` for the row that hands over no role.
fn policy_document(permissions: Permissions) -> Option<String> {
    let statements = match permissions {
        Permissions::NoRole => return None,
        Permissions::EveryElbAction | Permissions::CappedByBoundary => json!([
            { "Effect": "Allow", "Action": "elasticloadbalancing:*", "Resource": "*" },
        ]),
        Permissions::RegisterOnly => json!([{
            "Effect": "Allow",
            "Action": "elasticloadbalancing:RegisterTargets",
            "Resource": "*",
        }]),
        Permissions::NothingOfElb => json!([{
            "Effect": "Allow",
            "Action": "ec2:Describe*",
            "Resource": "*",
        }]),
    };
    Some(json!({ "Version": "2012-10-17", "Statement": statements }).to_string())
}

/// The ceiling a row that is capped carries: a boundary admitting nothing of Elastic Load
/// Balancing, so "the maximum permissions that an identity-based policy can grant" excludes the
/// actions the registration performs.
fn boundary_document() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "ec2:Describe*",
            "Resource": "*",
        }],
    })
    .to_string()
}

/// Create one row's role through IAM's own API, with the permissions its row describes, and
/// answer the value its `role` member carries — or `None` for a row that hands over no role.
async fn given_role(router: &MultiServiceRouter, row: &Row) -> Option<String> {
    let case = row.case;
    let document = policy_document(row.permissions)?;
    let created = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", row.role),
            ("AssumeRolePolicyDocument", &ecs_trust()),
        ],
        case,
    )
    .await;
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", row.role),
            ("PolicyName", "binding"),
            ("PolicyDocument", &document),
        ],
        case,
    )
    .await;
    if row.permissions == Permissions::CappedByBoundary {
        // A boundary is attached as a MANAGED policy, so the ceiling is a policy of the account
        // first and an attachment second.
        let policy = iam(
            router,
            "CreatePolicy",
            &[
                ("PolicyName", &format!("{}Ceiling", row.role)),
                ("PolicyDocument", &boundary_document()),
            ],
            case,
        )
        .await;
        let policy_arn = element(&policy, "Arn");
        iam(
            router,
            "PutRolePermissionsBoundary",
            &[
                ("RoleName", row.role),
                ("PermissionsBoundary", &policy_arn),
            ],
            case,
        )
        .await;
    }
    Some(match row.reference {
        Reference::Name => row.role.to_string(),
        Reference::Arn => element(&created, "Arn"),
    })
}

/// Every container instance of the cluster, as `DescribeContainerInstances` reports them —
/// through the listing a client walks first.
async fn capacity_of(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let listed = ok_ecs(
        router,
        "ListContainerInstances",
        json!({ "cluster": CLUSTER }),
        case,
    )
    .await;
    let arns: Vec<Value> = listed["containerInstanceArns"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok_ecs(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": arns }),
        case,
    )
    .await;
    described["containerInstances"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The target ids `DescribeTargetHealth` reports for one group.
async fn registered_targets(
    router: &MultiServiceRouter,
    group_arn: &str,
    case: &str,
) -> Vec<String> {
    let health = elbv2(
        router,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group_arn)],
        case,
    )
    .await;
    elements(&health, "Id")
}

/// Whether Amazon ECS LISTS a service of `name` in the cluster.
async fn listed_in_cluster(router: &MultiServiceRouter, name: &str, case: &str) -> bool {
    let listed = ok_ecs(router, "ListServices", json!({ "cluster": CLUSTER }), case).await;
    listed["serviceArns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|arn| arn.rsplit('/').next() == Some(name))
}

/// The estate every row is created against, as the suite then reads it back.
struct Estate {
    /// The host whose agent registers as the cluster's capacity, which is the target an
    /// admitted binding registers.
    instance: String,
    /// The network the groups are created in.
    vpc: String,
    /// The load balancer whose listeners forward to those groups.
    balancer_arn: String,
}

/// The estate every row is created against: the network, the host whose agent registers as the
/// cluster's capacity, the load balancer, and the revision the services run.
async fn given_estate(router: &MultiServiceRouter, case: &str) -> Estate {
    // The account's own default VPC and its default subnets, which nothing here created: the
    // network an internet-facing load balancer and the hosts behind it sit in.
    let vpc = element(
        &ec2(
            router,
            "DescribeVpcs",
            &[("Filter.1.Name", "isDefault"), ("Filter.1.Value.1", "true")],
            case,
        )
        .await,
        "vpcId",
    );
    let subnets = elements(
        &ec2(
            router,
            "DescribeSubnets",
            &[
                ("Filter.1.Name", "default-for-az"),
                ("Filter.1.Value.1", "true"),
            ],
            case,
        )
        .await,
        "subnetId",
    );
    assert!(
        subnets.len() >= 2,
        "case {case:?}: the account's default VPC must hold a default subnet per zone, got \
         {subnets:?}"
    );

    ok_ecs(
        router,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
        case,
    )
    .await;
    ok_ecs(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": "public.ecr.aws/amazonlinux/amazonlinux:2",
                "essential": true,
                "cpu": 128,
                "memory": 256,
                "command": ["sh", "-c", "echo bound; sleep infinity"],
                "portMappings": [{ "containerPort": 80, "protocol": "tcp" }],
            }],
        }),
        case,
    )
    .await;

    // The documented way to launch a host into a cluster: the agent's `ECS_CLUSTER` variable,
    // appended to its configuration file by the launch's user-data program.
    let user_data = format!("#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n");
    let instance = element(
        &ec2(
            router,
            "RunInstances",
            &[
                ("ImageId", IMAGE_ID),
                ("InstanceType", INSTANCE_TYPE),
                ("SubnetId", &subnets[0]),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("UserData", &user_data),
            ],
            case,
        )
        .await,
        "instanceId",
    );

    let balancer_arn = element(
        &elbv2(
            router,
            "CreateLoadBalancer",
            &[
                ("Name", LOAD_BALANCER),
                ("Subnets.member.1", &subnets[0]),
                ("Subnets.member.2", &subnets[1]),
            ],
            case,
        )
        .await,
        "LoadBalancerArn",
    );
    Estate {
        instance,
        vpc,
        balancer_arn,
    }
}

/// One row's own target group, forwarded to by a listener of its own port so a service may bind
/// it, answered as the group's ARN.
async fn given_group(
    router: &MultiServiceRouter,
    row: &Row,
    vpc: &str,
    balancer_arn: &str,
) -> String {
    let group_arn = element(
        &elbv2(
            router,
            "CreateTargetGroup",
            &[
                ("Name", row.group),
                ("Protocol", "HTTP"),
                ("Port", "80"),
                ("TargetType", "instance"),
                ("VpcId", vpc),
            ],
            row.case,
        )
        .await,
        "TargetGroupArn",
    );
    elbv2(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", balancer_arn),
            ("Protocol", "HTTP"),
            ("Port", &row.port.to_string()),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", &group_arn),
        ],
        row.case,
    )
    .await;
    group_arn
}

/// The capacity the table below runs on, waited for and then ASSERTED: a host launched with the
/// agent's cluster in its user data becomes an `ACTIVE`, agent-connected container instance of
/// that cluster with no client call in between, so a precondition that stalls names itself here
/// rather than surfacing later as a confusing create or target-health failure.
///
/// The FLEET reading of that rule — one host, two hosts in two zones, two in one subnet, a host
/// configured for a cluster the account does not hold — is
/// [`super::ecs_ec2_launched_fleet_registers_as_capacity`]'s; this is the one host the table
/// needs.
async fn given_active_capacity(router: &MultiServiceRouter, case: &str, instance: &str) {
    let deadline = Instant::now() + DEADLINE;
    let mut reported = capacity_of(router, case).await;
    while Instant::now() < deadline
        && reported
            .first()
            .and_then(|held| held["status"].as_str())
            .is_none_or(|status| status != ACTIVE)
    {
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        reported = capacity_of(router, case).await;
    }
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected the launched host {instance} to be the cluster's one container \
         instance, got {reported:?}"
    );
    let held = &reported[0];
    assert_eq!(
        held["ec2InstanceId"].as_str(),
        Some(instance),
        "case {case:?}: expected the registration to name the launched host, got {held}"
    );
    assert_eq!(
        held["status"].as_str(),
        Some(ACTIVE),
        "case {case:?}: expected the host to be {ACTIVE}, got {held}"
    );
    assert_eq!(
        held["agentConnected"].as_bool(),
        Some(true),
        "case {case:?}: expected the host's agent to be connected, got {held}"
    );
}

/// The sentence AWS words this refusal with, written out here so the wording itself is pinned by
/// a check that does not read the implementation: the member it names and the role's permissions,
/// and nothing of the value a request carried.
#[test]
fn the_refusal_carries_the_sentence_aws_words_an_unvalidatable_binding_with() {
    assert_eq!(
        UNVALIDATED,
        "Unable to assume role and validate the specified targetGroupArn. Please verify that the \
         ECS service role being passed has the proper permissions.",
        "the message the refusal carries must be the sentence AWS words this class with, got \
         {UNVALIDATED:?}"
    );
}

/// RULE: the permissions in force on the role an EC2-launch-type create hands over decide
/// whether its load-balancer binding can be validated at all — and a binding they admit leaves
/// the service's task exactly one registered target of the group it named.
#[tokio::test]
async fn the_role_an_ec2_launch_type_create_hands_over_decides_its_binding() {
    let router = emulator();
    let setup = "the shared estate";
    let estate = given_estate(&router, setup).await;
    let instance = estate.instance.clone();
    given_active_capacity(&router, setup, &instance).await;

    let mut refused_groups: Vec<(&str, String)> = Vec::new();
    for row in ROWS {
        let case = row.case;
        let group_arn = given_group(&router, row, &estate.vpc, &estate.balancer_arn).await;
        let role = given_role(&router, row).await;
        if !row.admitted {
            refused_groups.push((case, group_arn.clone()));
        }

        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": row.service,
            "taskDefinition": FAMILY,
            "desiredCount": 1,
            "launchType": "EC2",
            "loadBalancers": [{
                "targetGroupArn": group_arn,
                "containerName": CONTAINER,
                "containerPort": 80,
            }],
        });
        if let Some(reference) = role.as_deref() {
            request["role"] = Value::String(reference.to_string());
        }
        let (status, answered) = ecs(&router, "CreateService", request).await;

        if !row.admitted {
            assert_eq!(
                status, REFUSED_STATUS,
                "case {case:?}: expected the create to be refused with {REFUSED_STATUS}, got \
                 {status} with {answered}"
            );
            assert!(
                answered["__type"]
                    .as_str()
                    .is_some_and(|kind| kind.ends_with(INVALID_PARAMETER)),
                "case {case:?}: expected {INVALID_PARAMETER}, got {answered}"
            );
            assert_eq!(
                answered["message"].as_str(),
                Some(UNVALIDATED),
                "case {case:?}: expected the sentence a binding that could not be validated \
                 earns, got {answered}"
            );
            assert!(
                !listed_in_cluster(&router, row.service, case).await,
                "case {case:?}: a refused create must leave no service in the cluster's listing"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be admitted, got {status} with {answered}"
        );
        assert!(
            listed_in_cluster(&router, row.service, case).await,
            "case {case:?}: an admitted create must leave its service in the cluster's listing"
        );

        // ...and the binding is really made: the scheduler places the task the count asks for on
        // the launched host, and that host is the one target of the group the binding named.
        let deadline = Instant::now() + DEADLINE;
        let mut targets = registered_targets(&router, &group_arn, case).await;
        while targets.is_empty() && Instant::now() < deadline {
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
            targets = registered_targets(&router, &group_arn, case).await;
        }
        assert_eq!(
            targets,
            vec![instance.clone()],
            "case {case:?}: expected exactly the host that runs the task to be the group's target"
        );
    }

    // ONE window at the end, over every refused row's group at once: a refused create made
    // nothing, so none of those groups ever gains a target. Looked at repeatedly so what is
    // asserted is an emptiness that HELD rather than one read before a registration would have
    // fallen due — and the window is shared, so the table does not pay for one per row.
    for _ in 0..SHARED_QUIET_LOOKS {
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        for (case, group_arn) in &refused_groups {
            let targets = registered_targets(&router, group_arn, case).await;
            assert!(
                targets.is_empty(),
                "case {case:?}: expected the group the refused create named to stay empty, got \
                 {targets:?}"
            );
        }
    }
}
