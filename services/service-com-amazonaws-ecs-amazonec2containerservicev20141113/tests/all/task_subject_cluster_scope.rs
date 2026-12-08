// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a call that is issued TO A TASK answers when the cluster scoping it has
//! been deleted — driven end to end over the shared wire harness in [`crate::ecs_wire`], the
//! same front door a client uses, so nothing reaches into the state struct.
//!
//! The rule under test, asserted over a table rather than over one request:
//!
//! > A cluster record this account still HOLDS is a reference that RESOLVES. `Cluster$status`
//! > `INACTIVE` is "The cluster has been deleted. Clusters with an INACTIVE status may remain
//! > discoverable in your account for a period of time", so the tombstone a delete leaves is
//! > still a record — which is why a read of what that cluster held answers about the records
//! > there are left (`crate::cluster_tombstone`). A call whose own SUBJECT is a task the
//! > request references — the stop issued "to the containers running in the task", the
//! > session opened on a container "of the task the container is part of" — therefore goes on
//! > to resolve that subject and reports THAT: the task it cannot find. Only a `cluster`
//! > reference that resolves to NO record at all scopes nothing, and that is the condition
//! > `ClusterNotFoundException` reports.
//!
//! The error TYPE is what a client branches on: a caller cleaning up tasks after a cluster
//! delete takes the cluster-missing branch (recreate, or abort) where AWS reported the benign
//! task-not-found condition.
//!
//! The rows span the operation (both task-subject calls), the cluster's own state (active,
//! deleted-and-tombstoned, never created), the form the cluster is named in (short name and
//! full ARN) and the form the task is named in (bare id and full ARN) — and the last test
//! pins the OTHER half of the rule: a call that works IN the cluster still reports the
//! tombstone, so the rule is about which resource the call is about.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, ok, refusal, register_definition, service, string, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster that is created, used and then DELETED, so the rows run against its
/// tombstone.
const DELETED_CLUSTER: &str = "tombstonedtasks";

/// A cluster that stays ACTIVE, so the rows show the same answer for a live cluster that
/// holds no such task.
const LIVE_CLUSTER: &str = "livetasks";

/// A cluster name nothing ever created, which resolves to no record at all.
const ABSENT_CLUSTER: &str = "nevercreatedcluster";

/// The family the live rows place a task of.
const FAMILY: &str = "tombstonefamily";

/// A task id of the form a placement mints (32 lowercase hexadecimal digits) that no
/// placement here minted, so every row names a task the store holds none of.
const UNHELD_TASK_ID: &str = "fedcba9876543210fedcba9876543210";

/// `InvalidParameterException$message` for a `StopTask` whose `task` resolves to no task.
const STOP_TASK_NOT_FOUND: &str = "The referenced task was not found";

/// The same condition as `ExecuteCommand` words it for its own subject.
const EXECUTE_TASK_NOT_FOUND: &str =
    "The specified task was not found. Specify a valid task ID and try again.";

/// `ClusterNotFoundException$message` for a `cluster` reference that resolves to no record.
const CLUSTER_NOT_FOUND: &str = "Cluster not found.";

/// The refusal a call that RUNS WORK in the cluster earns for a record this account still
/// holds as a tombstone: the cluster is there, it is the deleted one, and so there is no
/// cluster to run that work in (`crate::workload_cluster_resolution` owns that rule).
const CLUSTER_INACTIVE: &str = "The referenced cluster was inactive.";

/// The error codes the conditions carry.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const CLUSTER_NOT_FOUND_CODE: &str = "ClusterNotFoundException";

/// The ARN of a cluster of this account and Region, for a row that names the cluster in the
/// other documented form ("the short name or full Amazon Resource Name (ARN) of the
/// cluster").
fn cluster_arn(name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{name}")
}

/// The ARN a task of `cluster` carries, which is the other form its reference member takes
/// ("the task ID or full Amazon Resource Name (ARN) of the task"). A task ARN carries the
/// cluster that holds it, so the ARN is built for the very cluster the row names.
fn task_arn(cluster: &str, task_id: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:task/{cluster}/{task_id}")
}

/// The `status` `DescribeClusters` reports for `reference`, or `None` when it answers a
/// `MISSING` failure instead of a cluster — the observable state the rule reads.
async fn described_status(
    router: &MultiServiceRouter,
    reference: &str,
    case: &str,
) -> Option<String> {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [reference] }),
        case,
    )
    .await;
    list(&body, "clusters", case)
        .first()
        .map(|cluster| string(cluster, "status", case))
}

/// A router holding the live cluster, the deleted cluster's tombstone and one revision.
async fn fixture() -> MultiServiceRouter {
    let router = service();
    cluster_with_capacity(&router, LIVE_CLUSTER, "fixture").await;
    cluster_with_capacity(&router, DELETED_CLUSTER, "fixture").await;
    register_definition(&router, FAMILY, "fixture").await;
    ok(
        &router,
        "DeleteCluster",
        json!({ "cluster": DELETED_CLUSTER }),
        "fixture",
    )
    .await;
    assert_eq!(
        described_status(&router, DELETED_CLUSTER, "fixture")
            .await
            .as_deref(),
        Some("INACTIVE"),
        "the deleted cluster must still describe as the tombstone this rule is about"
    );
    assert_eq!(
        described_status(&router, ABSENT_CLUSTER, "fixture").await,
        None,
        "the absent cluster must resolve to no record at all"
    );
    router
}

/// One task-subject call: the operation, the sentence it words a task it cannot find with,
/// and the request it builds around the two references.
struct Subject {
    operation: &'static str,
    not_found: &'static str,
    request: fn(&str, &str) -> Value,
}

/// Both calls whose subject is a task the request references.
const SUBJECTS: [Subject; 2] = [
    Subject {
        operation: "StopTask",
        not_found: STOP_TASK_NOT_FOUND,
        request: |cluster, task| json!({ "cluster": cluster, "task": task }),
    },
    Subject {
        operation: "ExecuteCommand",
        not_found: EXECUTE_TASK_NOT_FOUND,
        request: |cluster, task| {
            json!({
                "cluster": cluster,
                "task": task,
                "command": "ls",
                "interactive": true,
            })
        },
    },
];

#[tokio::test]
async fn a_task_call_on_a_tombstoned_cluster_reports_the_task_it_cannot_find() {
    let router = fixture().await;

    for subject in SUBJECTS {
        // The cluster states: a live cluster holding no such task, the tombstone a delete
        // left, and a name nothing ever created. The first two earn the call's own
        // task-not-found sentence; only the third is a cluster the call could not resolve.
        let states: [(&str, &str, &str, &str); 3] = [
            (
                "a live cluster holding no such task",
                LIVE_CLUSTER,
                INVALID_PARAMETER,
                subject.not_found,
            ),
            (
                "the tombstone a delete left",
                DELETED_CLUSTER,
                INVALID_PARAMETER,
                subject.not_found,
            ),
            (
                "a cluster this account never held",
                ABSENT_CLUSTER,
                CLUSTER_NOT_FOUND_CODE,
                CLUSTER_NOT_FOUND,
            ),
        ];
        for (what, name, expected_code, expected_message) in states {
            // Both documented forms of each reference, so the answer is shown to turn on the
            // state of the two resources and not on how either was spelled. A task ARN carries
            // the cluster that holds the task, so it is built for the cluster the row names.
            for reference in [name.to_string(), cluster_arn(name)] {
                for task in [UNHELD_TASK_ID.to_string(), task_arn(name, UNHELD_TASK_ID)] {
                    let case = format!(
                        "{}, {what}, cluster {reference:?}, task {task:?}",
                        subject.operation
                    );
                    let (code, message) = refusal(
                        &router,
                        subject.operation,
                        (subject.request)(&reference, &task),
                        &case,
                    )
                    .await;
                    assert_eq!(
                        (code.as_str(), message.as_str()),
                        (expected_code, expected_message),
                        "case {case:?}: expected the refusal of the resource this call is \
                         about, got {code} with {message:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_call_that_works_in_the_cluster_still_reports_the_tombstone() {
    let router = fixture().await;

    // The other half of the rule: a call that CREATES something in the cluster, or places a
    // task into it, has the cluster itself as the thing it cannot do anything with — so it is
    // refused for the cluster, in the error a cluster it cannot run work in earns.
    let requests: [(&str, Value); 2] = [
        (
            "CreateService",
            json!({
                "cluster": DELETED_CLUSTER,
                "serviceName": "tombstoneservice",
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "launchType": "EC2",
            }),
        ),
        (
            "RunTask",
            json!({ "cluster": DELETED_CLUSTER, "taskDefinition": FAMILY, "count": 1 }),
        ),
    ];
    for (operation, request) in requests {
        let case = format!("{operation} against the tombstone");
        let (code, message) = refusal(&router, operation, request, &case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLUSTER_NOT_FOUND_CODE, CLUSTER_INACTIVE),
            "case {case:?}: expected the referenced cluster to be reported inactive, got {code} \
             with {message:?}"
        );
    }
}

#[tokio::test]
async fn the_same_stop_on_a_task_the_cluster_holds_is_served() {
    let router = fixture().await;

    // The refusals above are about a task the store holds NONE of: the same call naming a
    // task the live cluster really holds stops it, and the stop reads back through the
    // describe path.
    let case = "a task the live cluster holds";
    let placed = ok(
        &router,
        "RunTask",
        json!({ "cluster": LIVE_CLUSTER, "taskDefinition": FAMILY, "count": 1 }),
        case,
    )
    .await;
    let tasks = list(&placed, "tasks", case);
    let arn = string(
        tasks
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected one task placed, got {placed}")),
        "taskArn",
        case,
    );

    let stopped = ok(
        &router,
        "StopTask",
        json!({ "cluster": LIVE_CLUSTER, "task": arn.clone() }),
        case,
    )
    .await;
    assert_eq!(
        string(&stopped["task"], "taskArn", case),
        arn,
        "case {case:?}: expected the stop to answer the task it stopped, got {stopped}"
    );
    let read = ok(
        &router,
        "DescribeTasks",
        json!({ "cluster": LIVE_CLUSTER, "tasks": [arn.clone()] }),
        case,
    )
    .await;
    let described = list(&read, "tasks", case);
    assert_eq!(
        described.len(),
        1,
        "case {case:?}: expected the stopped task to read back, got {read}"
    );
    assert_eq!(
        string(&described[0], "desiredStatus", case),
        "STOPPED",
        "case {case:?}: expected the stop to be stored, got {read}"
    );
}
