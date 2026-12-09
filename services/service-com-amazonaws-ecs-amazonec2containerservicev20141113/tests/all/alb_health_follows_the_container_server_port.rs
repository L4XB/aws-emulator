// SPDX-License-Identifier: CC0-1.0

//! An ECS task is reported a HEALTHY target only on the port the server inside its container
//! is actually listening on — not on every port its revision happens to declare.
//!
//! RULE: a load balancer health-checks a registration by CONNECTING to the target group's
//! effective health-check port — `HealthCheckPort` where it names one, and the port the target
//! receives traffic on (`TargetDescription$Port`, "the port on which the target is listening",
//! which for a task Amazon ECS registered is `LoadBalancer$containerPort`) otherwise — and only
//! a server LISTENING on that port answers it. So a task whose container's own program serves
//! another port answers no check of it: the registration is never reported `healthy` and settles
//! on `unhealthy` with the reason the checks failed for and a description, exactly as an
//! unreachable target does, while a check that reaches the port the container's server listens on
//! converges to `healthy` with no reason code ("if the target state is `healthy`, a reason code is
//! not provided", `TargetHealth$Reason`).
//!
//! A declared `portMappings` entry is a declaration about the task's networking, not a server:
//! what ANSWERS at the task's address is the server its container's command started
//! (`state::container_servers`), which is the very server a `forward` of a client's request to
//! that target is answered by — so the check and the forward cannot disagree about which ports
//! that task answers on.
//!
//! Three stores have to agree for that to hold, which is why this suite drives all three over one
//! engine: this service places the task, runs its container's program and registers the task as a
//! target; Amazon EC2 holds the network the placement resolves against and the security-group
//! rules that decide whether a check arrives; and Elastic Load Balancing v2 holds the
//! registration and reports its health. Everything is driven through the real operations, so what
//! is asserted is what each service persisted.
//!
//! The rows differ along what the rule generalises over: the port the group and the binding name
//! (the one the container's server listens on, and two that nothing in the task listens on, at
//! different values), and a target group whose OWN port is not the port the binding registers the
//! task on — which is checked at the registered port and not at the group's.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::default_network_alb_service::{gatewayed_vpc, security_group};
use crate::ecs_wire::{count, create_cluster, ec2_form, list, ok, AWSVPC_START};
use crate::load_balancer_target_groups::{all_texts, elb_call, first_text, health_texts};

/// The cluster every row's service runs in, and the container every revision declares.
const CLUSTER: &str = "serverport";
const CONTAINER: &str = "app";

/// An image whose own command runs a web server, held in a public container registry: the
/// container of such an image serves whether or not its revision wrote that invocation out, and
/// the port it serves is the one its shipped configuration listens on.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The port that server listens on, which is the port a check of such a task is answered on.
const SERVED_PORT: i64 = 80;

/// The network this suite builds: the VPC and the two subnets the load balancer and the tasks
/// are placed in.
const VPC_CIDR: &str = "10.74.0.0/16";
const SUBNET_CIDRS: [&str; 2] = ["10.74.1.0/24", "10.74.2.0/24"];

/// The `TargetHealth$State` values this suite asserts, from `TargetHealthStateEnum`
/// (`smithy_query(query="shape", shape="TargetHealthStateEnum",
/// model_path="services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`).
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";

/// The `TargetHealth$Reason` values that member's own documentation gives for `unhealthy`:
/// "Target.Timeout - The health check requests timed out" and "Target.FailedHealthChecks - The
/// load balancer received an error while establishing a connection to the target or the target
/// response was malformed".
const UNANSWERED_REASONS: &[&str] = &["Target.Timeout", "Target.FailedHealthChecks"];

/// The `HealthCheckIntervalSeconds` every group below is created with, and the thresholds a
/// verdict takes: a verdict is a run of consecutive checks one interval apart, so a suite that
/// waits for one asks for the shortest interval the member admits ("the range is 5-300").
const INTERVAL_SECONDS: &str = "5";
const THRESHOLD: &str = "2";

/// How long a row waits for the moves the clock owes it — the task's start ([`AWSVPC_START`]),
/// the registration that start owes and the run of checks a verdict takes — and how often it
/// looks again. Generous on purpose: every wait looks for its CONDITION, and the deadline is
/// only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// One row: the ports its group, its binding and its revision name, and the verdict the
/// registration of its task must reach.
struct Row {
    case: &'static str,
    /// The name its target group, its service and its task-definition family are built from, so
    /// two rows never collide in the stores that hold them.
    label: &'static str,
    /// The listener port that makes its group one the load balancer forwards to, which is what
    /// starts the health checking of the group's registrations.
    listener_port: &'static str,
    /// `CreateTargetGroup$Port`, "the port on which the targets receive traffic".
    group_port: &'static str,
    /// `LoadBalancer$containerPort`, which the revision declares a `portMappings` entry for —
    /// so the binding is one `CreateService` accepts — and which the registration takes the
    /// target at.
    container_port: i64,
    /// The `TargetHealth$State` the registration must settle on.
    state: &'static str,
    /// The `TargetHealth$Reason` values AWS gives for that state; empty for a state reported
    /// without a reason code.
    reasons: &'static [&'static str],
    /// The `TargetHealthDescription$HealthCheckPort` the read must report: the port the check
    /// connects to.
    checked_port: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a group and a binding on the port the container's own server listens on",
        label: "served",
        listener_port: "80",
        group_port: "80",
        container_port: SERVED_PORT,
        state: HEALTHY,
        reasons: &[],
        checked_port: "80",
    },
    Row {
        case: "the recorded mismatch: a group and a binding on a declared port the container's \
               server does not listen on",
        label: "mismatch",
        listener_port: "8080",
        group_port: "8080",
        container_port: 8080,
        state: UNHEALTHY,
        reasons: UNANSWERED_REASONS,
        checked_port: "8080",
    },
    Row {
        case: "the same mismatch at another declared port",
        label: "elsewhere",
        listener_port: "9000",
        group_port: "9000",
        container_port: 9000,
        state: UNHEALTHY,
        reasons: UNANSWERED_REASONS,
        checked_port: "9000",
    },
    Row {
        case: "a group whose own port is not the port its binding registers the task on, which \
               is checked at the registered port",
        label: "registered",
        listener_port: "8081",
        group_port: "8081",
        container_port: SERVED_PORT,
        state: HEALTHY,
        reasons: &[],
        checked_port: "80",
    },
];

/// The emulator this suite drives: this service, Amazon EC2 and Elastic Load Balancing v2 over
/// ONE shared engine, as the production router mounts them.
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
            engine,
        ),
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

/// The network every row runs in: the VPC and subnets, the load balancer's own security group
/// and the tasks', whose inbound rule admits a connection from the load balancer on every port
/// a row checks — so what a row asserts is the PORT the check connects to and never a rule that
/// kept the check from arriving.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    load_balancer_group: String,
    task_group: String,
}

/// Build that network through the operations a caller calls.
async fn network(router: &MultiServiceRouter, case: &str) -> Network {
    let (vpc, subnets) = gatewayed_vpc(router, case, VPC_CIDR, SUBNET_CIDRS).await;
    let load_balancer_group =
        security_group(router, &vpc, "serverport-alb", "the load balancers own group", case).await;
    let task_group =
        security_group(router, &vpc, "serverport-task", "the tasks own group", case).await;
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

/// The ONE load balancer of this suite, in that network.
async fn load_balancer(router: &MultiServiceRouter, network: &Network, case: &str) -> String {
    first_text(
        &elb_ok(
            router,
            "CreateLoadBalancer",
            &[
                ("Name", "serverport-alb"),
                ("Subnets.member.1", &network.subnets[0]),
                ("Subnets.member.2", &network.subnets[1]),
                ("SecurityGroups.member.1", &network.load_balancer_group),
            ],
            case,
        )
        .await,
        "LoadBalancerArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the load balancer must be created"))
}

/// The `ip` target group one row binds, with a listener of the suite's load balancer forwarding
/// to it — a group nothing forwards to is a group whose targets nothing checks.
async fn target_group(
    router: &MultiServiceRouter,
    row: &Row,
    network: &Network,
    balancer: &str,
) -> String {
    let case = row.case;
    let group = first_text(
        &elb_ok(
            router,
            "CreateTargetGroup",
            &[
                ("Name", row.label),
                ("Protocol", "HTTP"),
                ("Port", row.group_port),
                ("TargetType", "ip"),
                ("VpcId", &network.vpc),
                ("HealthCheckProtocol", "HTTP"),
                ("HealthCheckPath", "/"),
                ("Matcher.HttpCode", "200"),
                ("HealthCheckIntervalSeconds", INTERVAL_SECONDS),
                ("HealthyThresholdCount", THRESHOLD),
                ("UnhealthyThresholdCount", THRESHOLD),
            ],
            case,
        )
        .await,
        "TargetGroupArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the target group must be created"));
    elb_ok(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", balancer),
            ("Protocol", "HTTP"),
            ("Port", row.listener_port),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", &group),
        ],
        case,
    )
    .await;
    group
}

/// Register the revision one row's service runs — an `awsvpc`, Fargate-compatible revision whose
/// one container runs the image's own server and declares the row's container port — and place
/// the service that binds `group` on it.
async fn place(router: &MultiServiceRouter, row: &Row, group: &str, network: &Network) {
    let case = row.case;
    let family = format!("{}family", row.label);
    ok(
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
                "portMappings": [{ "containerPort": row.container_port }],
            }],
        }),
        case,
    )
    .await;
    ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": row.label,
            "taskDefinition": family,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnets[0]],
                    "securityGroups": [network.task_group],
                    // The task's own public address, which is what makes the internet gateway
                    // its subnet routes through a path to the image's registry.
                    "assignPublicIp": "ENABLED",
                }
            },
            "loadBalancers": [{
                "targetGroupArn": group,
                "containerName": CONTAINER,
                "containerPort": row.container_port,
            }],
        }),
        case,
    )
    .await;
}

/// One registration as `DescribeTargetHealth` reports it: the address it names, the port the
/// check connects to, and the state, reason and description of its health.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    id: String,
    checked_port: String,
    state: String,
    reason: String,
    description: String,
}

/// Every registration one group reports, read so each member's own leaves stay together: the
/// state, reason and description come out of the health's OWN block, because the administrative
/// override reported beside it carries members of those names too.
async fn health(router: &MultiServiceRouter, group: &str, case: &str) -> Vec<Reported> {
    let body = elb_ok(
        router,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group)],
        case,
    )
    .await;
    let ids = all_texts(&body, "Id");
    let ports = all_texts(&body, "HealthCheckPort");
    let states = health_texts(&body, "State");
    let reasons = health_texts(&body, "Reason");
    let descriptions = health_texts(&body, "Description");
    ids.into_iter()
        .enumerate()
        .map(|(at, id)| Reported {
            id,
            checked_port: ports.get(at).cloned().unwrap_or_default(),
            state: states.get(at).cloned().unwrap_or_default(),
            reason: reasons.get(at).cloned().unwrap_or_default(),
            description: descriptions.get(at).cloned().unwrap_or_default(),
        })
        .collect()
}

/// The one registration of `group` once it reports `wanted`, and every state it was reported in
/// on the way there — which is what pins that a row expecting a verdict of failing checks was
/// never reported `healthy` before it.
async fn health_reaching(
    router: &MultiServiceRouter,
    row: &Row,
    group: &str,
    wanted: &str,
) -> (Vec<Reported>, Vec<String>) {
    let case = row.case;
    let deadline = Instant::now() + DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let reported = health(router, group, case).await;
        for entry in &reported {
            if seen.last().map(String::as_str) != Some(entry.state.as_str()) {
                seen.push(entry.state.clone());
            }
        }
        let settled = !reported.is_empty() && reported.iter().all(|entry| entry.state == wanted);
        if settled || Instant::now() >= deadline {
            return (reported, seen);
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The address of the one RUNNING task of one row's service, once the clock has started it.
async fn running_task_address(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let described = ok(
            router,
            "DescribeServices",
            json!({ "cluster": CLUSTER, "services": [row.label] }),
            case,
        )
        .await;
        let service = list(&described, "services", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the service must read back, got {described}"));
        if count(&service, "runningCount", case) == 1 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the service to run its one task, got {service}"
        );
        tokio::time::sleep(POLL).await;
    }
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "serviceName": row.label }),
        case,
    )
    .await;
    let arns = list(&listed, "taskArns", case);
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        case,
    )
    .await;
    let task = list(&described, "tasks", case)
        .into_iter()
        .find(|task| task["lastStatus"].as_str() == Some("RUNNING"))
        .unwrap_or_else(|| panic!("case {case:?}: the service must run a task, got {described}"));
    list(&task, "attachments", case)
        .iter()
        .flat_map(|attachment| list(attachment, "details", case))
        .find(|detail| detail["name"].as_str() == Some("privateIPv4Address"))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: the task carries its interface's address"))
}

#[tokio::test]
async fn a_tasks_target_health_follows_the_port_its_containers_server_listens_on() {
    let router = emulator();
    create_cluster(&router, CLUSTER, "the cluster").await;
    let network = network(&router, "the network").await;
    let balancer = load_balancer(&router, &network, "the load balancer").await;

    // Every row's resources are created first, so the spans their tasks and their checks are
    // owed run together rather than one row at a time.
    let mut built: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let group = target_group(&router, row, &network, &balancer).await;
        place(&router, row, &group, &network).await;
        built.push((row, group));
    }

    for (row, group) in &built {
        let case = row.case;
        let address = running_task_address(&router, row).await;
        let (reported, seen) = health_reaching(&router, row, group, row.state).await;
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected one description for the one running task, got {reported:?}"
        );
        let entry = &reported[0];
        assert_eq!(
            entry.id, address,
            "case {case:?}: the registration must name the task's own address, got {entry:?}"
        );
        assert_eq!(
            entry.state, row.state,
            "case {case:?}: expected the registration of the task at {address} to be \
             {expected:?}, got {entry:?} after the states {seen:?}",
            expected = row.state
        );
        assert_eq!(
            entry.checked_port, row.checked_port,
            "case {case:?}: expected the check to connect to port {expected:?}, got {entry:?}",
            expected = row.checked_port
        );
        if row.reasons.is_empty() {
            assert!(
                entry.reason.is_empty() && entry.description.is_empty(),
                "case {case:?}: a healthy registration carries no reason code, got {entry:?}"
            );
        } else {
            assert!(
                !seen.iter().any(|state| state == HEALTHY),
                "case {case:?}: a registration on a port the container's server does not \
                 listen on must never be reported {HEALTHY}, got the states {seen:?}"
            );
            assert!(
                row.reasons.contains(&entry.reason.as_str()),
                "case {case:?}: expected one of the reasons {expected:?}, got {entry:?}",
                expected = row.reasons
            );
            assert!(
                !entry.description.is_empty(),
                "case {case:?}: a non-healthy state carries a description, got {entry:?}"
            );
        }
    }
}
