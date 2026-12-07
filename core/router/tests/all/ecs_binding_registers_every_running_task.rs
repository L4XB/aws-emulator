// SPDX-License-Identifier: CC0-1.0

//! HOW MANY tasks an Amazon ECS service holds does not change what its `loadBalancers` binding
//! DOES: the group the binding names holds one target per RUNNING task of that service, and a
//! group no service's bindings name holds none of them.
//!
//! RULE: **a target group an `awsvpc` Amazon ECS service's `loadBalancers` names holds exactly
//! one registration per RUNNING task of that service — each at the private IPv4 address of the
//! elastic network interface its own placement gave it, on the `containerPort` the binding names
//! — whatever `desiredCount` the service asks for and however many subnets its placement spans;
//! a service that declares no `loadBalancers` registers none of its tasks anywhere, and a target
//! group no service's bindings name reports an empty `TargetHealthDescriptions` on every read.**
//!
//! The grounds. `CreateServiceRequest$loadBalancers`
//! (`smithy_query(query="doc", shape="CreateServiceRequest", member="loadBalancers")`) says that
//! "when a task from this service is placed … the container instance and port combination is
//! registered as a target in the target group that's specified here" — "a task from this service",
//! so the effect is per TASK and the number of tasks the service holds is not a case of its own —
//! and that a service whose tasks use the `awsvpc` network mode must choose "`ip` as the target
//! type, not `instance` … because tasks that use the `awsvpc` network mode are associated with an
//! elastic network interface, not an Amazon EC2 instance", which is what each registration names.
//! `CreateServiceRequest$desiredCount` is "the number of instantiations of the specified task
//! definition to place and keep running", and `Service$runningCount` "the number of tasks in the
//! cluster that are in the `RUNNING` state", so the tasks a group holds targets for are the ones
//! that service reports running. `TargetDescription$Port` is "the port on which the target is
//! listening" and `DescribeTargetHealth`
//! (`smithy_query(query="operation", operation="DescribeTargetHealth")`) answers
//! `TargetHealthDescriptions[].Target{Id,Port}` for the group it is asked about, so what a group
//! holds is exactly what it reports — and it is a REPORTING call, so reading a group may not
//! change what the next caller reads.
//!
//! The rows differ along what the rule generalises over: how many tasks the service keeps running
//! (one, two and three) and how many subnets of the placement those tasks are spread over (both
//! subnets of the network, and a single one), beside a service that keeps two tasks running and
//! declares no binding at all. Every row's group is read on every pass, so a registration that
//! reached only the first task of a row, or leaked from one row's service into another row's
//! group, fails the suite.
//!
//! Three crates have to agree for the rule to hold, which is why this suite lives here: Amazon EC2
//! owns the subnets the placements draw the tasks' addresses from, Amazon ECS owns the tasks,
//! those addresses and the bindings that decide where they are registered, and Elastic Load
//! Balancing v2 holds the registrations and reports them. Everything is driven through the real
//! operations over ONE shared engine, through the fixtures the suite that OWNS this topology
//! already keeps ([`crate::ecs_alb_serves_its_awsvpc_tasks_container`]), so this suite holds no
//! second copy of the network, the front door or the revision.
//!
//! Every clock-owed move — each task's start and the registration its binding owes — is POLLED
//! for until it holds, never slept for, and the deadline is generous: the suite asserts that the
//! move HAPPENS, not how fast this host runs.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The suite that OWNS this topology's fixtures invites a suite standing it up for another rule to
// call these rather than keeping a second copy of them.
use crate::ecs_alb_serves_its_awsvpc_tasks_container::{
    ecs_ok, elbv2, emulator, register_revision, reported_health, seed_network, serving_command,
    Network, CLUSTER, CONTAINER,
};
// The ONE reading of "the interface addresses the running tasks of one service hold", kept by the
// sibling suite that first needed it.
use crate::elbv2_unbound_group_stays_empty_beside_its_registered_ecs_task::task_addresses;
// The ONE reader this test crate keeps for awsQuery answers (`all/query_wire.rs`).
use crate::query_wire::{element, opt_element};

/// The revision every service below runs and the load balancer every bound group hangs off.
const FAMILY: &str = "everytaskfamily";
const LOAD_BALANCER: &str = "everytask-lb";

/// The group NO service's `loadBalancers` names, which is the control every pass is read against.
const UNBOUND_GROUP: &str = "everytask-free";
const UNBOUND_CASE: &str = "a target group no service's loadBalancers names";

/// The `containerPort` the revision declares and every binding names, which is the port each
/// registration receives traffic on.
const CONTAINER_PORT: i64 = 80;

/// The marker the container's program writes into the document its server serves, so what answers
/// a request to a registration is the task's own container.
const MARKER: &str = "EVERY-TASK-SERVED";

/// The listener port the FIRST bound group is published on; each further group takes the next one,
/// so every group of every row is reached through a listener of its own.
const FIRST_LISTENER_PORT: i64 = 80;

/// How long the convergence below is waited for, and how often it is looked at. Generous on
/// purpose: the deadline is only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(180);
const POLL: Duration = Duration::from_millis(100);

/// How many times every group is read AGAIN once every registration has settled, with nothing
/// else called in between: `DescribeTargetHealth` reports what a group holds, so no number of
/// reads may move a registration or conjure one into a group nothing binds.
const REREADS: usize = 4;

/// One row: a service, how many tasks it keeps running, how many subnets its placement spans, and
/// whether it binds a target group at all.
struct Row {
    case: &'static str,
    service: &'static str,
    group_name: &'static str,
    /// `CreateServiceRequest$desiredCount`, "the number of instantiations of the specified task
    /// definition to place and keep running".
    desired_count: usize,
    /// How many of the network's subnets `AwsVpcConfiguration$subnets` names for the placement.
    subnets: usize,
    /// Whether the create sends a `loadBalancers` member at all.
    binds: bool,
}

/// The rows, differing along the number of running tasks the one binding covers and the number of
/// subnets they are placed over.
const ROWS: &[Row] = &[
    Row {
        case: "one task, placed over both subnets of the network",
        service: "everytaskone",
        group_name: "everytask-one",
        desired_count: 1,
        subnets: 2,
        binds: true,
    },
    Row {
        case: "two tasks, placed over both subnets of the network",
        service: "everytasktwo",
        group_name: "everytask-two",
        desired_count: 2,
        subnets: 2,
        binds: true,
    },
    Row {
        case: "three tasks, all placed in a single subnet",
        service: "everytaskthree",
        group_name: "everytask-three",
        desired_count: 3,
        subnets: 1,
        binds: true,
    },
    Row {
        case: "two tasks of a service that declares no loadBalancers at all",
        service: "everytasknone",
        group_name: "everytask-none",
        desired_count: 2,
        subnets: 2,
        binds: false,
    },
];

/// Create the internet-facing Application Load Balancer every bound group below is published
/// behind, and answer its ARN.
async fn load_balancer(router: &MultiServiceRouter, network: &Network) -> String {
    let created = elbv2(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", LOAD_BALANCER),
            ("Type", "application"),
            ("Scheme", "internet-facing"),
            ("Subnets.member.1", network.subnets[0].as_str()),
            ("Subnets.member.2", network.subnets[1].as_str()),
            (
                "SecurityGroups.member.1",
                network.load_balancer_group.as_str(),
            ),
        ],
    )
    .await;
    element(&created, "LoadBalancerArn")
}

/// Create one `ip` target group of the suite's VPC, carrying the health check a client deploying
/// behind an Application Load Balancer asks for, and answer its ARN.
async fn target_group(router: &MultiServiceRouter, network: &Network, name: &str) -> String {
    let created = elbv2(
        router,
        "CreateTargetGroup",
        &[
            ("Name", name),
            ("Protocol", "HTTP"),
            ("Port", &CONTAINER_PORT.to_string()),
            ("TargetType", "ip"),
            ("VpcId", network.vpc.as_str()),
            ("HealthCheckProtocol", "HTTP"),
            ("HealthCheckPath", "/"),
        ],
    )
    .await;
    opt_element(&created, "TargetGroupArn")
        .unwrap_or_else(|| panic!("no TargetGroupArn for {name} in {created}"))
}

/// Publish `group` behind `balancer` on `listener_port`, which is what associates a load balancer
/// with it — the association Amazon ECS requires of a group a service's `loadBalancers` names.
async fn publish(router: &MultiServiceRouter, balancer: &str, group: &str, listener_port: i64) {
    elbv2(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", balancer),
            ("Protocol", "HTTP"),
            ("Port", &listener_port.to_string()),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", group),
        ],
    )
    .await;
}

/// Create one Fargate service of `revision` as `row` describes it: `desiredCount` tasks over the
/// first `subnets` subnets of the network, binding `group` when the row binds one and sending no
/// `loadBalancers` member at all when it does not.
async fn create_service(
    router: &MultiServiceRouter,
    network: &Network,
    row: &Row,
    revision: &str,
    group: &str,
) -> Value {
    // The subnets this row's placement spans: the first of the network's, as many as the row names.
    let placement: Vec<String> = network.subnets[..row.subnets].to_vec();
    let mut request = json!({
        "cluster": CLUSTER,
        "serviceName": row.service,
        "taskDefinition": revision,
        "desiredCount": row.desired_count,
        "launchType": "FARGATE",
        "networkConfiguration": {
            "awsvpcConfiguration": {
                "subnets": placement,
                "securityGroups": [network.task_group],
                "assignPublicIp": "ENABLED",
            }
        },
    });
    if row.binds {
        request["loadBalancers"] = json!([{
            "targetGroupArn": group,
            "containerName": CONTAINER,
            "containerPort": CONTAINER_PORT,
        }]);
        // "The period of time … that the Amazon ECS service scheduler ignores unhealthy Elastic
        // Load Balancing … health checks after a task has first started", as a client deploying
        // behind a load balancer declares it.
        request["healthCheckGracePeriodSeconds"] = json!(120);
    }
    ecs_ok(router, "CreateService", request).await
}

/// One service as `DescribeServices` reports it, or `Value::Null` for an answer carrying none.
async fn described(router: &MultiServiceRouter, service: &str) -> Value {
    let answered = ecs_ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [service] }),
    )
    .await;
    answered["services"][0].clone()
}

/// `Service$runningCount`, "the number of tasks in the cluster that are in the `RUNNING` state",
/// and `None` for an answer carrying none — which no condition below is satisfied by.
fn running_count(service: &Value) -> Option<usize> {
    service["runningCount"]
        .as_u64()
        .and_then(|count| usize::try_from(count).ok())
}

/// The `(Target.Id, Target.Port)` of every registration `group` reports, in ascending order — the
/// membership of the group, read through the operation that reports it.
async fn registered(router: &MultiServiceRouter, group: &str) -> BTreeSet<(String, String)> {
    reported_health(router, group)
        .await
        .into_iter()
        .map(|entry| (entry.id, entry.port))
        .collect()
}

/// What one row SETTLED at: the case it is read under, the group its service bound, and the
/// membership that group reported once the row had converged.
struct Settled {
    case: &'static str,
    group: String,
    held: BTreeSet<(String, String)>,
}

/// What a row's group must hold for `addresses`: one registration per running task, each at that
/// task's own address on the bound `containerPort`.
fn expected(addresses: &[String]) -> BTreeSet<(String, String)> {
    addresses
        .iter()
        .map(|address| (address.clone(), CONTAINER_PORT.to_string()))
        .collect()
}

/// RULE: the group a service's `loadBalancers` names holds one target per running task of that
/// service — at that task's own interface address on the bound `containerPort` — for every
/// `desiredCount` and every subnet spread the placement carries, while a service that binds
/// nothing registers no task and a group nothing binds stays empty on every read.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_running_task_of_a_bound_service_is_a_target_of_the_group_it_binds() {
    let router = emulator();
    let network = seed_network(&router).await;
    ecs_ok(&router, "CreateCluster", json!({ "clusterName": CLUSTER })).await;
    let command = serving_command(MARKER);
    let command: Vec<&str> = command.iter().map(String::as_str).collect();
    let revision = register_revision(&router, FAMILY, CONTAINER_PORT, &command).await;
    let balancer = load_balancer(&router, &network).await;

    // The group NO service binds, created before anything is placed and published behind nothing,
    // so it is unbound for the whole window the tasks come up in.
    let unbound = target_group(&router, &network, UNBOUND_GROUP).await;

    // One published group per row — including the row that binds none, whose group is created the
    // same way and left unnamed by its service, so that row's tasks have a group of their own to
    // be absent from.
    let mut groups: Vec<String> = Vec::new();
    for (listener_port, row) in (FIRST_LISTENER_PORT..).zip(ROWS) {
        let group = target_group(&router, &network, row.group_name).await;
        publish(&router, &balancer, &group, listener_port).await;
        groups.push(group);
    }

    // Each row's service, created with the count, the spread and the binding its row names.
    for (row, group) in ROWS.iter().zip(&groups) {
        let created = create_service(&router, &network, row, &revision, group).await;
        if row.binds {
            assert_eq!(
                created["service"]["loadBalancers"][0]["targetGroupArn"].as_str(),
                Some(group.as_str()),
                "case {:?}: the created service must carry the binding it was created with, got {}",
                row.case,
                created
            );
        } else {
            assert_eq!(
                created["service"]["loadBalancers"],
                json!([]),
                "case {:?}: a service created with no loadBalancers reports an empty list, got {}",
                row.case,
                created
            );
        }
    }

    // Converge: every row's service runs the number of tasks it was asked for, and the group each
    // bound row names holds exactly those tasks. The unbound group is read on EVERY pass, so a
    // registration that leaked into it at any instant of the window fails the suite.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = registered(&router, &unbound).await;
        assert!(
            reported.is_empty(),
            "case {UNBOUND_CASE:?}: expected an empty TargetHealthDescriptions list, got \
             {reported:?}"
        );
        let mut waiting: Vec<String> = Vec::new();
        for (row, group) in ROWS.iter().zip(&groups) {
            let service = described(&router, row.service).await;
            if running_count(&service) != Some(row.desired_count) {
                waiting.push(format!(
                    "case {:?}: runningCount {:?}, expected {}",
                    row.case,
                    running_count(&service),
                    row.desired_count
                ));
                continue;
            }
            let addresses = task_addresses(&router, row.service).await;
            let held = registered(&router, group).await;
            let wanted = if row.binds {
                expected(&addresses)
            } else {
                BTreeSet::new()
            };
            if addresses.len() != row.desired_count || held != wanted {
                waiting.push(format!(
                    "case {:?}: {group} holds {held:?} for the addresses {addresses:?}, expected \
                     {wanted:?}",
                    row.case
                ));
            }
        }
        if waiting.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected every service to run its desiredCount and every bound group to hold one \
             target per running task of its own service, still waiting on {waiting:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }

    // What each row's registrations ARE: the row's own tasks, each at the address its interface
    // holds, on the port the binding named — in the group the row bound, and in no other group of
    // this suite.
    let mut settled: Vec<Settled> = Vec::new();
    let mut every_registered_address: BTreeSet<String> = BTreeSet::new();
    for (row, group) in ROWS.iter().zip(&groups) {
        let addresses = task_addresses(&router, row.service).await;
        assert_eq!(
            addresses.len(),
            row.desired_count,
            "case {:?}: expected {} running task(s) carrying an interface address, got \
             {addresses:?}",
            row.case,
            row.desired_count
        );
        let distinct: BTreeSet<&String> = addresses.iter().collect();
        assert_eq!(
            distinct.len(),
            addresses.len(),
            "case {:?}: every task holds an interface of its own, got {addresses:?}",
            row.case
        );
        let held = registered(&router, group).await;
        let wanted = if row.binds {
            expected(&addresses)
        } else {
            BTreeSet::new()
        };
        assert_eq!(
            held, wanted,
            "case {:?}: {group} must hold {wanted:?}, got {held:?}",
            row.case
        );
        for (address, _) in &held {
            every_registered_address.insert(address.clone());
        }
        settled.push(Settled {
            case: row.case,
            group: group.clone(),
            held,
        });
    }
    for row in ROWS.iter().filter(|row| !row.binds) {
        for address in task_addresses(&router, row.service).await {
            assert!(
                !every_registered_address.contains(&address),
                "case {:?}: a task of a service that binds no target group is a target of none, \
                 got {address} among {every_registered_address:?}",
                row.case
            );
        }
    }

    // And reading reports: every further read answers exactly what the first one did, and the
    // group nothing binds still answers an empty list.
    for pass in 0..REREADS {
        for row in &settled {
            let reread = registered(&router, &row.group).await;
            assert_eq!(
                reread, row.held,
                "pass {pass}, case {:?}: reading a target group's health must leave what the next \
                 caller reads unchanged, got {reread:?} after {:?} for {}",
                row.case, row.held, row.group
            );
        }
        let reported = registered(&router, &unbound).await;
        assert!(
            reported.is_empty(),
            "pass {pass}, case {UNBOUND_CASE:?}: expected an empty TargetHealthDescriptions list, \
             got {reported:?}"
        );
    }
}
