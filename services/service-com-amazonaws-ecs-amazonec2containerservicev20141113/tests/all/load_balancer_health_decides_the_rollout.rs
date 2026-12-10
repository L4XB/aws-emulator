// SPDX-License-Identifier: CC0-1.0

//! What the LOAD BALANCER's own health checks decide about a rollout of this service, and what a
//! client in front of that load balancer is served while the rollout they reject is in progress.
//!
//! RULE under test: **the checks a load balancer makes of the targets this service registered
//! are checks the service DEFINES for its tasks, so a rollout whose tasks the group has returned
//! no healthy status for has not reached a steady state; such a task is stopped, replaced and
//! counted by the deployment circuit breaker — which takes that rollout to the terminal `FAILED`
//! and rolls the service back to the revision that last completed — while the revision being
//! replaced keeps running and the address the load balancer published keeps answering with ITS
//! bytes. The stop is made under the one constraint that states it, `minimumHealthyPercent`, so
//! a service whose only task the group found unhealthy keeps that task and its registration,
//! because stopping it would leave the service below the tasks it must keep running.**
//!
//! The grounds are `DeploymentConfiguration$minimumHealthyPercent`'s own two sentences. For a
//! service that uses a load balancer, "if a task has no essential containers with a health check
//! defined, the service scheduler will wait for the load balancer target group health check to
//! return a healthy status before counting the task towards the minimum healthy percent total" —
//! so such a task is neither one the rollout has settled on nor one the floor holds the
//! scheduler to keeping. And: "if any tasks are unhealthy and if `maximumPercent` doesn't allow
//! the Amazon ECS scheduler to start replacement tasks, the scheduler stops the unhealthy tasks
//! one-by-one — using the `minimumHealthyPercent` as a constraint — to clear up capacity to
//! launch replacement tasks". `Deployment$failedTasks` counts a task that "fails any of its
//! defined health checks and is stopped", `Deployment$rolloutState` makes `FAILED` where "the
//! service fails to reach a steady state and circuit breaker is turned on", and
//! `DeploymentCircuitBreaker$rollback` decides where that leaves the service ("the service is
//! rolled back to the last deployment that completed successfully").
//!
//! Three crates are mounted on ONE shared engine for it, as the production router mounts them:
//! this service places the tasks, registers them and runs the rollout, Amazon EC2 owns the
//! network and the security-group rule that lets a check arrive, and Elastic Load Balancing v2
//! makes the checks, reports the verdict and answers the client. Everything is driven through
//! the real operations, through the fixtures this crate's suites already keep.
//!
//! The rows differ along what the rule generalises over: whether the revision's container
//! answers the path the group checks (and so which verdict its registration earns), the body
//! that revision bakes into the document it serves, and the terminal `Deployment$rolloutState`
//! its rollout is therefore owed. Every clock-owed move is POLLED for until it holds, never
//! slept for, and each deadline is generous: a row asserts that the move HAPPENS, not how fast
//! this host runs.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::default_network_alb_service::{gatewayed_vpc, security_group};
use crate::ecs_wire::{count, create_cluster, ec2_form, list, ok, AWSVPC_START};
use crate::load_balancer_target_groups::{all_texts, elb_call, first_text, health_texts};

/// The cluster every service below runs in, and the container every revision declares.
const CLUSTER: &str = "lbverdict";
const CONTAINER: &str = "app";

/// An image whose own server serves a directory of its filesystem, so what a client and what a
/// check are answered is what the container's own program wrote there.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";

/// The directory that server serves.
const DOCUMENT_ROOT: &str = "/usr/share/nginx/html";

/// The port that server listens on, which is the `containerPort` each revision declares, the
/// port each binding names and each target group's own.
const PORT: i64 = 80;

/// The path the group's health check asks for, and the path a client asks for. Only the first
/// decides the verdict, which is what lets one revision serve a client and fail its checks.
const HEALTH_CHECK_PATH: &str = "/health";
const ROOT_PATH: &str = "/";

/// The network these services run in: the VPC and the two subnets the load balancer and the
/// tasks are placed in.
const VPC_CIDR: &str = "10.76.0.0/16";
const SUBNET_CIDRS: [&str; 2] = ["10.76.1.0/24", "10.76.2.0/24"];

/// The thresholds every target group below is created with: a verdict takes a threshold of
/// consecutive checks, so this suite asks for the fewest checks a threshold may ask for ("the
/// range is 2-10") in each direction. The CADENCE is left unasked-for, so those checks are
/// spaced by the span this emulator gives a transition of its own rather than by the minutes the
/// documented default would take.
const THRESHOLD: &str = "2";

/// The two ends of `Deployment$rolloutState` ("when the service reaches a steady state, the
/// deployment transitions to a `COMPLETED` state … if the service fails to reach a steady state
/// and circuit breaker is turned on, the deployment transitions to a `FAILED` state"), and the
/// state a rollout that has reached neither is in.
const ROLLOUT_COMPLETED: &str = "COMPLETED";
const ROLLOUT_FAILED: &str = "FAILED";
const ROLLOUT_IN_PROGRESS: &str = "IN_PROGRESS";

/// The `TargetHealth$State` values this suite reads back, from `TargetHealthStateEnum`: the one
/// a registration the checks passed reaches, the one they rejected it with, and the state of a
/// registration something deregistered — which a task the scheduler must not stop never reaches.
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";
const DRAINING: &str = "draining";

/// The status a client is answered with by the target that is serving.
const SERVED_STATUS: u16 = 200;

/// How long one clock-owed move is waited for, and how often it is looked at again. Generous on
/// purpose: every wait ends on its CONDITION, and the deadline is only here so a move that never
/// happens FAILS the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// How many of the scheduler's own passes the negative control drives before it reads the
/// registration back: a stop this store owed would have been made by the first of them, since
/// the verdict it falls due at is already past, so a registration still there after these is one
/// no pass is going to stop.
const SCHEDULER_PASSES: usize = 10;

/// One revision of the chain: whether its container answers the path the group checks, the body
/// it bakes into the document it serves at the root, and the terminal `Deployment$rolloutState`
/// the rollout of it is owed.
struct Revision {
    case: &'static str,
    label: &'static str,
    body: &'static str,
    answers_checked_path: bool,
    terminal: &'static str,
}

const IN_SERVICE: Revision = Revision {
    case: "the revision whose container answers the path the group checks",
    label: "inservice",
    body: "IN-SERVICE-REVISION",
    answers_checked_path: true,
    terminal: ROLLOUT_COMPLETED,
};

const REJECTED: Revision = Revision {
    case: "the revision whose container holds nothing at the path the group checks",
    label: "rejected",
    body: "REJECTED-REVISION",
    answers_checked_path: false,
    terminal: ROLLOUT_FAILED,
};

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

/// The network every service below runs in: the VPC and subnets, the load balancer's own
/// security group and the tasks', whose inbound rule admits a connection from the load balancer
/// — so what a row asserts is the VERDICT the checks reached and never a rule that kept a check
/// from arriving.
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
        security_group(router, &vpc, "lbverdict-alb", "the load balancers own group", case).await;
    let task_group =
        security_group(router, &vpc, "lbverdict-task", "the tasks own group", case).await;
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

/// The `ip` target group whose health check asks for [`HEALTH_CHECK_PATH`], the load balancer
/// and the listener that forwards to it — a group nothing forwards to is a group whose targets
/// nothing checks — as the group's ARN and the address the load balancer PUBLISHED.
async fn front_door(
    router: &MultiServiceRouter,
    network: &Network,
    label: &str,
    case: &str,
) -> (String, String) {
    let group = first_text(
        &elb_ok(
            router,
            "CreateTargetGroup",
            &[
                ("Name", label),
                ("Protocol", "HTTP"),
                ("Port", &PORT.to_string()),
                ("TargetType", "ip"),
                ("VpcId", &network.vpc),
                ("HealthCheckProtocol", "HTTP"),
                ("HealthCheckPath", HEALTH_CHECK_PATH),
                ("Matcher.HttpCode", "200"),
                ("HealthyThresholdCount", THRESHOLD),
                ("UnhealthyThresholdCount", THRESHOLD),
            ],
            case,
        )
        .await,
        "TargetGroupArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the target group must be created"));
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
    let published = first_text(&balanced, "DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: the load balancer publishes an address"));
    elb_ok(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", &balancer),
            ("Protocol", "HTTP"),
            ("Port", &PORT.to_string()),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", &group),
        ],
        case,
    )
    .await;
    (group, published)
}

/// Register the revision one row rolls out: an `awsvpc`, Fargate-compatible revision whose one
/// container writes the document it serves at the root of the directory its server serves — and,
/// for a revision that answers the group's checks, a document at the checked path as well — and
/// then runs that image's own server in the foreground, which is what keeps the task up and what
/// answers both the client and the checks.
async fn register(router: &MultiServiceRouter, revision: &Revision) -> String {
    let checked = match revision.answers_checked_path {
        true => format!("echo ok > {DOCUMENT_ROOT}{HEALTH_CHECK_PATH} && "),
        false => String::new(),
    };
    let program = format!(
        "mkdir -p {DOCUMENT_ROOT} && echo \"{body}\" > {DOCUMENT_ROOT}/index.html && \
         {checked}nginx -g 'daemon off;'",
        body = revision.body,
    );
    let family = format!("{}family", revision.label);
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
        revision.case,
    )
    .await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the registration answers an ARN, got {registered}",
                revision.case
            )
        })
        .to_string()
}

/// Create one Fargate service of `revision` behind `group`, with the deployment circuit breaker
/// watching its rollouts and rolling back the ones it fails — and NO health-check grace period,
/// since the period a service asks for is the span its scheduler "ignores unhealthy Elastic Load
/// Balancing … health checks" for, which is not what these rows measure.
async fn create_service(
    router: &MultiServiceRouter,
    network: &Network,
    service_name: &str,
    revision: &str,
    group: &str,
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
                    // The task's own public address, which is what makes the internet gateway
                    // its subnet routes through a path to the image's registry.
                    "assignPublicIp": "ENABLED",
                }
            },
            "loadBalancers": [{
                "targetGroupArn": group,
                "containerName": CONTAINER,
                "containerPort": PORT,
            }],
            "deploymentConfiguration": {
                "deploymentCircuitBreaker": { "enable": true, "rollback": true },
            },
        }),
        case,
    )
    .await;
}

/// What `DescribeServices` reports for one service.
async fn describe(router: &MultiServiceRouter, service_name: &str, case: &str) -> Value {
    let described = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [service_name] }),
        case,
    )
    .await;
    list(&described, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the service must read back, got {described}"))
}

/// The deployment of `revision` the service reports, and `None` while it reports none.
fn deployment_of(service: &Value, revision: &str) -> Option<Value> {
    service["deployments"]
        .as_array()?
        .iter()
        .find(|deployment| deployment["taskDefinition"].as_str() == Some(revision))
        .cloned()
}

/// One answered request on the published address: the status and the body, as the wire carries
/// them.
struct Answered {
    status: u16,
    body: String,
}

/// Send one request to the address the load balancer PUBLISHED, carrying no AWS credential —
/// exactly as a client handed that address sends it.
async fn get(router: &MultiServiceRouter, published: &str, path: &str) -> Answered {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("http://{published}{path}"))
        .header("host", published)
        .body(Bytes::new())
        .expect("a well-formed data-plane request");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// Look again at the rollout of `revision` until its `rolloutState` is TERMINAL, and answer that
/// deployment — collecting, at every observation, what the published address answered, so what a
/// client saw DURING the rollout is what the row judges.
async fn settled_rollout(
    router: &MultiServiceRouter,
    case: &str,
    service_name: &str,
    revision: &str,
    published: &str,
    observed: &mut Vec<(u16, String)>,
) -> Value {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let service = describe(router, service_name, case).await;
        if let Some(deployment) = deployment_of(&service, revision) {
            let state = deployment["rolloutState"].as_str().unwrap_or_default();
            if state == ROLLOUT_COMPLETED || state == ROLLOUT_FAILED {
                return deployment;
            }
        }
        let answered = get(router, published, ROOT_PATH).await;
        observed.push((answered.status, answered.body));
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the rollout of {revision} to reach {ROLLOUT_COMPLETED} or \
             {ROLLOUT_FAILED}, the service last reported {service}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Look again at `service_name` until its PRIMARY deployment is a COMPLETED rollout of
/// `revision` running the one task it wants — the steady state a rollback puts the service back
/// into — collecting what the published address answered at every observation.
async fn settled_on(
    router: &MultiServiceRouter,
    case: &str,
    service_name: &str,
    revision: &str,
    published: &str,
    observed: &mut Vec<(u16, String)>,
) {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let service = describe(router, service_name, case).await;
        let primary = service["deployments"][0].clone();
        let settled = service["taskDefinition"].as_str() == Some(revision)
            && primary["taskDefinition"].as_str() == Some(revision)
            && primary["rolloutState"].as_str() == Some(ROLLOUT_COMPLETED)
            && count(&service, "runningCount", case) == 1;
        if settled {
            return;
        }
        let answered = get(router, published, ROOT_PATH).await;
        observed.push((answered.status, answered.body));
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the service to be put back on {revision} with a \
             {ROLLOUT_COMPLETED} rollout running the one task it wants, it last reported {service}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Every registration one group reports, as the `(Id, State)` pairs this suite judges them by —
/// the state read out of the health's OWN block, because the administrative override reported
/// beside it carries a member of that name too.
async fn health(router: &MultiServiceRouter, group: &str, case: &str) -> Vec<(String, String)> {
    let body = elb_ok(
        router,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group)],
        case,
    )
    .await;
    let states = health_texts(&body, "State");
    all_texts(&body, "Id")
        .into_iter()
        .enumerate()
        .map(|(at, id)| (id, states.get(at).cloned().unwrap_or_default()))
        .collect()
}

/// Look again at `group` until it reports exactly one registration in `state`, and answer the
/// address that registration names.
async fn reaching(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    service_name: &str,
    state: &str,
) -> String {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let reported = health(router, group, case).await;
        if reported.len() == 1 && reported[0].1 == state {
            return reported[0].0.clone();
        }
        if Instant::now() >= deadline {
            let service = describe(router, service_name, case).await;
            panic!(
                "case {case:?}: expected one registration reported {state}, got {reported:?}; the \
                 service reports {service}"
            );
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Assert every answer `observed` on the published address carried `body` — what a client in
/// front of the load balancer saw while the rollout it watched was in progress.
fn assert_served(case: &str, observed: &[(u16, String)], body: &str) {
    for (status, answered) in observed {
        assert_eq!(
            (*status, answered.contains(body)),
            (SERVED_STATUS, true),
            "case {case:?}: every answer on the published address must be the {SERVED_STATUS} of \
             the revision in service carrying {body:?}, got {status} with body {answered:?}"
        );
    }
}

/// RULE: a rollout the load balancer's checks reject reaches the terminal `FAILED`, the service
/// is rolled back to the revision that completed, and the published address answers with that
/// revision's bytes throughout.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rollout_the_load_balancers_checks_reject_is_rolled_back_and_serves_the_old_bytes() {
    let router = emulator();
    let setup = "an ALB forwarding to the ip target of one awsvpc task";
    create_cluster(&router, CLUSTER, setup).await;
    let network = network(&router, setup).await;
    let (group, published) = front_door(&router, &network, "lbverdict", setup).await;
    let service_name = "lbverdictsvc";
    let first = register(&router, &IN_SERVICE).await;
    let second = register(&router, &REJECTED).await;

    // The first rollout: its container answers the checked path, so the group returns a healthy
    // status for the registration and the rollout reaches its steady state.
    let mut observed: Vec<(u16, String)> = Vec::new();
    create_service(
        &router,
        &network,
        service_name,
        &first,
        &group,
        IN_SERVICE.case,
    )
    .await;
    let settled = settled_rollout(
        &router,
        IN_SERVICE.case,
        service_name,
        &first,
        &published,
        &mut observed,
    )
    .await;
    assert_eq!(
        settled["rolloutState"].as_str(),
        Some(IN_SERVICE.terminal),
        "case {:?}: expected the rollout to reach {}, got {settled}",
        IN_SERVICE.case,
        IN_SERVICE.terminal
    );
    reaching(&router, IN_SERVICE.case, &group, service_name, HEALTHY).await;
    let answered = get(&router, &published, ROOT_PATH).await;
    assert_eq!(
        (answered.status, answered.body.contains(IN_SERVICE.body)),
        (SERVED_STATUS, true),
        "case {:?}: expected the serving revision's own document, got {} with body {:?}",
        IN_SERVICE.case,
        answered.status,
        answered.body
    );

    // The rollout the checks REJECT: the revision's container serves a document of its own at
    // the root but holds nothing at the path the group checks, so the group returns no healthy
    // status for the task it places — which is a task the rollout cannot settle on.
    let mut during: Vec<(u16, String)> = Vec::new();
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": service_name,
            "taskDefinition": second,
        }),
        REJECTED.case,
    )
    .await;
    let rejected = settled_rollout(
        &router,
        REJECTED.case,
        service_name,
        &second,
        &published,
        &mut during,
    )
    .await;
    assert_eq!(
        rejected["rolloutState"].as_str(),
        Some(REJECTED.terminal),
        "case {:?}: expected the rollout to reach {}, got {rejected}",
        REJECTED.case,
        REJECTED.terminal
    );
    let reason = rejected["rolloutStateReason"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase();
    assert!(
        reason.contains("circuit breaker"),
        "case {:?}: expected the reason to name the circuit breaker that failed the rollout, got \
         {rejected}",
        REJECTED.case
    );

    // And where that failure leaves the service: back on the revision that completed, with the
    // one task it wants — and the client in front of the load balancer never saw the rejected
    // revision's bytes, at any observation from the start of that rollout to the end of the
    // rollback.
    settled_on(
        &router,
        REJECTED.case,
        service_name,
        &first,
        &published,
        &mut during,
    )
    .await;
    assert_served(REJECTED.case, &during, IN_SERVICE.body);
    let answered = get(&router, &published, ROOT_PATH).await;
    assert_eq!(
        (answered.status, answered.body.contains(IN_SERVICE.body)),
        (SERVED_STATUS, true),
        "case {:?}: expected the revision in service to go on answering, got {} with body {:?}",
        REJECTED.case,
        answered.status,
        answered.body
    );
    assert!(
        !answered.body.contains(REJECTED.body),
        "case {:?}: the rejected revision must never answer the client, got {:?}",
        REJECTED.case,
        answered.body
    );
}

/// RULE: the constraint that stop is made under — a service whose ONLY task the group found
/// unhealthy keeps that task and its registration, and its rollout reaches no steady state.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_only_task_a_group_found_unhealthy_is_kept_because_the_floor_needs_it() {
    let router = emulator();
    let case = "a service whose only task answers nothing at the path its group checks";
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case).await;
    let (group, _published) = front_door(&router, &network, "lbfloor", case).await;
    let service_name = "lbfloorsvc";
    let revision = register(&router, &REJECTED).await;
    create_service(&router, &network, service_name, &revision, &group, case).await;

    // The verdict the group reaches about the one registration the service owes.
    let address = reaching(&router, case, &group, service_name, UNHEALTHY).await;

    // Stopping that task would leave the service with none of the tasks `minimumHealthyPercent`
    // makes it keep running, so the scheduler stops nothing: the passes a read drives leave the
    // registration and the task exactly where they are.
    for _ in 0..SCHEDULER_PASSES {
        describe(&router, service_name, case).await;
    }
    let reported = health(&router, &group, case).await;
    assert_eq!(
        reported,
        vec![(address.clone(), UNHEALTHY.to_string())],
        "case {case:?}: the group must go on holding the one registration, reported {UNHEALTHY} \
         and never {DRAINING}, got {reported:?}"
    );
    let service = describe(&router, service_name, case).await;
    assert_eq!(
        count(&service, "runningCount", case),
        1,
        "case {case:?}: the service must keep the task it placed running, got {service}"
    );
    assert_eq!(
        service["deployments"][0]["rolloutState"].as_str(),
        Some(ROLLOUT_IN_PROGRESS),
        "case {case:?}: a rollout the group returned no healthy status for has reached no steady \
         state, got {service}"
    );
}
