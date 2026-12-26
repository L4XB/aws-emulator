// SPDX-License-Identifier: CC0-1.0

//! What a BLUE/GREEN, LINEAR or CANARY rollout of this service does to the two target groups a
//! `loadBalancers` entry names and to the listener rules that route to them.
//!
//! RULE under test: **a rollout whose `DeploymentConfiguration$strategy` shifts traffic
//! registers the tasks of the revision it is deploying in the group the production traffic is
//! NOT on — the entry's `advancedConfiguration.alternateTargetGroupArn`, whichever of the two
//! groups that is for this rollout — keeps the revision it is replacing running and serving
//! production until its clean-up stage, points the TEST listener rule at the new revision's
//! group at its test traffic shift while the production rule still routes production to the old
//! one, and steps the PRODUCTION rule's forward weights onto the new group in the steps its own
//! strategy states, ending with the whole of the production traffic there.**
//!
//! The grounds are `ServiceDeployment$lifecycleStage`'s own account of the stages
//! (`smithy_query(query="doc",shape="ServiceDeployment",member="lifecycleStage")`): "SCALE_UP —
//! the green service revision scales up to 100% and launches new tasks. The green service
//! revision is not serving any traffic at this point"; "TEST_TRAFFIC_SHIFT — the blue and green
//! service revisions are running. The blue service revision handles 100% of the production
//! traffic. The green service revision is migrating from 0% to 100% of test traffic";
//! "PRODUCTION_TRAFFIC_SHIFT — production traffic is shifting to the green service revision …
//! For linear and canary deployments, this stage is invoked at every traffic shift step"; and
//! "CLEAN_UP — the stage when the blue service revision has completely scaled down to 0 running
//! tasks. The green service revision is now the production service revision after this stage".
//! `AdvancedConfiguration` is what names the resources it is carried out against: "Specify the
//! alternate target group, listener rules, and IAM role required for traffic shifting during
//! blue/green deployments", where `productionListenerRule` and `testListenerRule` each identify
//! "the … listener rule (in the case of an Application Load Balancer) or listener (in the case
//! for an Network Load Balancer)".
//!
//! Two of the enums do not agree, and the second test pins which of them a deployment reports
//! itself by: `DeploymentLifecycleHookStage` carries `PRE_PRODUCTION_TRAFFIC_SHIFT` and
//! `ServiceDeploymentLifecycleStage` does not
//! (`smithy_query(query="shape",shape="ServiceDeploymentLifecycleStage,DeploymentLifecycleHookStage")`),
//! so a rollout paused at a hook configured for that stage reports the deployment stage the
//! hook occurs before — `PRODUCTION_TRAFFIC_SHIFT`.
//!
//! The last rows are about what a ROLLBACK of such a rollout leaves — **rolling one back puts
//! the previous service revision back by RETURNING to the task set that is already running it,
//! so those tasks keep running at the same addresses, with the registrations and the health
//! their groups have already returned for them, while the tasks the undone rollout scaled up
//! are the ones torn down.** The grounds are what a rollback IS: `ContinueServiceDeployment`
//! "roll[s] back to the previous service revision" and `StopServiceDeployment$stopType`
//! `ROLLBACK` "rolls back the deployment to the previous service revision", and a rollout that
//! has not reached its clean-up still holds that revision's task set — "CLEAN_UP — the stage
//! when the blue service revision has completely scaled down to 0 running tasks" — so the
//! revision being gone back to is the one already serving and there is nothing about it to
//! release again.
//!
//! Three crates are mounted on ONE shared engine for it, the way the production router mounts
//! them: this service places the tasks, registers them and runs the rollout, Amazon EC2 owns the
//! network and the security-group rule that lets a check arrive, and Elastic Load Balancing v2
//! holds the registrations, checks them and holds the rules the shift is carried out on.
//! Everything is driven through the real operations, through the fixtures this crate's suites
//! already keep.
//!
//! The two tests differ along what the rule generalises over: the STRATEGY, and so the number of
//! steps the production traffic is shifted in (one, for blue/green; two halves, for a linear
//! rollout) and the stage its hooks pause at. Every clock-owed move is POLLED for until it
//! holds, never slept for, and each deadline is generous: a test asserts that the move HAPPENS,
//! not how fast this host runs.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::default_network_alb_service::{gatewayed_vpc, security_group};
use crate::ecs_wire::{create_cluster, ec2_form, list, ok, string, AWSVPC_START};
use crate::load_balancer_target_groups::{all_texts, elb_call, first_text, health_texts};

/// The cluster every service below runs in, and the container every revision declares.
const CLUSTER: &str = "bluegreen";
const CONTAINER: &str = "app";

/// An image whose own server serves a directory of its filesystem, so a task that comes up is
/// one the group's checks are answered by.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";

/// The directory that server serves, and the port it listens on — the `containerPort` each
/// revision declares, the port each binding names and each target group's own.
const DOCUMENT_ROOT: &str = "/usr/share/nginx/html";
const PORT: i64 = 80;

/// The port the TEST listener accepts connections on, which is not the production one: the two
/// paths are what the test shift and the production shift move independently.
const TEST_PORT: i64 = 8080;

/// The network these services run in.
const VPC_CIDR: &str = "10.91.0.0/16";
const SUBNET_CIDRS: [&str; 2] = ["10.91.1.0/24", "10.91.2.0/24"];

/// The role `advancedConfiguration.roleArn` names — "the IAM role that grants Amazon ECS
/// permission to call the Elastic Load Balancing APIs for you", which a configuration that
/// states none is refused for.
const INFRASTRUCTURE_ROLE: &str = "arn:aws:iam::000000000000:role/ecsInfrastructureRole";

/// The thresholds every target group is created with: the fewest consecutive checks a threshold
/// may ask for ("the range is 2-10"), so a registration reaches its verdict in as few checks as
/// the member allows.
const THRESHOLD: &str = "2";

/// The `TargetHealth$State` a registration the checks passed reaches.
const HEALTHY: &str = "healthy";

/// The `ServiceDeploymentStatus` values this suite waits for.
const IN_PROGRESS: &str = "IN_PROGRESS";
const SUCCESSFUL: &str = "SUCCESSFUL";

/// The `DeploymentLifecycleHookStatus` of a PAUSE hook the rollout is waiting at.
const AWAITING_ACTION: &str = "AWAITING_ACTION";

/// How long one clock-owed move is waited for, and how often it is looked at again. Generous on
/// purpose: every wait ends on its CONDITION, and the deadline is only here so a move that never
/// happens FAILS the test instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// The emulator this suite drives.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        std::sync::Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    // AWS Lambda is mounted beside them because a deployment lifecycle hook whose target type is
    // `AWS_LAMBDA` invokes a function that lives in that service, and the row about such a hook
    // reads what the function recorded of its own invocations.
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
    );
    router
}

/// One Elastic Load Balancing v2 call that must succeed, as the body it answered.
async fn elb_ok(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
    case: &str,
) -> String {
    let (status, body) = elb_call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {action} to answer 200, got {status} with {body}"
    );
    body
}

/// The network one test runs in: the VPC, its subnets, and the two security groups whose one
/// inbound rule lets a check of a task arrive.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    load_balancer_group: String,
    task_group: String,
}

/// Build that network through the operations a caller calls.
async fn network(router: &MultiServiceRouter, label: &str, case: &str) -> Network {
    let (vpc, subnets) = gatewayed_vpc(router, case, VPC_CIDR, SUBNET_CIDRS).await;
    let load_balancer_group = security_group(
        router,
        &vpc,
        &format!("{label}-alb"),
        "the load balancers own group",
        case,
    )
    .await;
    let task_group = security_group(
        router,
        &vpc,
        &format!("{label}-task"),
        "the tasks own group",
        case,
    )
    .await;
    ec2_form(
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &task_group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", "1"),
            ("IpPermissions.1.ToPort", "65535"),
            ("IpPermissions.1.Groups.1.GroupId", &load_balancer_group),
        ],
        case,
    )
    .await;
    Network {
        vpc,
        subnets,
        load_balancer_group,
        task_group,
    }
}

/// The front door one test deploys behind: the two target groups a blue/green rollout shifts
/// between and the two listeners that route to them.
///
/// Each listener forwards over BOTH groups from the start, which is what a caller configuring a
/// blue/green service sets up: a group no listener forwards to cannot be bound to a service at
/// all, and the shares the rollout moves are the weights of that forward.
struct FrontDoor {
    blue: String,
    green: String,
    production_listener: String,
    test_listener: String,
}

/// Create one `ip` target group named `label` in `network`.
async fn target_group(
    router: &MultiServiceRouter,
    network: &Network,
    label: &str,
    case: &str,
) -> String {
    let body = elb_ok(
        router,
        "CreateTargetGroup",
        &[
            ("Name", label),
            ("Protocol", "HTTP"),
            ("Port", &PORT.to_string()),
            ("TargetType", "ip"),
            ("VpcId", &network.vpc),
            ("HealthCheckProtocol", "HTTP"),
            ("HealthCheckPath", "/"),
            ("Matcher.HttpCode", "200"),
            ("HealthyThresholdCount", THRESHOLD),
            ("UnhealthyThresholdCount", THRESHOLD),
        ],
        case,
    )
    .await;
    first_text(&body, "TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: the target group {label} must be created"))
}

/// Build the front door: both groups, the load balancer, and the production and test listeners
/// that forward over the two groups with every share on the blue one.
async fn front_door(
    router: &MultiServiceRouter,
    network: &Network,
    label: &str,
    case: &str,
) -> FrontDoor {
    let blue = target_group(router, network, &format!("{label}-blue"), case).await;
    let green = target_group(router, network, &format!("{label}-green"), case).await;
    let balanced = elb_ok(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", label),
            ("Type", "application"),
            ("Scheme", "internet-facing"),
            ("Subnets.member.1", &network.subnets[0]),
            ("Subnets.member.2", &network.subnets[1]),
            ("SecurityGroups.member.1", &network.load_balancer_group),
        ],
        case,
    )
    .await;
    let balancer = first_text(&balanced, "LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: the load balancer must be created"));
    let listener = |port: i64| {
        let balancer = balancer.clone();
        let blue = blue.clone();
        let green = green.clone();
        async move {
            let body = elb_ok(
                router,
                "CreateListener",
                &[
                    ("LoadBalancerArn", &balancer),
                    ("Protocol", "HTTP"),
                    ("Port", &port.to_string()),
                    ("DefaultActions.member.1.Type", "forward"),
                    (
                        "DefaultActions.member.1.ForwardConfig.TargetGroups.member.1.TargetGroupArn",
                        &blue,
                    ),
                    (
                        "DefaultActions.member.1.ForwardConfig.TargetGroups.member.1.Weight",
                        "100",
                    ),
                    (
                        "DefaultActions.member.1.ForwardConfig.TargetGroups.member.2.TargetGroupArn",
                        &green,
                    ),
                    (
                        "DefaultActions.member.1.ForwardConfig.TargetGroups.member.2.Weight",
                        "1",
                    ),
                ],
                case,
            )
            .await;
            first_text(&body, "ListenerArn")
                .unwrap_or_else(|| panic!("case {case:?}: the listener on {port} must be created"))
        }
    };
    let production_listener = listener(PORT).await;
    let test_listener = listener(TEST_PORT).await;
    FrontDoor {
        blue,
        green,
        production_listener,
        test_listener,
    }
}

/// Register one `awsvpc`, Fargate-compatible revision of `family` whose container serves a
/// document carrying `body`, and answer its ARN.
async fn register(router: &MultiServiceRouter, family: &str, body: &str, case: &str) -> String {
    let program = format!(
        "mkdir -p {DOCUMENT_ROOT} && echo \"{body}\" > {DOCUMENT_ROOT}/index.html && \
         nginx -g 'daemon off;'"
    );
    let registered = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "portMappings": [{ "containerPort": PORT }],
                "command": ["/bin/sh", "-c", program],
            }],
        }),
        case,
    )
    .await;
    string(&registered["taskDefinition"], "taskDefinitionArn", case)
}

/// The `loadBalancers` entry a blue/green service binds: the production group, the alternate
/// group the rollout fills, and the two listener rules the shift is carried out on.
fn binding(door: &FrontDoor) -> Value {
    json!({
        "targetGroupArn": door.blue,
        "containerName": CONTAINER,
        "containerPort": PORT,
        "advancedConfiguration": {
            "alternateTargetGroupArn": door.green,
            "productionListenerRule": door.production_listener,
            "testListenerRule": door.test_listener,
            "roleArn": INFRASTRUCTURE_ROLE,
        },
    })
}

/// Create one Fargate service of `revision` behind `door`, under `strategy`.
async fn create_service(
    router: &MultiServiceRouter,
    network: &Network,
    door: &FrontDoor,
    service_name: &str,
    revision: &str,
    configuration: Value,
    case: &str,
) {
    ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": service_name,
            "taskDefinition": revision,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnets[0]],
                    "securityGroups": [network.task_group],
                    "assignPublicIp": "ENABLED",
                }
            },
            "loadBalancers": [binding(door)],
            "deploymentConfiguration": configuration,
        }),
        case,
    )
    .await;
}

/// Every service deployment of `service_name`, newest first, as `DescribeServiceDeployments`
/// reports them.
async fn deployments(router: &MultiServiceRouter, service_name: &str, case: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListServiceDeployments",
        json!({ "cluster": CLUSTER, "service": service_name }),
        case,
    )
    .await;
    let arns: Vec<String> = list(&listed, "serviceDeployments", case)
        .iter()
        .filter_map(|brief| brief["serviceDeploymentArn"].as_str().map(str::to_string))
        .collect();
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok(
        router,
        "DescribeServiceDeployments",
        json!({ "serviceDeploymentArns": arns }),
        case,
    )
    .await;
    let mut found = list(&described, "serviceDeployments", case);
    found.sort_by(|left, right| {
        right["createdAt"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&left["createdAt"].as_f64().unwrap_or_default())
    });
    found
}

/// Look again until `service_name` reports exactly `expected` service deployments and the newest
/// of them carries `status`, and answer that deployment.
async fn deployment_reaching(
    router: &MultiServiceRouter,
    service_name: &str,
    expected: usize,
    status: &str,
    case: &str,
) -> Value {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let found = deployments(router, service_name, case).await;
        if found.len() == expected
            && found
                .first()
                .is_some_and(|newest| newest["status"].as_str() == Some(status))
        {
            return found[0].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected} service deployment(s) with the newest in \
             {status}, got {found:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Look again until the newest service deployment of `service_name` is PAUSED at a hook, and
/// answer it.
async fn paused(router: &MultiServiceRouter, service_name: &str, case: &str) -> Value {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let found = deployments(router, service_name, case).await;
        let waiting = found.first().filter(|newest| {
            newest["status"].as_str() == Some(IN_PROGRESS)
                && newest["lifecycleHookDetails"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|hook| hook["status"].as_str() == Some(AWAITING_ACTION))
        });
        if let Some(waiting) = waiting {
            return waiting.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the rollout to pause at a lifecycle hook, got {found:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Take the CONTINUE action on the hook `deployment` is waiting at.
async fn resume(router: &MultiServiceRouter, deployment: &Value, case: &str) {
    let arn = string(deployment, "serviceDeploymentArn", case);
    let hook = deployment["lifecycleHookDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|hook| hook["status"].as_str() == Some(AWAITING_ACTION))
        .unwrap_or_else(|| panic!("case {case:?}: the rollout must be waiting at a hook"))
        .clone();
    ok(
        router,
        "ContinueServiceDeployment",
        json!({
            "serviceDeploymentArn": arn,
            "hookId": string(&hook, "hookId", case),
            "action": "CONTINUE",
        }),
        case,
    )
    .await;
}

/// The addresses one target group reports a HEALTHY registration for, sorted.
async fn healthy_in(router: &MultiServiceRouter, group: &str, case: &str) -> Vec<String> {
    let body = elb_ok(
        router,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group)],
        case,
    )
    .await;
    let states = health_texts(&body, "State");
    let mut healthy: Vec<String> = all_texts(&body, "Id")
        .into_iter()
        .enumerate()
        .filter(|(at, _)| states.get(*at).map(String::as_str) == Some(HEALTHY))
        .map(|(_, id)| id)
        .collect();
    healthy.sort();
    healthy
}

/// Look again until `group` reports exactly `expected` healthy registrations, and answer their
/// addresses.
async fn healthy_reaching(
    router: &MultiServiceRouter,
    group: &str,
    expected: usize,
    case: &str,
) -> Vec<String> {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let healthy = healthy_in(router, group, case).await;
        if healthy.len() == expected {
            return healthy;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected} healthy registration(s) in the target group, got \
             {healthy:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The weight one listener's default forward gives each target group, as
/// `DescribeListeners` reports it: `(blue share, green share)` for the two groups of `door`.
async fn shares(
    router: &MultiServiceRouter,
    door: &FrontDoor,
    listener: &str,
    case: &str,
) -> (i64, i64) {
    let body = elb_ok(
        router,
        "DescribeListeners",
        &[("ListenerArns.member.1", listener)],
        case,
    )
    .await;
    let groups = all_texts(&body, "TargetGroupArn");
    let weights = all_texts(&body, "Weight");
    let share = |group: &str| -> i64 {
        groups
            .iter()
            .position(|held| held == group)
            .and_then(|at| weights.get(at))
            .and_then(|weight| weight.parse::<i64>().ok())
            .unwrap_or_default()
    };
    (share(&door.blue), share(&door.green))
}

/// Look again until `listener` distributes its traffic as `expected`, and answer what it last
/// reported.
async fn shares_reaching(
    router: &MultiServiceRouter,
    door: &FrontDoor,
    listener: &str,
    expected: (i64, i64),
    case: &str,
) {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let held = shares(router, door, listener, case).await;
        if held == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the listener to distribute (blue, green) as {expected:?}, \
             got {held:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// A `PAUSE` lifecycle hook configured for `stages`.
fn pause_hook(stages: &[&str]) -> Value {
    json!({
        "targetType": "PAUSE",
        "lifecycleStages": stages,
    })
}

/// RULE: a blue/green rollout fills the alternate group with the new revision's tasks, keeps the
/// old revision serving production while it does, moves the TEST path onto the new group at its
/// test traffic shift, and moves the PRODUCTION path at its production shift.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_blue_green_rollout_fills_the_alternate_group_and_shifts_each_path_in_turn() {
    let case = "a blue/green rollout of a service bound to two target groups";
    let router = emulator();
    let network = network(&router, "bg", case).await;
    create_cluster(&router, CLUSTER, case).await;
    let door = front_door(&router, &network, "bg", case).await;
    let first = register(&router, "bgfamily", "BLUE-REVISION", case).await;
    let service_name = "bgservice";
    create_service(
        &router,
        &network,
        &door,
        service_name,
        &first,
        json!({ "strategy": "BLUE_GREEN" }),
        case,
    )
    .await;

    // The service's FIRST rollout shifts nothing: there is no revision to shift from, so its
    // task fills the group the production traffic already stands on and the rollout finishes.
    let blue_addresses = healthy_reaching(&router, &door.blue, 1, case).await;
    deployment_reaching(&router, service_name, 1, SUCCESSFUL, case).await;
    assert!(
        healthy_in(&router, &door.green, case).await.is_empty(),
        "case {case:?}: the first rollout registers nothing in the alternate group"
    );

    // The second release: the same service on a new revision, pausing after the scale-up and
    // after the test traffic shift so each half of the rule can be read where it holds.
    let second = register(&router, "bgfamily", "GREEN-REVISION", case).await;
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": service_name,
            "taskDefinition": second,
            "deploymentConfiguration": {
                "strategy": "BLUE_GREEN",
                "lifecycleHooks": [pause_hook(&["POST_SCALE_UP", "POST_TEST_TRAFFIC_SHIFT"])],
            },
        }),
        case,
    )
    .await;

    // At the post-scale-up pause the new revision's task is healthy in the ALTERNATE group, the
    // revision being replaced is still healthy in the group it fills, and both paths still route
    // to that group.
    let green_addresses = healthy_reaching(&router, &door.green, 1, case).await;
    assert_ne!(
        green_addresses, blue_addresses,
        "case {case:?}: the alternate group holds the new revision's own task, got \
         {green_addresses:?} beside {blue_addresses:?}"
    );
    let held = paused(&router, service_name, case).await;
    assert_eq!(
        held["lifecycleStage"].as_str(),
        Some("POST_SCALE_UP"),
        "case {case:?}: expected the rollout to pause after the scale-up, got {held}"
    );
    assert_eq!(
        healthy_in(&router, &door.blue, case).await,
        blue_addresses,
        "case {case:?}: the revision being replaced keeps serving production while the new one \
         is verified"
    );
    assert_eq!(
        shares(&router, &door, &door.production_listener, case).await,
        (100, 0),
        "case {case:?}: no production traffic has been shifted at the post-scale-up pause"
    );
    assert_eq!(
        shares(&router, &door, &door.test_listener, case).await,
        (100, 0),
        "case {case:?}: no test traffic has been shifted at the post-scale-up pause either"
    );

    // Resumed, the rollout shifts the TEST path onto the new revision's group and pauses with
    // the production path still on the old one.
    resume(&router, &held, case).await;
    let held = paused(&router, service_name, case).await;
    assert_eq!(
        held["lifecycleStage"].as_str(),
        Some("POST_TEST_TRAFFIC_SHIFT"),
        "case {case:?}: expected the rollout to pause after the test traffic shift, got {held}"
    );
    assert_eq!(
        shares(&router, &door, &door.test_listener, case).await,
        (0, 100),
        "case {case:?}: the test path serves the new revision from its test traffic shift on"
    );
    assert_eq!(
        shares(&router, &door, &door.production_listener, case).await,
        (100, 0),
        "case {case:?}: the production path still serves the revision being replaced"
    );

    // And resumed again it shifts the production path, scales the old revision down and ends.
    resume(&router, &held, case).await;
    shares_reaching(&router, &door, &door.production_listener, (0, 100), case).await;
    deployment_reaching(&router, service_name, 2, SUCCESSFUL, case).await;
    let serving = healthy_reaching(&router, &door.green, 1, case).await;
    assert_eq!(
        serving, green_addresses,
        "case {case:?}: the new revision's task is what production is served out of, got \
         {serving:?}"
    );
}

/// RULE: a linear rollout pauses before EVERY traffic shift step, reports the deployment stage
/// that pause occurs before, and steps the production rule's shares onto the new group by the
/// percentage its own configuration states.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_linear_rollout_pauses_before_every_step_and_steps_the_production_shares() {
    let case = "a linear rollout shifting half the production traffic at each step";
    let router = emulator();
    let network = network(&router, "lin", case).await;
    create_cluster(&router, CLUSTER, case).await;
    let door = front_door(&router, &network, "lin", case).await;
    let first = register(&router, "linfamily", "BLUE-REVISION", case).await;
    let service_name = "linservice";
    create_service(
        &router,
        &network,
        &door,
        service_name,
        &first,
        json!({
            "strategy": "LINEAR",
            "linearConfiguration": { "stepPercent": 50, "stepBakeTimeInMinutes": 0 },
        }),
        case,
    )
    .await;
    healthy_reaching(&router, &door.blue, 1, case).await;
    deployment_reaching(&router, service_name, 1, SUCCESSFUL, case).await;

    let second = register(&router, "linfamily", "GREEN-REVISION", case).await;
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": service_name,
            "taskDefinition": second,
            "deploymentConfiguration": {
                "strategy": "LINEAR",
                "linearConfiguration": { "stepPercent": 50, "stepBakeTimeInMinutes": 0 },
                "lifecycleHooks": [pause_hook(&["PRE_PRODUCTION_TRAFFIC_SHIFT"])],
            },
        }),
        case,
    )
    .await;

    // The shares the production rule holds BEFORE each step, read where the rollout pauses: the
    // hook is configured for a stage `ServiceDeploymentLifecycleStage` does not name, so the
    // deployment reports the stage that pause occurs before.
    let expected_before: [(i64, i64); 2] = [(100, 0), (50, 50)];
    for (step, before) in expected_before.iter().enumerate() {
        let held = paused(&router, service_name, case).await;
        assert_eq!(
            held["lifecycleStage"].as_str(),
            Some("PRODUCTION_TRAFFIC_SHIFT"),
            "case {case:?} step {step}: expected the pause to be reported under the deployment \
             stage it occurs before, got {held}"
        );
        let shares = shares(&router, &door, &door.production_listener, case).await;
        assert_eq!(
            shares, *before,
            "case {case:?} step {step}: expected the production shares {before:?} before the \
             step, got {shares:?}"
        );
        resume(&router, &held, case).await;
    }
    shares_reaching(&router, &door, &door.production_listener, (0, 100), case).await;
    deployment_reaching(&router, service_name, 2, SUCCESSFUL, case).await;
}

/// RULE: a rollout whose configuration puts an `AWS_LAMBDA` hook at a stage INVOKES that hook's
/// function there — once per time the rollout reaches the stage, which for a canary rollout's
/// production traffic shift is once per shift STEP ("For linear and canary deployments, this
/// stage is invoked at every traffic shift step") — and travels on only on the status the
/// function reports.
///
/// Read from the FUNCTION's side: the function records every event it was handed, so the rows
/// assert on the invocations that were really made and on the shares the rollout had shifted by
/// then, rather than on the status Amazon ECS reports for the hook.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_canary_rollout_invokes_its_production_shift_hook_at_every_step() {
    let case = "a canary rollout whose production shift runs a function hook";
    const FUNCTION_NAME: &str = "canary-shift-hook";
    let router = emulator();
    let network = network(&router, "cny", case).await;
    create_cluster(&router, CLUSTER, case).await;
    let door = front_door(&router, &network, "cny", case).await;
    let canary = json!({
        "strategy": "CANARY",
        "canaryConfiguration": { "canaryPercent": 50, "canaryBakeTimeInMinutes": 0 },
    });
    let first = register(&router, "cnyfamily", "BLUE-REVISION", case).await;
    let service_name = "cnyservice";
    create_service(
        &router,
        &network,
        &door,
        service_name,
        &first,
        canary.clone(),
        case,
    )
    .await;
    healthy_reaching(&router, &door.blue, 1, case).await;
    deployment_reaching(&router, service_name, 1, SUCCESSFUL, case).await;

    // The function the hook invokes, which records every event it is handed.
    let function = crate::service_deployment_lambda_hooks::given_function(
        &router,
        FUNCTION_NAME,
        crate::service_deployment_lambda_hooks::RECORDING_SOURCE,
        case,
    )
    .await;

    let second = register(&router, "cnyfamily", "GREEN-REVISION", case).await;
    let mut configuration = canary;
    configuration["lifecycleHooks"] = json!([
        crate::service_deployment_lambda_hooks::lambda_hook(
            &function,
            "PRODUCTION_TRAFFIC_SHIFT",
            "SUCCEEDED",
        )
    ]);
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": service_name,
            "taskDefinition": second,
            "deploymentConfiguration": configuration,
        }),
        case,
    )
    .await;

    // The rollout runs to its end on the statuses the function reported: a canary shifts in two
    // steps, so the hook at that stage was reached — and its function invoked — twice.
    shares_reaching(&router, &door, &door.production_listener, (0, 100), case).await;
    deployment_reaching(&router, service_name, 2, SUCCESSFUL, case).await;
    let events =
        crate::service_deployment_lambda_hooks::recorded_events(&router, FUNCTION_NAME, case).await;
    assert_eq!(
        events.len(),
        2,
        "case {case:?}: expected one invocation per traffic shift step, got {events:?}"
    );
    for (step, event) in events.iter().enumerate() {
        assert_eq!(
            event["lifecycleStage"],
            json!("PRODUCTION_TRAFFIC_SHIFT"),
            "case {case:?} step {step}: expected the stage the hook is configured at, got {event}"
        );
        assert!(
            event["executionId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?} step {step}: expected the hook execution the function was invoked \
             for, got {event}"
        );
    }
    // Each step's invocation is its OWN hook execution, which is what makes the two of them two
    // runs of the hook rather than one reported twice.
    assert_ne!(
        events[0]["executionId"], events[1]["executionId"],
        "case {case:?}: expected a hook execution of its own per step, got {events:?}"
    );
}

/// The `ServiceDeploymentStatus` a rollout that was rolled back ends in.
const ROLLBACK_SUCCESSFUL: &str = "ROLLBACK_SUCCESSFUL";

/// How a caller asks for the rollback — the two calls that mean "Rolls back the deployment to
/// the previous service revision", which is what the rows below generalise over beside the
/// stage the rollout is held at when it is asked for.
#[derive(Clone, Copy)]
enum AskedThrough {
    /// `ContinueServiceDeployment$action` `ROLLBACK`, on the hook the rollout waits at.
    HookAction,
    /// `StopServiceDeployment$stopType` `ROLLBACK`.
    StopType,
}

/// One row of the rollback rule: the fixtures it runs over, the stage its rollout is held at
/// and the call that rolls it back.
struct RollbackRow {
    case: &'static str,
    /// Names the network, the front door and its two groups, one set per row.
    label: &'static str,
    family: &'static str,
    service: &'static str,
    /// The `DeploymentLifecycleHookStage` the PAUSE hook holds the rollout at.
    stage: &'static str,
    asked_through: AskedThrough,
}

/// The ARNs of the tasks `service_name` is running, sorted — the task SET behind the service,
/// which is what tells a revision that was kept from one that was replaced.
async fn running_task_arns(
    router: &MultiServiceRouter,
    service_name: &str,
    case: &str,
) -> Vec<String> {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "serviceName": service_name, "desiredStatus": "RUNNING" }),
        case,
    )
    .await;
    let mut arns: Vec<String> = list(&listed, "taskArns", case)
        .iter()
        .filter_map(|arn| arn.as_str().map(str::to_string))
        .collect();
    arns.sort();
    arns
}

/// `Service$taskDefinition`, as `DescribeServices` reports it.
async fn reported_revision(router: &MultiServiceRouter, service_name: &str, case: &str) -> String {
    let described = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [service_name] }),
        case,
    )
    .await;
    let services = list(&described, "services", case);
    let reported = services
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: the service must be described"));
    string(reported, "taskDefinition", case)
}

/// Ask for the rollback of the rollout `deployment` is holding, through the call `through`
/// names.
async fn roll_back(
    router: &MultiServiceRouter,
    deployment: &Value,
    through: AskedThrough,
    case: &str,
) {
    let arn = string(deployment, "serviceDeploymentArn", case);
    match through {
        AskedThrough::HookAction => {
            let hook = deployment["lifecycleHookDetails"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|hook| hook["status"].as_str() == Some(AWAITING_ACTION))
                .unwrap_or_else(|| panic!("case {case:?}: the rollout must be waiting at a hook"))
                .clone();
            ok(
                router,
                "ContinueServiceDeployment",
                json!({
                    "serviceDeploymentArn": arn,
                    "hookId": string(&hook, "hookId", case),
                    "action": "ROLLBACK",
                }),
                case,
            )
            .await;
        }
        AskedThrough::StopType => {
            ok(
                router,
                "StopServiceDeployment",
                json!({ "serviceDeploymentArn": arn, "stopType": "ROLLBACK" }),
                case,
            )
            .await;
        }
    }
}

/// RULE: rolling a traffic-shifting rollout back puts the previous service revision back by
/// RETURNING to the task set that is already running it — the tasks of that revision keep
/// running, at the same addresses and with the registrations and health their groups have
/// already returned for them — while the tasks the rollout being undone scaled up are the ones
/// torn down.
///
/// Driven over one row: every row creates a service on a blue revision, releases a green one
/// behind a PAUSE hook, rolls the release back from that pause, and reads the production group,
/// the task set and the service back afterwards.
async fn a_rollback_returns_to_the_running_revision(row: &RollbackRow) {
    let case = row.case;
    let router = emulator();
    let network = network(&router, row.label, case).await;
    create_cluster(&router, CLUSTER, case).await;
    let door = front_door(&router, &network, row.label, case).await;
    let blue_revision = register(&router, row.family, "BLUE-REVISION", case).await;
    create_service(
        &router,
        &network,
        &door,
        row.service,
        &blue_revision,
        json!({ "strategy": "BLUE_GREEN", "bakeTimeInMinutes": 0 }),
        case,
    )
    .await;

    // What production is serving before the release: one healthy target in the production group
    // and the one task behind it. This is the revision the rollback goes back to.
    let blue_addresses = healthy_reaching(&router, &door.blue, 1, case).await;
    deployment_reaching(&router, row.service, 1, SUCCESSFUL, case).await;
    let blue_tasks = running_task_arns(&router, row.service, case).await;
    assert_eq!(
        blue_tasks.len(),
        1,
        "case {case:?}: expected the service to run the one task it wants, got {blue_tasks:?}"
    );

    // The release that is going to be rolled back, held at the row's own stage with its task
    // scaled up in the alternate group.
    let green_revision = register(&router, row.family, "GREEN-REVISION", case).await;
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": row.service,
            "taskDefinition": green_revision,
            "deploymentConfiguration": {
                "strategy": "BLUE_GREEN",
                "bakeTimeInMinutes": 0,
                "lifecycleHooks": [pause_hook(&[row.stage])],
            },
        }),
        case,
    )
    .await;
    let green_addresses = healthy_reaching(&router, &door.green, 1, case).await;
    assert_ne!(
        green_addresses, blue_addresses,
        "case {case:?}: the alternate group holds the released revision's own task, got \
         {green_addresses:?} beside {blue_addresses:?}"
    );
    let held = paused(&router, row.service, case).await;

    // Rolled back from that pause, the rollout ends in a terminal rollback and the task it
    // scaled up leaves the group it filled.
    roll_back(&router, &held, row.asked_through, case).await;
    deployment_reaching(&router, row.service, 2, ROLLBACK_SUCCESSFUL, case).await;
    healthy_reaching(&router, &door.green, 0, case).await;

    // And the revision put back is the one that was already running: the SAME task, still
    // registered and healthy at the SAME address in the production group, under the service's
    // own reading of the revision it runs.
    let serving = healthy_in(&router, &door.blue, case).await;
    assert_eq!(
        serving, blue_addresses,
        "case {case:?}: expected the production group to still hold the address it was serving \
         out of, got {serving:?} where {blue_addresses:?} was healthy before the release"
    );
    let running = running_task_arns(&router, row.service, case).await;
    assert_eq!(
        running, blue_tasks,
        "case {case:?}: expected the rollback to keep the task set it went back to, got \
         {running:?} where {blue_tasks:?} was running before the release"
    );
    let reported = reported_revision(&router, row.service, case).await;
    assert_eq!(
        reported, blue_revision,
        "case {case:?}: expected the service to run the revision the rollback put back, got \
         {reported}"
    );
    let production = shares(&router, &door, &door.production_listener, case).await;
    assert_eq!(
        production,
        (100, 0),
        "case {case:?}: expected the production path to stay on the revision it was serving, got \
         {production:?}"
    );
}

/// The row the recorded client drives: a rollback asked for through the hook action at the pause
/// after the scale-up, before any traffic has been shifted at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rollback_at_the_post_scale_up_pause_returns_to_the_running_revision() {
    a_rollback_returns_to_the_running_revision(&RollbackRow {
        case: "a ROLLBACK action on the hook holding a rollout after its scale-up",
        label: "rbsu",
        family: "rbsufamily",
        service: "rbsuservice",
        stage: "POST_SCALE_UP",
        asked_through: AskedThrough::HookAction,
    })
    .await;
}

/// The same rule one stage later: the TEST path has already been pointed at the released
/// revision's group, so the rollout is further along — and the production task set is still the
/// one the rollback returns to.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rollback_at_the_test_traffic_shift_pause_returns_to_the_running_revision() {
    a_rollback_returns_to_the_running_revision(&RollbackRow {
        case: "a ROLLBACK action on the hook holding a rollout after its test traffic shift",
        label: "rbts",
        family: "rbtsfamily",
        service: "rbtsservice",
        stage: "POST_TEST_TRAFFIC_SHIFT",
        asked_through: AskedThrough::HookAction,
    })
    .await;
}

/// And the same rule through the OTHER call that rolls a rollout back, which is what makes the
/// retained task set the rollback's own rather than the hook action's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_with_the_rollback_stop_type_returns_to_the_running_revision() {
    a_rollback_returns_to_the_running_revision(&RollbackRow {
        case: "a StopServiceDeployment with the ROLLBACK stop type over a held rollout",
        label: "rbst",
        family: "rbstfamily",
        service: "rbstservice",
        stage: "POST_SCALE_UP",
        asked_through: AskedThrough::StopType,
    })
    .await;
}
