// SPDX-License-Identifier: CC0-1.0

//! WHICH `Attachment$details` the elastic network interface of an `awsvpc` task reports, and
//! which of them survive the interface being torn down — driven end to end over the shared
//! wire harness in [`crate::ecs_wire`], the same front door a client uses, so nothing reaches
//! into the state struct.
//!
//! The rule under test: `Attachment$details` "for elastic network interfaces ... includes the
//! network interface ID, the MAC address, the subnet ID, and the private IPv4 address"
//! (`smithy_query(query="doc", shape="Attachment", member="details")`) — those four are what
//! the attachment reports for the interface the task was allocated, and they stay on the
//! record once the task has stopped, because they are what it HELD and what a client
//! correlates it by. The private DNS hostname Amazon EC2 resolves that address by is not one
//! of them: it is a name, so the attachment reports it beside the four only while there is an
//! interface for it to resolve to, and an attachment whose interface Amazon ECS has DELETED
//! ("`PRECREATED`, `CREATED`, `ATTACHING`, `ATTACHED`, `DETACHING`, `DETACHED`, `DELETED`,
//! and `FAILED`", `Attachment$status`) reports the four without it.
//!
//! A client reaching an `awsvpc` task by address — registering it as an Elastic Load Balancing
//! `ip` target, probing it, correlating it with flow logs — reads `privateIPv4Address` off
//! that list, so the address is there whichever state the interface is in; one resolving the
//! task by DNS has a name to resolve exactly while the name resolves.
//!
//! The rows differ along what the rule generalises over: who completes the attach (Amazon ECS
//! itself, for a task on the infrastructure Amazon Web Services manages, or the container
//! agent of a container instance of this account), how many tasks one launch placed (each is
//! allocated an interface of its own), what `assignPublicIp` asked for, and what ENDED the
//! task — a caller's `StopTask` or its essential container's own program finishing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, create_cluster, list, ok, poll_until, service, string, AWSVPC_SUBNET,
    SIGNED_REGION,
};

/// The cluster the rows whose tasks run on the infrastructure Amazon Web Services manages are
/// placed in: it holds no container instance, because such a placement needs none.
const FARGATE_CLUSTER: &str = "enidetailfargate";

/// The cluster the row whose task runs on a container instance of this account is placed in:
/// that instance is what its interface's attach is reported by.
const INSTANCE_CLUSTER: &str = "enidetailinstance";

/// The container every revision below declares.
const CONTAINER: &str = "app";

/// The image they name. Nothing here turns on the image: what runs is the `command` the
/// revision states.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The program of a container that OUTLIVES the row reading its task: a standalone task is
/// stopped once an essential container of it has exited, so a program that goes on waiting is
/// what keeps the task `RUNNING` while the interface is read — rather than any assumption
/// about how fast the host runs.
const WAITS: &str = "echo up; sleep infinity";

/// The program of a container that ENDS on its own, which stops the task holding it without
/// anybody calling.
const ENDS: &str = "echo done";

/// `Attachment$type` of the interface an `awsvpc` task is allocated.
const ELASTIC_NETWORK_INTERFACE: &str = "ElasticNetworkInterface";

/// `Attachment$status` of an attachment whose resource is in place, and of one whose resource
/// Amazon ECS has torn down — two of the values the member lists.
const ATTACHED: &str = "ATTACHED";
const DELETED: &str = "DELETED";

/// The `Attachment$details` keys that belong to the interface the attachment stands for, in
/// the order Amazon ECS reports them: the subnet the launch supplied, then the interface's own
/// id, its MAC address and the address it holds. The four the member documents.
const HELD_DETAILS: [&str; 4] = [
    "subnetId",
    "networkInterfaceId",
    "macAddress",
    "privateIPv4Address",
];

/// The `Attachment$details` key the private DNS hostname of that address is reported under.
const PRIVATE_DNS_NAME: &str = "privateDnsName";

/// The keys an attachment reports while the interface it stands for is THERE: the four above
/// with the name of its address between the MAC address and the address itself.
const DETAILS_WHILE_THE_INTERFACE_IS_THERE: [&str; 5] = [
    "subnetId",
    "networkInterfaceId",
    "macAddress",
    PRIVATE_DNS_NAME,
    "privateIPv4Address",
];

/// What ended a row's task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// A caller's `StopTask`, made once the task is up.
    Caller,
    /// The essential container's own program finishing.
    EssentialExit,
}

/// One row: where the task is placed, how many of them, what addressing the launch asked for,
/// what their program does and what ends them.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    cluster: &'static str,
    family: &'static str,
    /// The launch type the placement names, which decides whose agent completes the attach.
    launch_type: &'static str,
    /// How many tasks the one launch places.
    count: i64,
    /// The `assignPublicIp` the launch states, or `None` where it leaves the member out.
    assign_public_ip: Option<&'static str>,
    program: &'static str,
    stop: Stop,
}

const ROWS: [Row; 3] = [
    Row {
        case: "a task Amazon ECS attaches the interface of, stopped by a caller",
        cluster: FARGATE_CLUSTER,
        family: "enidetailcallerstop",
        launch_type: "FARGATE",
        count: 1,
        assign_public_ip: Some("ENABLED"),
        program: WAITS,
        stop: Stop::Caller,
    },
    Row {
        case: "two tasks of one launch whose programs end on their own",
        cluster: FARGATE_CLUSTER,
        family: "enidetailtwotasks",
        launch_type: "FARGATE",
        count: 2,
        assign_public_ip: Some("DISABLED"),
        program: ENDS,
        stop: Stop::EssentialExit,
    },
    Row {
        case: "a task on a container instance of this account, whose agent reports the attach",
        cluster: INSTANCE_CLUSTER,
        family: "enidetailagentattach",
        launch_type: "EC2",
        count: 1,
        assign_public_ip: None,
        program: WAITS,
        stop: Stop::Caller,
    },
];

/// Register one `awsvpc` revision of the row's family, Fargate-sized where the row places a
/// Fargate task.
async fn register(router: &MultiServiceRouter, row: &Row) {
    let mut definition = json!({
        "family": row.family,
        "networkMode": "awsvpc",
        "containerDefinitions": [{
            "name": CONTAINER,
            "image": IMAGE,
            "memory": 128,
            "essential": true,
            "command": ["/bin/sh", "-c", row.program],
        }],
    });
    if row.launch_type == "FARGATE" {
        definition["requiresCompatibilities"] = json!(["FARGATE"]);
        // A documented Fargate task size: 256 CPU units with 512 MiB of memory.
        definition["cpu"] = json!("256");
        definition["memory"] = json!("512");
    }
    ok(router, "RegisterTaskDefinition", definition, row.case).await;
}

/// Place the row's tasks and answer their ARNs.
async fn place(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let case = row.case;
    let mut configuration = json!({
        "subnets": [AWSVPC_SUBNET],
        "securityGroups": ["sg-0123456789abcdef0"],
    });
    if let Some(assign_public_ip) = row.assign_public_ip {
        configuration["assignPublicIp"] = json!(assign_public_ip);
    }
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": row.cluster,
            "taskDefinition": row.family,
            "launchType": row.launch_type,
            "count": row.count,
            "networkConfiguration": { "awsvpcConfiguration": configuration },
        }),
        case,
    )
    .await;
    let tasks = list(&placed, "tasks", case);
    assert_eq!(
        tasks.len() as i64,
        row.count,
        "case {case:?}: expected the launch to place {} task(s), got {placed}",
        row.count
    );
    tasks
        .iter()
        .map(|task| string(task, "taskArn", case))
        .collect()
}

/// One task as `DescribeTasks` reports it — the stored record, not the answer of the call that
/// placed it.
async fn describe(router: &MultiServiceRouter, cluster: &str, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// The one `ElasticNetworkInterface` attachment of a task.
fn interface_attachment(task: &Value, case: &str) -> Value {
    let attachments = list(task, "attachments", case);
    let mut interfaces = attachments
        .into_iter()
        .filter(|attachment| attachment["type"].as_str() == Some(ELASTIC_NETWORK_INTERFACE));
    let attachment = interfaces
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: an awsvpc task is allocated one interface, got {task}"));
    assert!(
        interfaces.next().is_none(),
        "case {case:?}: an awsvpc task is allocated exactly one interface, got {task}"
    );
    attachment
}

/// The `Attachment$details` keys an attachment reports, in the order it reports them.
fn reported_keys(attachment: &Value, case: &str) -> Vec<String> {
    list(attachment, "details", case)
        .iter()
        .filter_map(|detail| detail["name"].as_str().map(str::to_string))
        .collect()
}

/// The value of the detail named `name`, where the attachment reports one.
fn detail(attachment: &Value, name: &str) -> Option<String> {
    attachment["details"]
        .as_array()?
        .iter()
        .find(|detail| detail["name"].as_str() == Some(name))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
}

/// The values of [`HELD_DETAILS`] the attachment reports, in that order.
fn held_values(attachment: &Value, case: &str) -> Vec<String> {
    HELD_DETAILS
        .iter()
        .map(|name| {
            detail(attachment, name).unwrap_or_else(|| {
                panic!("case {case:?}: expected the interface's {name}, got {attachment}")
            })
        })
        .collect()
}

/// The private DNS hostname Amazon EC2 gives `address`: the `ip-name` form — `ip-` and the
/// address with its dots turned into hyphens — under the Region's private DNS domain, which
/// outside `us-east-1` is `<region>.compute.internal` (Amazon EC2 User Guide, "Amazon EC2
/// instance hostname types").
fn expected_private_dns_name(address: &str) -> String {
    format!(
        "ip-{host}.{SIGNED_REGION}.compute.internal",
        host = address.replace('.', "-")
    )
}

#[tokio::test]
async fn an_interface_attachment_reports_the_name_of_its_address_only_while_the_interface_is_there()
{
    let router = service();
    create_cluster(&router, FARGATE_CLUSTER, "fixture").await;
    cluster_with_capacity(&router, INSTANCE_CLUSTER, "fixture").await;

    // Every row's tasks are placed FIRST and read afterwards, so the rows wait out one
    // another's clock-owed transitions rather than each one's in turn.
    let mut placed: Vec<(usize, Vec<String>)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        register(&router, row).await;
        placed.push((index, place(&router, row).await));
    }

    for (index, task_arns) in &placed {
        let row = &ROWS[*index];
        let case = row.case;
        for task_arn in task_arns {
            // While the interface is THERE, the attachment reports the name of the address it
            // holds beside the four details the member documents. A row whose program ends on
            // its own is not held at `RUNNING` for this reading: the end of its interface is
            // what it is a row for.
            let held = if row.stop == Stop::Caller {
                let task = poll_until(
                    case,
                    "the clock to start the task",
                    || describe(&router, row.cluster, task_arn, case),
                    |task| task["lastStatus"] == json!("RUNNING"),
                )
                .await;
                let attachment = interface_attachment(&task, case);
                assert_eq!(
                    attachment["status"].as_str(),
                    Some(ATTACHED),
                    "case {case:?}: a running task's interface is in place, got {attachment}"
                );
                assert_eq!(
                    reported_keys(&attachment, case),
                    DETAILS_WHILE_THE_INTERFACE_IS_THERE
                        .map(str::to_string)
                        .to_vec(),
                    "case {case:?}: expected the details of an interface that is there, got \
                     {attachment}"
                );
                let address = detail(&attachment, "privateIPv4Address").unwrap_or_else(|| {
                    panic!("case {case:?}: expected the interface's address, got {attachment}")
                });
                let name = detail(&attachment, PRIVATE_DNS_NAME).unwrap_or_else(|| {
                    panic!("case {case:?}: expected the address's hostname, got {attachment}")
                });
                assert_eq!(
                    name,
                    expected_private_dns_name(&address),
                    "case {case:?}: expected the private DNS name of {address}, got {name:?}"
                );
                assert_eq!(
                    detail(&attachment, "subnetId").as_deref(),
                    Some(AWSVPC_SUBNET),
                    "case {case:?}: expected the subnet the launch named, got {attachment}"
                );
                let held = held_values(&attachment, case);
                ok(
                    &router,
                    "StopTask",
                    json!({ "cluster": row.cluster, "task": task_arn.clone() }),
                    case,
                )
                .await;
                Some(held)
            } else {
                None
            };

            // Once the task has stopped, the interface Amazon ECS created for it is gone: the
            // attachment reports the four details that say which interface the task held and
            // which address it was reachable at, and no hostname, because there is nothing
            // left for a name to resolve to.
            let stopped = poll_until(
                case,
                "the clock to finish stopping the task",
                || describe(&router, row.cluster, task_arn, case),
                |task| task["lastStatus"] == json!("STOPPED"),
            )
            .await;
            let attachment = interface_attachment(&stopped, case);
            assert_eq!(
                attachment["status"].as_str(),
                Some(DELETED),
                "case {case:?}: a stopped task's interface is torn down, got {attachment}"
            );
            assert_eq!(
                reported_keys(&attachment, case),
                HELD_DETAILS.map(str::to_string).to_vec(),
                "case {case:?}: expected only the details of the interface the task held, got \
                 {attachment}"
            );
            assert!(
                detail(&attachment, PRIVATE_DNS_NAME).is_none(),
                "case {case:?}: a deleted interface has no hostname to report, got {attachment}"
            );
            // And the four are the SAME values the attachment reported while the interface was
            // there: the release takes the name away, not the record of what the task held.
            if let Some(held) = held {
                assert_eq!(
                    held_values(&attachment, case),
                    held,
                    "case {case:?}: expected the stopped task to keep what it held, got \
                     {attachment}"
                );
            }
        }
    }
}
