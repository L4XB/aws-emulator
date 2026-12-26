// SPDX-License-Identifier: CC0-1.0

//! What a load-balanced Amazon ECS service's `runningCount` WAITS for, driven end to end over
//! the ECS, Amazon EC2 and Elastic Load Balancing v2 front doors on one shared engine.
//!
//! The rule under test, over the whole class rather than one target group:
//!
//! > Registering a task with the Elastic Load Balancing v2 target group its placement binds is
//! > task-level work Amazon ECS finishes after the task's containers are up and BEFORE the
//! > task is running — the ECS task lifecycle reports that work as `ACTIVATING`, "after a task
//! > has reached the RUNNING state, any container-level and task-level work is being
//! > performed" — so such a task is `RUNNING`, and counts toward `Service$runningCount` ("the
//! > number of tasks in the cluster that are in the RUNNING state"), once that work is DONE:
//! > once the group HOLDS the target it registered. What the load balancer then finds about
//! > that target is a separate fact and gates nothing — a task is counted while its
//! > registration is still being checked and while its checks are failing.
//!
//! `CreateServiceRequest$healthCheckGracePeriodSeconds` is what settles the second half: it is
//! "the period of time, in seconds, that the Amazon ECS service scheduler ignores unhealthy
//! Elastic Load Balancing, VPC Lattice, and container health checks after a task has first
//! started", and "if your service has more running tasks than desired, unhealthy tasks in the
//! grace period might be stopped to reach the desired count" — a task that has STARTED, and is
//! therefore counted, while the load balancer reports its target anything but healthy. So the
//! consequence a client depends on is the ORDER, not a verdict: by the time a service reports
//! the count it asked for, every one of its tasks is already a target of each group it binds,
//! whatever state that target is reported in. `TargetHealth$State`'s own documentation is the
//! last half — "if the target state is `healthy`, a reason code is not provided" — so a healthy
//! registration carries neither a `Reason` nor a `Description`.
//!
//! WHERE that order is read is this suite's own choice, and it is made so that nothing here is
//! decided by how fast this host runs. Every state a registration passes through while its
//! health is being determined is TRANSIENT, and the step a scheduler moves a task out of
//! `ACTIVATING` in is one of this emulator's own transient spans too — so reading the state at
//! the very instant the count is reached would pit two spans of that same size against each
//! other and let whenever this process next got scheduled decide the reading. The order is
//! therefore read where NOTHING is checking the registrations at all: a target group no load
//! balancer forwards to has nothing checking its targets, which `TargetHealth$State` reports as
//! `unused` under the reason "the target group is not used by any load balancer" ([`UNUSED`]).
//! Amazon ECS refuses a `loadBalancers` binding whose group has no load balancer forwarding to
//! it, so each row wires a listener to its group, creates its service, and then takes that
//! forwarding away again with `DeleteListener` — "deletes the specified listener" — before it
//! waits for the count. Being out of use is a FACT of the group for as long as nothing forwards
//! to it rather than a span of time, so what the reading at the instant the count is reached
//! states is the rule: the service reported the whole count it asked for while no check of any
//! of its tasks' registrations had been made, or could be.
//!
//! The verdict is then waited for as a condition too. The client asks for the cadence it wants
//! those checks made at through `ModifyTargetGroup` — "modifies the health checks used when
//! evaluating the health state of the targets in the specified target group", a write in force
//! from the moment it is made — and puts the group back in use with a listener, which is where
//! health checking on its registrations BEGINS. Every reading taken on the way to the verdict
//! then asserts both halves of the rule at once: a registration is reported either in the
//! `initial` the model words as the load balancer "still sending the target the minimum number
//! of health checks required to determine its health status" ([`INITIAL`]) or in the verdict its
//! own checks reached, and every task of the service reports `RUNNING` at every one of those
//! readings — while its registration is still being checked, and while its checks are failing.
//!
//! Sources: the `TargetHealthStateEnum` values and `TargetHealth$Reason`
//! (`smithy_query(query="shape",shape="TargetHealthStateEnum",
//! model_path="services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`,
//! `smithy_query(query="doc",shape="TargetHealth",member="Reason")`), the documented range of
//! `HealthCheckIntervalSeconds` ("the range is 5-300") and of `HealthCheckThresholdCount`
//! ("the range is 2-10"), `smithy_query(query="doc",shape="CreateServiceRequest",
//! member="healthCheckGracePeriodSeconds")`, and `LoadBalancer$targetGroupArn` for what an
//! `awsvpc` task is registered as.
//!
//! The rows differ along what the rule generalises over: how many tasks the service places
//! (so no row passes on one task being the only one there is), the CADENCE and thresholds the
//! group's checks run at — the longest cadence the member admits, two shorter ones, and a
//! group no caller asked a cadence of at all — the cadence the client then shortens those
//! checks to, and the VERDICT those checks eventually reach, the last row pointing its check at
//! a port nothing listens on so that the verdict is `unhealthy`: the task is running before the
//! load balancer has spoken, and stays running whichever way it speaks.
//!
//! Nothing reaches into a state struct: every value asserted is read back through
//! `DescribeServices`, `ListTasks`, `DescribeTasks` and `DescribeTargetHealth`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::default_network_alb_service::{gatewayed_vpc, security_group};
use crate::ecs_wire::{count, create_cluster, ec2_form, list, ok, string, AWSVPC_START};
use crate::load_balancer_target_groups::{elb_call, first_text, member_blocks, target_health_of};

/// The image every row's container runs, and the port it listens on.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";
const CONTAINER: &str = "web";
const CONTAINER_PORT: i64 = 80;

/// The `TargetHealthStateEnum` value of a registration the load balancer has NOT determined
/// the health of, spelled out here rather than imported so a wrong constant in the
/// implementation cannot make a test pass.
const INITIAL: &str = "initial";

/// The `TargetHealthStateEnum` value of a registration of a target group NO load balancer
/// forwards to — the state `TargetHealth$Reason` gives `Target.NotInUse`, "the target group is
/// not used by any load balancer" — which is what nothing is checking the targets of. Spelled
/// out here for the reason [`INITIAL`] is.
const UNUSED: &str = "unused";

/// The two verdicts the rows below reach.
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";

/// The `Task$lastStatus` value this suite reads: the one a task reaches when the task-level
/// work Amazon ECS finishes for it is done.
const RUNNING: &str = "RUNNING";

/// A port the revision declares NO container listening on, so nothing in the task answers a
/// check of it.
const UNSERVED_PORT: &str = "8888";

/// `healthCheckGracePeriodSeconds` every row's service is created with — "the period of time,
/// in seconds, that the Amazon ECS service scheduler ignores unhealthy Elastic Load Balancing,
/// VPC Lattice, and container health checks after a task has first started" — carried because a
/// load-balanced service is normally created with one, at a value inside the member's own range.
///
/// GENEROUS on purpose: this is the span the scheduler ignores an unhealthy verdict in, and the
/// row whose checks reach one asserts that its task keeps running through it. A grace period of
/// the order of this suite's own readings would let how long a loaded host takes to get back to
/// the task decide whether it was still there to read.
const GRACE_PERIOD: i64 = 3_600;

/// How often a poll re-reads the surfaces it is waiting on.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// How long a row keeps polling: the whole start of an `awsvpc` task plus the run of checks
/// the shortened cadence below takes to reach a verdict, with generous margin for a loaded
/// test machine. The deadline is only here so a failure is a failure rather than a hang.
const POLL_BUDGET: Duration = AWSVPC_START.saturating_add(Duration::from_secs(90));

/// The longest cadence `HealthCheckIntervalSeconds` may be written at — "the approximate
/// amount of time, in seconds, between health checks of an individual target … the range is
/// 5-300" — and the two shorter ones the rows below spread over.
const LONGEST_CADENCE: &str = "300";
const TWO_MINUTE_CADENCE: &str = "120";
const ONE_MINUTE_CADENCE: &str = "60";

/// The cadences a row SHORTENS its group's checks to through `ModifyTargetGroup` once the order
/// has been read, so the verdict it goes on to wait for is a run of checks a caller can wait
/// out: the shortest the member admits ("the range is 5-300"), and the ten seconds the recorded
/// `CreateTargetGroup` configured.
const SHORTEST_CADENCE: &str = "5";
const RECORDED_CADENCE: &str = "10";

/// One row: the network it builds, the group's health-check configuration, how many tasks its
/// service places and the verdict its registrations must reach.
struct Row {
    case: &'static str,
    /// Names this row's cluster, service, target group and load balancer.
    label: &'static str,
    vpc_cidr: &'static str,
    subnet_cidrs: [&'static str; 2],
    desired: i64,
    /// `HealthCheckIntervalSeconds` as the create spells it, or `None` for a create that
    /// leaves it out.
    interval_seconds: Option<&'static str>,
    /// `(HealthyThresholdCount, UnhealthyThresholdCount)`, or `None` for a create that names
    /// neither.
    thresholds: Option<(&'static str, &'static str)>,
    /// `HealthCheckPort`, or `None` for a check left at the traffic port.
    health_check_port: Option<&'static str>,
    /// The `HealthCheckIntervalSeconds` this row's client writes onto the group through
    /// `ModifyTargetGroup` once it has read the order at the instant the count was reached —
    /// `None` for a row that leaves the group's checks as they are.
    ///
    /// A write to the health check is in force from the moment it is made, so what the row
    /// then waits for is the verdict the group's checks reach at the cadence it just wrote.
    shortened_to: Option<&'static str>,
    /// The `TargetHealth$State` every registration of the group must settle on.
    verdict: &'static str,
}

const ROWS: [Row; 4] = [
    Row {
        // The recorded thresholds, at the longest cadence the member admits: the client
        // shortens them to the ten seconds the recording configured, and the verdict is
        // reached by checks made at that recorded cadence.
        case: "the recorded thresholds at the longest cadence the member admits, one task",
        label: "lbrcslow",
        vpc_cidr: "10.42.0.0/16",
        subnet_cidrs: ["10.42.1.0/24", "10.42.2.0/24"],
        desired: 1,
        interval_seconds: Some(LONGEST_CADENCE),
        thresholds: Some(("2", "2")),
        health_check_port: None,
        shortened_to: Some(RECORDED_CADENCE),
        verdict: HEALTHY,
    },
    Row {
        // More passing checks required, a different cadence — and two tasks, so the count a
        // client waits for is reached by more than one registration. Shortened to the
        // shortest cadence the member admits.
        case: "three passing checks at a two-minute cadence, two tasks",
        label: "lbrcpair",
        vpc_cidr: "10.43.0.0/16",
        subnet_cidrs: ["10.43.1.0/24", "10.43.2.0/24"],
        desired: 2,
        interval_seconds: Some(TWO_MINUTE_CADENCE),
        thresholds: Some(("3", "2")),
        health_check_port: None,
        shortened_to: Some(SHORTEST_CADENCE),
        verdict: HEALTHY,
    },
    Row {
        // A group no caller asked a cadence or a threshold of at all, which carries the
        // documented defaults a read of it reports — and whose checks this row never shortens,
        // so the verdict it waits for is the one the group's own configuration reaches.
        case: "a group no caller asked a cadence of",
        label: "lbrcdflt",
        vpc_cidr: "10.44.0.0/16",
        subnet_cidrs: ["10.44.1.0/24", "10.44.2.0/24"],
        desired: 1,
        interval_seconds: None,
        thresholds: None,
        health_check_port: None,
        shortened_to: None,
        verdict: HEALTHY,
    },
    Row {
        // The contrast row: the checks reach a verdict that is NOT an approval, and the task
        // was running before they reached it and stays running after. Its own cadence is a
        // minute, shortened to the shortest the member admits once the order has been read,
        // so the run of failures the verdict takes is one this row waits out.
        case: "a health check on a port nothing listens on, so the verdict is unhealthy",
        label: "lbrcunhl",
        vpc_cidr: "10.45.0.0/16",
        subnet_cidrs: ["10.45.1.0/24", "10.45.2.0/24"],
        desired: 1,
        interval_seconds: Some(ONE_MINUTE_CADENCE),
        thresholds: Some(("2", "2")),
        health_check_port: Some(UNSERVED_PORT),
        shortened_to: Some(SHORTEST_CADENCE),
        verdict: UNHEALTHY,
    },
];

/// A router carrying this service, Amazon EC2 and Elastic Load Balancing v2 over ONE shared
/// engine — the three stores this rule reads across, mounted the way the production router
/// mounts them.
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

/// The one security group this row's load balancer and its tasks share, with the
/// self-referencing inbound rule that lets a check from the load balancer reach the task on
/// any port it connects to: "the source is the security group associated with the load
/// balancer" (Amazon VPC User Guide, "Security groups").
async fn shared_security_group(
    router: &MultiServiceRouter,
    vpc: &str,
    label: &str,
    case: &str,
) -> String {
    let group = security_group(router, vpc, label, "the shared group of this row", case).await;
    ec2_form(
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", "0"),
            ("IpPermissions.1.ToPort", "65535"),
            ("IpPermissions.1.Groups.1.GroupId", &group),
        ],
        case,
    )
    .await;
    group
}

/// Create this row's `ip` target group and the internet-facing load balancer that will stand
/// in front of it, and answer `(the group's ARN, the load balancer's ARN)`.
///
/// NO listener yet: a target group no load balancer forwards to is checked by nothing, and
/// which listeners forward to the group is what this row moves ([`forward_to_the_group`],
/// [`stop_forwarding`]) to read the order against a group nothing is checking.
async fn target_group_and_load_balancer(
    router: &MultiServiceRouter,
    row: &Row,
    vpc: &str,
    subnets: &[String],
    group_security: &str,
) -> (String, String) {
    let case = row.case;
    let mut params: Vec<(&str, &str)> = vec![
        ("Name", row.label),
        ("Protocol", "HTTP"),
        ("Port", "80"),
        ("TargetType", "ip"),
        ("VpcId", vpc),
        ("HealthCheckProtocol", "HTTP"),
        ("HealthCheckPath", "/"),
    ];
    if let Some(interval) = row.interval_seconds {
        params.push(("HealthCheckIntervalSeconds", interval));
    }
    if let Some((healthy, unhealthy)) = row.thresholds {
        params.push(("HealthyThresholdCount", healthy));
        params.push(("UnhealthyThresholdCount", unhealthy));
    }
    if let Some(port) = row.health_check_port {
        params.push(("HealthCheckPort", port));
    }
    let group = first_text(
        &elb_ok(router, "CreateTargetGroup", &params, case).await,
        "TargetGroupArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the create answers the group's ARN"));
    let load_balancer = first_text(
        &elb_ok(
            router,
            "CreateLoadBalancer",
            &[
                ("Name", row.label),
                ("Scheme", "internet-facing"),
                ("IpAddressType", "ipv4"),
                ("Subnets.member.1", &subnets[0]),
                ("Subnets.member.2", &subnets[1]),
                ("SecurityGroups.member.1", group_security),
            ],
            case,
        )
        .await,
        "LoadBalancerArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the create answers the load balancer's ARN"));
    // The load balancer is one a client waits for before it wires a listener to it, exactly as
    // the recorded client does: the wait is for the CONDITION the state reports.
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let described = elb_ok(
            router,
            "DescribeLoadBalancers",
            &[("LoadBalancerArns.member.1", &load_balancer)],
            case,
        )
        .await;
        if first_text(&described, "Code").as_deref() == Some("active") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the load balancer to become active, got {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    (group, load_balancer)
}

/// Wire a listener of `load_balancer` that forwards to `group`, and answer its ARN.
///
/// Where health checking on the group's registrations BEGINS: only a listener can send traffic
/// to a target group, so a group one forwards to is one whose targets are checked and a group
/// nothing forwards to has nothing checking them at all.
async fn forward_to_the_group(
    router: &MultiServiceRouter,
    load_balancer: &str,
    group: &str,
    case: &str,
) -> String {
    let answered = elb_ok(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", load_balancer),
            ("Protocol", "HTTP"),
            ("Port", "80"),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", group),
        ],
        case,
    )
    .await;
    first_text(&answered, "ListenerArn")
        .unwrap_or_else(|| panic!("case {case:?}: the create answers the listener's ARN"))
}

/// Take that forwarding away again \u2014 "deletes the specified listener" \u2014 so the group it
/// forwarded to is no longer one any load balancer forwards to.
///
/// What this row reads the order against: nothing checks the registrations of such a group, for
/// as long as nothing forwards to it, so every one of them is reported [`UNUSED`] however slowly
/// this host runs.
async fn stop_forwarding(router: &MultiServiceRouter, listener: &str, case: &str) {
    elb_ok(router, "DeleteListener", &[("ListenerArn", listener)], case).await;
}

/// One registration as `DescribeTargetHealth` reports it: the target's id, the
/// `TargetHealth$State` it is in, and whether that health carries a reason or a description.
///
/// The reason and the description are read out of the health's OWN block
/// ([`target_health_of`]), because a description also carries an `AdministrativeOverride`
/// whose members are named `State`, `Reason` and `Description` too.
async fn registrations(
    router: &MultiServiceRouter,
    group: &str,
    case: &str,
) -> Vec<(String, String, bool)> {
    let (status, body) =
        elb_call(router, "DescribeTargetHealth", &[("TargetGroupArn", group)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTargetHealth must succeed, got {status} with {body}"
    );
    member_blocks(&body)
        .into_iter()
        .map(|block| {
            let health = target_health_of(block);
            (
                first_text(block, "Id").unwrap_or_default(),
                first_text(health, "State").unwrap_or_default(),
                first_text(health, "Reason").is_some()
                    || first_text(health, "Description").is_some(),
            )
        })
        .collect()
}

/// Every task of this row's service, as `(lastStatus, the address its interface holds)`.
async fn service_tasks(
    router: &MultiServiceRouter,
    row: &Row,
    case: &str,
) -> Vec<(String, String)> {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": row.label, "serviceName": row.label }),
        case,
    )
    .await;
    let arns: Vec<Value> = list(&listed, "taskArns", case);
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": row.label, "tasks": arns }),
        case,
    )
    .await;
    list(&described, "tasks", case)
        .into_iter()
        .map(|task| {
            let address = list(&task, "attachments", case)
                .into_iter()
                .flat_map(|attachment| list(&attachment, "details", case))
                .find(|detail| detail["name"] == json!("privateIPv4Address"))
                .and_then(|detail| detail["value"].as_str().map(str::to_string))
                .unwrap_or_default();
            (string(&task, "lastStatus", case), address)
        })
        .collect()
}

/// This row's service, as `DescribeServices` reports it.
async fn described_service(router: &MultiServiceRouter, row: &Row, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": row.label, "services": [row.label] }),
        case,
    )
    .await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: DescribeServices must report no failure, got {body}"
    );
    list(&body, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {body}"))
}

/// RULE: a load-balanced service's task counts toward `runningCount` once the group its
/// placement binds HOLDS the target Amazon ECS registered for it — so a client that waits for
/// the count it asked for finds every one of its tasks already registered, whether or not the
/// load balancer has reached a verdict about any of them, and the verdict those checks reach
/// follows at the group's own cadence.
///
/// The rows share nothing — each builds its own engine, network and cluster — so they run
/// CONCURRENTLY: every one of them waits out a run of health checks at the cadence it asked
/// for, and waiting them out one after another would be the sum of those runs.
#[tokio::test]
async fn a_load_balanced_task_runs_only_once_its_target_has_a_verdict() {
    let (first, second, third, fourth) = (&ROWS[0], &ROWS[1], &ROWS[2], &ROWS[3]);
    tokio::join!(
        one_row(first),
        one_row(second),
        one_row(third),
        one_row(fourth),
    );
}

/// One row of the table, end to end.
async fn one_row(row: &Row) {
    let case = row.case;
    let router = emulator();
    let (vpc, subnets) = gatewayed_vpc(&router, case, row.vpc_cidr, row.subnet_cidrs).await;
    // The route that carries traffic off the VPC is the gateway's; the row's own security
    // group is what admits the checks.
    let group_security = shared_security_group(&router, &vpc, row.label, case).await;
    let (group, load_balancer) =
        target_group_and_load_balancer(&router, row, &vpc, &subnets, &group_security).await;
    // Amazon ECS refuses a binding whose target group no load balancer forwards to, so the
    // forwarding is in place for the create below.
    let listener = forward_to_the_group(&router, &load_balancer, &group, case).await;
    create_cluster(&router, row.label, case).await;
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": row.label,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "portMappings": [{ "containerPort": CONTAINER_PORT, "protocol": "tcp" }],
            }],
        }),
        case,
    )
    .await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": row.label,
            "serviceName": row.label,
            "taskDefinition": row.label,
            "desiredCount": row.desired,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": subnets,
                    "securityGroups": [&group_security],
                    "assignPublicIp": "ENABLED",
                }
            },
            "loadBalancers": [{
                "targetGroupArn": &group,
                "containerName": CONTAINER,
                "containerPort": CONTAINER_PORT,
            }],
            "healthCheckGracePeriodSeconds": GRACE_PERIOD,
        }),
        case,
    )
    .await;
    // The binding has been made, so the client takes the forwarding away again and the count
    // below is reached against a group NOTHING is checking: not a span of time this host might
    // outrun, but a fact of the group for as long as no listener forwards to it.
    stop_forwarding(&router, &listener, case).await;

    // Converge on the count the client asked for, asserting the ORDER on every pass: a task
    // this service reports RUNNING is one the group already holds a target for.
    let deadline = Instant::now() + POLL_BUDGET;
    let (tasks, reported) = loop {
        // The COUNT is read first, and the tasks after it, so the pairing below is sound in
        // the direction it is asserted: a task's status only advances, so one that was
        // ALREADY counted as running when the count was read reads RUNNING a moment later —
        // where reading the tasks first would snapshot a task the count went on to include
        // while this pass still held it as placed but not yet running.
        let service = described_service(&router, row, case).await;
        let running = count(&service, "runningCount", case);
        // The TASKS are read before the registrations, so the pairing below is sound in that
        // direction too: a registration Amazon ECS made for a running task stays in
        // the group while that task runs, so one missing NOW was missing when the task was
        // read a moment ago.
        let tasks = service_tasks(&router, row, case).await;
        let reported = registrations(&router, &group, case).await;
        for (status, address) in &tasks {
            let state = reported
                .iter()
                .find(|(id, _, _)| id == address)
                .map(|(_, state, _)| state.as_str());
            assert!(
                !(status == RUNNING && state.is_none()),
                "case {case:?}: a task reported {RUNNING} must already be a target of the \
                 group its service binds, got the task at {address} as {status} among \
                 {reported:?}"
            );
        }

        if running == row.desired {
            // The pair above was read BEFORE the count, so it can predate the very transition
            // the count reports: a task this service now counts still reads as starting in
            // that earlier snapshot. What the assertions below are about is the state AT the
            // reached count, so the pair is read AGAIN here, in the same order — a task does
            // not leave `RUNNING` on its own and a registration Amazon ECS made for a running
            // task stays in the group while it runs, so the fresh pair is consistent in the
            // direction they assert it.
            let tasks = service_tasks(&router, row, case).await;
            let reported = registrations(&router, &group, case).await;
            break (tasks, reported);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the service to run its {} task(s), got runningCount \
             {running} with the tasks {tasks:?} and the targets {reported:?} in {service}",
            row.desired
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    // The count a client waits for has been reached, so every task of the service is already a
    // registration of the group: one per task, at the task's own address.
    assert_eq!(
        reported.len(),
        usize::try_from(row.desired).unwrap_or_default(),
        "case {case:?}: expected one registration per task of the service at the instant the \
         count was reached, got {reported:?} with the tasks {tasks:?}"
    );
    for (status, address) in &tasks {
        assert_eq!(
            status, RUNNING,
            "case {case:?}: a service reporting its whole count runs every task it placed, got \
             the task at {address} as {status} among {tasks:?}"
        );
        assert!(
            reported.iter().any(|(id, _, _)| id == address),
            "case {case:?}: expected the group to hold the running task's own address \
             {address}, got {reported:?}"
        );
    }
    // And the count did not wait for the load balancer: at the instant it was reached, no load
    // balancer forwarded to the group at all, so nothing had checked any of these registrations
    // and nothing could have. Each is reported in the state the model gives a registration of
    // such a group, under a reason of its own (`Target.NotInUse`, "the target group is not used
    // by any load balancer").
    for (address, state, carries_reason) in &reported {
        assert_eq!(
            state, UNUSED,
            "case {case:?}: a group no load balancer forwards to has nothing checking its \
             targets, so the registration of {address} is {UNUSED} where the service already \
             reports its task running, got {reported:?}"
        );
        assert!(
            *carries_reason,
            "case {case:?}: expected the {UNUSED} registration of {address} to carry the reason \
             the model gives that state, got {reported:?}"
        );
    }

    // The order has been read, so the client now asks for the checks to come at a cadence it
    // can wait out: "modifies the health checks used when evaluating the health state of the
    // targets in the specified target group", in force from the moment it is made.
    if let Some(cadence) = row.shortened_to {
        elb_ok(
            &router,
            "ModifyTargetGroup",
            &[
                ("TargetGroupArn", &group),
                ("HealthCheckIntervalSeconds", cadence),
            ],
            case,
        )
        .await;
    }
    // And puts the group back in use, which is where health checking on its registrations
    // begins: the verdict the row waits for below is the one the group's own checks reach at
    // the cadence it carries.
    forward_to_the_group(&router, &load_balancer, &group, case).await;

    // The verdict itself follows at the group's own cadence, and the tasks keep running through
    // it: every state a registration is reported in on the way is either the `initial` no check
    // has decided or the verdict this row's checks reach, and every task of the service reports
    // RUNNING at every one of those readings — while its registration is still being checked,
    // and, for the row whose checks fail, while they are failing.
    let deadline = Instant::now() + POLL_BUDGET;
    let settled = loop {
        let reported = registrations(&router, &group, case).await;
        for (address, state, _) in &reported {
            assert!(
                state == INITIAL || state == row.verdict,
                "case {case:?}: on the way to {}, the registration of {address} is reported \
                 either {INITIAL} or that verdict, got {reported:?}",
                row.verdict
            );
        }
        let running = service_tasks(&router, row, case).await;
        for (status, address) in &running {
            assert_eq!(
                status, RUNNING,
                "case {case:?}: a task is counted while its registration is still being checked \
                 and while its checks are failing, got the task at {address} as {status} among \
                 {running:?} with the targets {reported:?}"
            );
        }
        let reached = reported.len() == usize::try_from(row.desired).unwrap_or_default()
            && reported.iter().all(|(_, state, _)| state == row.verdict);
        if reached {
            break reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every registration of the group to reach {}, got \
             {reported:?}",
            row.verdict
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    for (address, state, carries_reason) in &settled {
        assert_eq!(
            state, row.verdict,
            "case {case:?}: expected the registration of {address} on {}, got {settled:?}",
            row.verdict
        );
        // "If the target state is healthy, a reason code is not provided": the verdict that
        // approves a target is the one state reported on its own.
        assert_eq!(
            *carries_reason,
            row.verdict != HEALTHY,
            "case {case:?}: a {} registration carries a reason code only when it is not \
             {HEALTHY}, got {settled:?}",
            row.verdict
        );
    }
    // And every task of the service is still REPORTED running, at one of those addresses.
    let tasks = service_tasks(&router, row, case).await;
    for (status, address) in &tasks {
        assert_eq!(
            status, RUNNING,
            "case {case:?}: expected every task of the settled service to report {RUNNING}, \
             got the task at {address} as {status} among {tasks:?}"
        );
        assert!(
            settled.iter().any(|(id, _, _)| id == address),
            "case {case:?}: expected the group to hold the running task's own address \
             {address}, got {settled:?}"
        );
    }
}
