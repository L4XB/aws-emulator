// SPDX-License-Identifier: CC0-1.0

//! What a TASK RECORD reports about the compute it was allocated, the DNS name of the
//! interface it was given, and how often its `version` counter moves — driven end to end
//! over the shared wire harness in [`crate::ecs_wire`], the same front door a client uses,
//! so nothing reaches into the state struct.
//!
//! Three rules, each asserted over a table that spans its class rather than over one
//! request:
//!
//! 1. Every task Amazon ECS reports carries a `taskComputeId`, the id of the compute
//!    allocation it runs on (recorded behaviour; the published model snapshot declares no
//!    such member, so it is declared in this crate's overlay — see
//!    `smithy-model/LOCAL-ADDITIONS.md`). It is the task's OWN allocation: the same id on
//!    the answer of the call that placed the task and on every later read of it, a different
//!    one for every other task, and never the task's own id.
//! 2. `Attachment$details` "for elastic network interfaces ... includes the network
//!    interface ID, the MAC address, the subnet ID, and the private IPv4 address"
//!    (`smithy_query(query="doc", shape="Attachment", member="details")`), and beside the
//!    address Amazon ECS reports the NAME that address resolves by — so an `awsvpc` task's
//!    attachment carries a `privateDnsName` entry, between the MAC address and the address,
//!    holding the private DNS hostname Amazon EC2 gives that address.
//! 3. `Task$version` is "the version counter for the task. Every time a task experiences a
//!    change that starts a CloudWatch event, the version counter is incremented"
//!    (`smithy_query(query="doc", shape="Task", member="version")`) — and the change that
//!    starts such an event is a change to the status pair the task reports itself by, so the
//!    counter advances once per status the task passes through and not once per field some
//!    writer touched in between. A client compares it against the version in its event
//!    stream, so a counter that ran ahead would make it conclude it had missed events.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, cluster_with_capacity, count, list, ok, poll_until,
    register_instance, service, string, SIGNED_REGION,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "taskcompute";

/// The EC2 instance the `StartTask` rows place on, registered as a container instance of the
/// cluster beside the one the shared capacity helper registers — so a directed placement has
/// a host of its own to name.
const SECOND_INSTANCE_ID: &str = "i-0a1b2c3d4e5f60718";

/// The image the containers start from; irrelevant to all three rules, so one value.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The one container of every revision below.
const CONTAINER: &str = "web";

/// A container definition whose program OUTLIVES the rows: a standalone task is stopped once
/// an essential container of it has exited, so a container that goes on waiting is what keeps
/// the tasks of this suite `RUNNING` while the assertions are made — rather than any
/// assumption about how fast the host runs.
fn waiting_container() -> Value {
    json!({
        "name": CONTAINER,
        "image": IMAGE,
        "memory": 128,
        "command": ["sleep", "infinity"],
    })
}

/// Register one revision of `family` in `network_mode`, with the waiting container above.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    network_mode: &str,
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": network_mode,
            "containerDefinitions": [waiting_container()],
        }),
        case,
    )
    .await;
}

/// The `networkConfiguration` an `awsvpc` placement carries: the harness's own, whose subnet
/// the account's Amazon VPC records hold.
fn network_configuration() -> Value {
    awsvpc_network_configuration()
}

/// One task as `DescribeTasks` reports it — the stored record, not the answer of the call
/// that placed it.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one task back, got {body}"))
}

/// Poll one task until it is RUNNING — the condition the clock owes it — and answer the
/// record it reached.
async fn running(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    poll_until(
        case,
        "the clock to start the task",
        || describe(router, task_arn, case),
        |task| task["lastStatus"] == json!("RUNNING"),
    )
    .await
}

/// Which path placed the tasks of a row.
#[derive(Debug, Clone, Copy)]
enum Launch {
    /// `RunTask`, placing `count` tasks.
    Run(i64),
    /// `StartTask`, placing one task on the container instance it names.
    Start,
}

/// One row of the compute-id table: how the tasks were placed and in which network mode,
/// since the allocation belongs to the task however it was placed.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    family: &'static str,
    network_mode: &'static str,
    launch: Launch,
}

/// The rows: both launch paths, both network modes, and a launch placing SEVERAL tasks —
/// which is what makes "a different id for every other task" a claim about tasks of one call
/// as well as about tasks of different calls.
const ROWS: [Row; 4] = [
    Row {
        case: "RunTask placing one bridge task",
        family: "computebridge",
        network_mode: "bridge",
        launch: Launch::Run(1),
    },
    Row {
        case: "RunTask placing three bridge tasks",
        family: "computebridgethree",
        network_mode: "bridge",
        launch: Launch::Run(3),
    },
    Row {
        case: "RunTask placing one awsvpc task",
        family: "computeawsvpc",
        network_mode: "awsvpc",
        launch: Launch::Run(1),
    },
    Row {
        case: "StartTask placing one bridge task",
        family: "computestart",
        network_mode: "bridge",
        launch: Launch::Start,
    },
];

/// Place the tasks of one row and answer, for each of them, the `(taskArn, taskComputeId)`
/// the placing call itself reported. `host` is the container instance a `StartTask` row
/// directs its placement at (`StartTask$containerInstances`: "the container instances where
/// you would like to place your task").
async fn place(router: &MultiServiceRouter, row: &Row, host: &str) -> Vec<(String, String)> {
    let case = row.case;
    let mut request = json!({ "cluster": CLUSTER, "taskDefinition": row.family });
    if row.network_mode == "awsvpc" {
        request["networkConfiguration"] = network_configuration();
    }
    let body = match row.launch {
        Launch::Run(count) => {
            request["count"] = json!(count);
            ok(router, "RunTask", request, case).await
        }
        Launch::Start => {
            request["containerInstances"] = json!([host]);
            ok(router, "StartTask", request, case).await
        }
    };
    let tasks = list(&body, "tasks", case);
    let wanted = match row.launch {
        Launch::Run(count) => count as usize,
        Launch::Start => 1,
    };
    assert_eq!(
        tasks.len(),
        wanted,
        "case {case:?}: expected {wanted} task(s) placed, got {body}"
    );
    tasks
        .iter()
        .map(|task| {
            (
                string(task, "taskArn", case),
                string(task, "taskComputeId", case),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_task_reports_the_id_of_its_own_compute_allocation() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "fixture").await;
    let host = register_instance(&router, CLUSTER, SECOND_INSTANCE_ID, "fixture").await;
    for row in ROWS {
        register(&router, row.family, row.network_mode, row.case).await;
    }

    // Every row's tasks are placed into ONE store, so "no two tasks share an id" is asserted
    // across every task the account holds rather than within one launch.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in ROWS {
        let case = row.case;
        for (task_arn, placed_id) in place(&router, &row, &host).await {
            let task_id = task_arn
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_string();
            assert!(
                !placed_id.is_empty(),
                "case {case:?}: expected a taskComputeId on the placed task {task_arn}"
            );
            assert_ne!(
                placed_id, task_id,
                "case {case:?}: the compute allocation is not the task, got {placed_id:?} for \
                 {task_arn}"
            );
            assert!(
                seen.insert(placed_id.clone()),
                "case {case:?}: expected an id no other task carries, got {placed_id:?} among \
                 {seen:?}"
            );

            // A READ reports what was stored: the launch's own answer and every later read of
            // the task agree, and reading twice changes nothing.
            for which in ["the first read", "a second read"] {
                let read = describe(&router, &task_arn, case).await;
                assert_eq!(
                    string(&read, "taskComputeId", case),
                    placed_id,
                    "case {case:?}: {which} of {task_arn} must report the id the placement \
                     reported, got {read}"
                );
            }

            // And the call that STOPS the task reports the same allocation, so a client that
            // keyed the task to it can still resolve it at the end of the task's life.
            running(&router, &task_arn, case).await;
            let stopped = ok(
                &router,
                "StopTask",
                json!({ "cluster": CLUSTER, "task": task_arn.clone() }),
                case,
            )
            .await;
            assert_eq!(
                string(&stopped["task"], "taskComputeId", case),
                placed_id,
                "case {case:?}: the stop of {task_arn} must report its allocation, got {stopped}"
            );
        }
    }
}

/// The `Attachment$details` keys an elastic network interface reports, in the order Amazon
/// ECS reports them: the subnet the launch supplied, then the interface's identity, the name
/// its address resolves by and the address itself.
const INTERFACE_DETAILS: [&str; 5] = [
    "subnetId",
    "networkInterfaceId",
    "macAddress",
    "privateDnsName",
    "privateIPv4Address",
];

/// One detail of an attachment, by name.
fn detail(attachment: &Value, name: &str) -> Option<String> {
    attachment["details"]
        .as_array()?
        .iter()
        .find(|entry| entry["name"].as_str() == Some(name))
        .and_then(|entry| entry["value"].as_str().map(str::to_string))
}

/// The private DNS hostname Amazon EC2 gives `address`: the `ip-name` form — `ip-` and the
/// address with its dots turned into hyphens — under the Region's private DNS domain, which
/// outside `us-east-1` is `<region>.compute.internal` (Amazon EC2 User Guide, "Amazon EC2
/// instance hostname types").
fn expected_private_dns_name(address: &str) -> String {
    format!("ip-{}.{SIGNED_REGION}.compute.internal", address.replace('.', "-"))
}

#[tokio::test]
async fn an_awsvpc_attachment_reports_the_dns_name_of_the_address_it_holds() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "fixture").await;
    let host = register_instance(&router, CLUSTER, SECOND_INSTANCE_ID, "fixture").await;

    // The rows differ along the path that placed the task and along how many tasks the launch
    // placed, since each task is allocated an interface of its own and each reports the name
    // of the address IT holds.
    let rows: [(&str, &str, Launch); 3] = [
        ("RunTask placing one task", "dnsone", Launch::Run(1)),
        ("RunTask placing two tasks", "dnstwo", Launch::Run(2)),
        ("StartTask placing one task", "dnsstart", Launch::Start),
    ];
    for (case, family, launch) in rows {
        let row = Row {
            case,
            family,
            network_mode: "awsvpc",
            launch,
        };
        register(&router, family, "awsvpc", case).await;
        for (task_arn, _) in place(&router, &row, &host).await {
            // The interface's own details are reported once the interface is IN PLACE, which
            // the task reaching RUNNING means has already happened.
            let task = running(&router, &task_arn, case).await;
            let attachments = list(&task, "attachments", case);
            assert_eq!(
                attachments.len(),
                1,
                "case {case:?}: expected the one interface an awsvpc task is allocated, got \
                 {task}"
            );
            let attachment = &attachments[0];

            // Every detail is there, in the order Amazon ECS reports them: a client that
            // reads `details` by position finds each where the service puts it.
            let reported: Vec<String> = list(attachment, "details", case)
                .iter()
                .filter_map(|entry| entry["name"].as_str().map(str::to_string))
                .collect();
            assert_eq!(
                reported,
                INTERFACE_DETAILS.map(str::to_string).to_vec(),
                "case {case:?}: expected the interface's details in order, got {attachment}"
            );

            // And the NAME is the one Amazon EC2 resolves the address the attachment reports
            // by, so a client that dials the task by DNS reaches the address it was given.
            let address = detail(attachment, "privateIPv4Address").unwrap_or_else(|| {
                panic!("case {case:?}: expected the interface's address, got {attachment}")
            });
            let dns_name = detail(attachment, "privateDnsName").unwrap_or_else(|| {
                panic!("case {case:?}: expected the interface's DNS name, got {attachment}")
            });
            assert_eq!(
                dns_name,
                expected_private_dns_name(&address),
                "case {case:?}: expected the private DNS name of {address}, got {dns_name:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_task_version_counter_advances_once_per_status_the_task_passes_through() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "fixture").await;

    // The rows differ along the LIFECYCLE a placement takes, which is what the counter counts:
    // a task allocated its own elastic network interface is PROVISIONING while Amazon ECS
    // creates and attaches that interface and only then PENDING and RUNNING, while a task that
    // shares its host's networking is placed PENDING and then runs. So the version a running
    // task reports is the number of statuses it has been in.
    let rows: [(&str, &str, &str, i64); 2] = [
        ("a task that shares its host's networking", "versionbridge", "bridge", 2),
        ("a task allocated its own interface", "versionawsvpc", "awsvpc", 3),
    ];
    for (case, family, network_mode, statuses) in rows {
        register(&router, family, network_mode, case).await;
        let row = Row {
            case,
            family,
            network_mode,
            launch: Launch::Run(1),
        };
        let placed = place(&router, &row, "").await;
        let (task_arn, _) = placed
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected the placed task"));

        // The placement itself is the task APPEARING rather than a change to it, so the
        // counter starts at one.
        let placed_version = count(&describe(&router, &task_arn, case).await, "version", case);
        assert!(
            placed_version >= 1 && placed_version <= statuses,
            "case {case:?}: expected a version between 1 and {statuses} while the task comes \
             up, got {placed_version}"
        );

        let task = running(&router, &task_arn, case).await;
        let version = count(&task, "version", case);
        assert_eq!(
            version, statuses,
            "case {case:?}: expected one increment per status the task passed through, got \
             {task}"
        );

        // A READ is no change: the counter a client compares against its event stream does
        // not move because somebody looked.
        for which in ["a second read", "a third read"] {
            let read = describe(&router, &task_arn, case).await;
            assert_eq!(
                count(&read, "version", case),
                version,
                "case {case:?}: {which} must leave the counter alone, got {read}"
            );
        }

        // The STOP is one change — the task is no longer wanted running and reports the first
        // status of a stop — so the counter advances by exactly one, and the `STOPPED` the
        // clock still owes the task advances it by exactly one more.
        let stopped = ok(
            &router,
            "StopTask",
            json!({ "cluster": CLUSTER, "task": task_arn.clone() }),
            case,
        )
        .await;
        assert_eq!(
            count(&stopped["task"], "version", case),
            version + 1,
            "case {case:?}: expected the stop to advance the counter once, got {stopped}"
        );
        let settled = poll_until(
            case,
            "the clock to finish stopping the task",
            || describe(&router, &task_arn, case),
            |task| task["lastStatus"] == json!("STOPPED"),
        )
        .await;
        assert_eq!(
            count(&settled, "version", case),
            version + 2,
            "case {case:?}: expected the owed STOPPED to advance the counter once more, got \
             {settled}"
        );
    }
}
