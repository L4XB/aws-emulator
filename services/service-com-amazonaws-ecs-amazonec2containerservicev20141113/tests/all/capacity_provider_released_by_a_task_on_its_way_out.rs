// SPDX-License-Identifier: CC0-1.0

//! The capacity provider a task on its way OUT no longer holds: which of a cluster's tasks
//! keep its association, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`].
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > `PutClusterCapacityProviders` replaces a cluster's association — "any existing capacity
//! > providers that are associated with a cluster that are omitted from a
//! > PutClusterCapacityProviders API call will be disassociated with the cluster" — and "you
//! > can only disassociate an existing capacity provider from a cluster if it's not being
//! > used by any existing tasks". A task is one of those only while the caller still WANTS it
//! > running: a task whose `desiredStatus` is `RUNNING` — whether it is already on the
//! > capacity the provider stood up or still parked waiting for that capacity — holds the
//! > association, and the call is refused with `ResourceInUseException` while the cluster
//! > reports the association unchanged. A task the caller has asked to STOP is on its way out:
//! > it is excluded from everything else that counts a cluster's tasks (`Service$runningCount`,
//! > `ListTasks`' default filter) and it does not hold the CLUSTER open either
//! > (`DeleteCluster`'s `ClusterContainsTasksException` — "You can't delete a cluster that has
//! > active tasks"), so it cannot hold the cluster's association open for longer than the
//! > cluster itself, and the drop is served.
//!
//! The rows differ along what the rule generalises over: the task's `desiredStatus`, how far
//! its own stop has got (asked for and still `DEACTIVATING`, or finished at `STOPPED`), and
//! whether the provider had placed it at all or still owes it the capacity.
//!
//! Nothing here reaches into the state struct: the association is read back through
//! `DescribeClusters` and the task through `DescribeTasks`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_auto_scaling_group, create_cluster, list, ok, poll_until, refusal, register_capacity,
    service, string,
};
use crate::task_lifecycle::container;

/// The task-definition family every row runs: one container on the cluster's own capacity.
const FAMILY: &str = "outboundtaskfamily";

/// The image the one container starts from; irrelevant to this rule, so one value.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The sentence a drop of a provider a workload still depends on is refused with — entirely
/// fixed text for this error class.
const IN_USE_MESSAGE: &str =
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::CAPACITY_PROVIDER_IN_USE_MESSAGE;

/// What a row does to the task it ran before it asks for the drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// Nothing: the caller still wants the task running.
    No,
    /// `StopTask`, and the drop is asked for straight away — while the task is still
    /// `DEACTIVATING`, which is where a cleanup that stops its task and tears its estate down
    /// in one go asks from.
    Asked,
    /// `StopTask`, waited out until the task reports `STOPPED`.
    Finished,
}

/// One row: the cluster and provider it builds, whether the cluster holds capacity for the
/// task to be placed on, what the row does to the task, and whether the drop is refused.
struct Row {
    case: &'static str,
    cluster: &'static str,
    provider: &'static str,
    /// Whether a container instance is registered into the cluster, so the run is PLACED. A
    /// row without one leaves the task parked on the managed-scaling provider's capacity,
    /// which the provider still owes it.
    capacity: bool,
    stop: Stop,
    refused: bool,
}

const ROWS: [Row; 4] = [
    Row {
        case: "a task the caller still wants running on the provider's capacity",
        cluster: "outboundwanted",
        provider: "outboundproviderwanted",
        capacity: true,
        stop: Stop::No,
        refused: true,
    },
    Row {
        case: "a task still parked for the capacity the provider owes it",
        cluster: "outboundparked",
        provider: "outboundproviderparked",
        capacity: false,
        stop: Stop::No,
        refused: true,
    },
    Row {
        case: "a task the caller has asked to stop, still deactivating",
        cluster: "outboundasked",
        provider: "outboundproviderasked",
        capacity: true,
        stop: Stop::Asked,
        refused: false,
    },
    Row {
        case: "a task that has finished stopping",
        cluster: "outboundstopped",
        provider: "outboundproviderstopped",
        capacity: true,
        stop: Stop::Finished,
        refused: false,
    },
];

/// Create one capacity provider over an Auto Scaling group the ACCOUNT holds — the group
/// first, through Auto Scaling's own API, since a provider over a group the account does not
/// hold is refused. Managed scaling is turned ON, which is what lets a run through the
/// provider PARK while Amazon ECS acquires the capacity instead of being refused outright.
async fn create_provider(router: &MultiServiceRouter, name: &str, case: &str) {
    let group = format!("asg-{name}");
    create_auto_scaling_group(router, &group, case).await;
    ok(
        router,
        "CreateCapacityProvider",
        json!({
            "name": name,
            "autoScalingGroupProvider": {
                "autoScalingGroupArn": group,
                "managedScaling": { "status": "ENABLED", "targetCapacity": 100 },
            },
        }),
        case,
    )
    .await;
}

/// The providers `cluster` is associated with, as `DescribeClusters` reports them.
async fn held_providers(router: &MultiServiceRouter, cluster: &str, case: &str) -> Vec<String> {
    let described = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster] }),
        case,
    )
    .await;
    list(&described, "clusters", case)
        .first()
        .map(|cluster| list(cluster, "capacityProviders", case))
        .unwrap_or_default()
        .iter()
        .map(|provider| provider.as_str().unwrap_or_default().to_string())
        .collect()
}

/// Wait until the attachments update the association started has completed: "Cluster
/// attachments must be in UPDATE_COMPLETE or UPDATE_FAILED state before they can be updated",
/// so a row that associates and then drops waits for the CONDITION rather than for a span.
async fn attachments_settled(router: &MultiServiceRouter, cluster: &str, case: &str) {
    poll_until(
        case,
        "the cluster's attachments to settle",
        || async {
            ok(
                router,
                "DescribeClusters",
                json!({ "clusters": [cluster], "include": ["ATTACHMENTS"] }),
                case,
            )
            .await
        },
        |described| {
            described["clusters"][0]["attachmentsStatus"].as_str() != Some("UPDATE_IN_PROGRESS")
        },
    )
    .await;
}

/// One task of `cluster`, as `DescribeTasks` reports it.
async fn described_task(router: &MultiServiceRouter, cluster: &str, task: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": [task] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task} back, got {body}"))
}

#[tokio::test]
async fn a_capacity_provider_is_released_by_the_tasks_its_caller_has_let_go() {
    let router = service();
    let case = "setup";
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "bridge",
            "containerDefinitions": [container("web", IMAGE)],
        }),
        case,
    )
    .await;

    for row in &ROWS {
        let case = row.case;
        create_cluster(&router, row.cluster, case).await;
        create_provider(&router, row.provider, case).await;
        if row.capacity {
            register_capacity(&router, row.cluster, case).await;
        }
        ok(
            &router,
            "PutClusterCapacityProviders",
            json!({
                "cluster": row.cluster,
                "capacityProviders": [row.provider],
                "defaultCapacityProviderStrategy": [],
            }),
            case,
        )
        .await;
        attachments_settled(&router, row.cluster, case).await;

        // The one task of the row, placed through the provider's own strategy.
        let run = ok(
            &router,
            "RunTask",
            json!({
                "cluster": row.cluster,
                "taskDefinition": FAMILY,
                "count": 1,
                "capacityProviderStrategy": [{ "capacityProvider": row.provider, "weight": 1 }],
            }),
            case,
        )
        .await;
        assert!(
            list(&run, "failures", case).is_empty(),
            "case {case:?}: expected the run through the provider to report no failures, got {run}"
        );
        let task = string(
            list(&run, "tasks", case)
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: expected one task, got {run}")),
            "taskArn",
            case,
        );

        match row.stop {
            Stop::No => {}
            Stop::Asked | Stop::Finished => {
                ok(
                    &router,
                    "StopTask",
                    json!({ "cluster": row.cluster, "task": task, "reason": "the row is over" }),
                    case,
                )
                .await;
            }
        }
        if row.stop == Stop::Finished {
            poll_until(
                case,
                "the stopped task to reach STOPPED",
                || described_task(&router, row.cluster, &task, case),
                |task| task["lastStatus"].as_str() == Some("STOPPED"),
            )
            .await;
        }

        // The drop: the association the request carries omits the cluster's one provider.
        let request = json!({
            "cluster": row.cluster,
            "capacityProviders": [],
            "defaultCapacityProviderStrategy": [],
        });
        if row.refused {
            let (code, message) =
                refusal(&router, "PutClusterCapacityProviders", request, case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                ("ResourceInUseException", IN_USE_MESSAGE),
                "case {case:?}: expected the in-use refusal, got {code:?} / {message:?} with the \
                 task {:?}",
                described_task(&router, row.cluster, &task, case).await,
            );
            // A refused put leaves the association exactly as it was.
            let held = held_providers(&router, row.cluster, case).await;
            assert_eq!(
                held,
                vec![row.provider.to_string()],
                "case {case:?}: expected a refused put to change nothing, got {held:?}"
            );
        } else {
            let served = ok(&router, "PutClusterCapacityProviders", request, case).await;
            let reported = list(&served["cluster"], "capacityProviders", case);
            assert!(
                reported.is_empty(),
                "case {case:?}: expected the provider dropped, got {served} with the task {:?}",
                described_task(&router, row.cluster, &task, case).await,
            );
            let held = held_providers(&router, row.cluster, case).await;
            assert!(
                held.is_empty(),
                "case {case:?}: expected the drop to be what the cluster holds afterwards, got \
                 {held:?}"
            );
        }
    }
}
