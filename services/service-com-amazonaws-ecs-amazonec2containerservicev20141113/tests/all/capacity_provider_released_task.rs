// SPDX-License-Identifier: CC0-1.0

//! The capacity provider a cluster's tasks RELEASE: what holds a provider's association open,
//! and what no longer does once the caller has asked its task to stop. Driven end to end over
//! the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > `PutClusterCapacityProviders` drops every provider a call omits — "any existing capacity
//! > providers that are associated with a cluster that are omitted from a
//! > PutClusterCapacityProviders API call will be disassociated with the cluster" — and may
//! > only do so for a provider nothing is using: "you can only disassociate an existing
//! > capacity provider from a cluster if it's not being used by any existing tasks." A task
//! > the caller has RELEASED is not one of them: once its `desiredStatus` is `STOPPED` it is
//! > on its way out, and it is already excluded from every other count of a cluster's tasks
//! > (the cluster it no longer holds open for `DeleteCluster`, `Service$runningCount`,
//! > `ListTasks`' default filter), so the drop is served. A task the caller has NOT released
//! > holds the provider, and so does a live service whose `capacityProviderStrategy` names it,
//! > however many of its tasks happen to be running.
//!
//! The rows differ along WHAT the cluster holds when the drop is asked for: nothing, a
//! standalone task still running on the provider's capacity, that same task the instant it was
//! released, a task that has finished stopping, and a service that names the provider while
//! running no task at all.
//!
//! Nothing here reaches into the state struct: the association is read back through
//! `DescribeClusters` and the task through `DescribeTasks`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    answered, create_auto_scaling_group, create_cluster, list, ok, poll_until, refusal,
    register_capacity, register_definition, service, string,
};

/// The sentence a drop of a provider a workload still depends on is refused with — entirely
/// fixed text for this error class, naming neither the provider nor the cluster.
const IN_USE_MESSAGE: &str =
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::CAPACITY_PROVIDER_IN_USE_MESSAGE;

/// What the cluster holds when the provider is dropped from its association.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holding {
    /// Nothing at all.
    Nothing,
    /// A standalone task placed through the provider, still running and not released.
    RunningTask,
    /// That same task the instant `StopTask` was accepted: its `desiredStatus` is `STOPPED`
    /// while the stop itself is still owed by the clock.
    ReleasedTask,
    /// A task whose stop has been carried out, so it reports `STOPPED`.
    StoppedTask,
    /// A live service whose `capacityProviderStrategy` names the provider while it runs no
    /// task at all.
    ServiceAtZero,
}

/// One row: what the cluster holds, whether the drop is served, and the names this row's own
/// resources take so no two rows collide.
struct Row {
    case: &'static str,
    holding: Holding,
    /// Whether `PutClusterCapacityProviders` drops the provider, or refuses.
    served: bool,
    cluster: &'static str,
    provider: &'static str,
    family: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a cluster holding nothing",
        holding: Holding::Nothing,
        served: true,
        cluster: "releasenothing",
        provider: "releasenothingcp",
        family: "releasenothingfamily",
    },
    Row {
        case: "a standalone task still running on the provider's capacity",
        holding: Holding::RunningTask,
        served: false,
        cluster: "releaserunning",
        provider: "releaserunningcp",
        family: "releaserunningfamily",
    },
    Row {
        case: "a standalone task the caller has just released",
        holding: Holding::ReleasedTask,
        served: true,
        cluster: "releasereleased",
        provider: "releasereleasedcp",
        family: "releasereleasedfamily",
    },
    Row {
        case: "a standalone task whose stop has been carried out",
        holding: Holding::StoppedTask,
        served: true,
        cluster: "releasestopped",
        provider: "releasestoppedcp",
        family: "releasestoppedfamily",
    },
    Row {
        case: "a live service naming the provider while running no task",
        holding: Holding::ServiceAtZero,
        served: false,
        cluster: "releaseservice",
        provider: "releaseservicecp",
        family: "releaseservicefamily",
    },
];

/// Create one capacity provider over an Auto Scaling group the ACCOUNT holds, with managed
/// scaling left off — the group's capacity is then the caller's own, so a placement through the
/// provider runs on the container instance this suite registers rather than waiting for Amazon
/// ECS to acquire any.
async fn create_provider(router: &MultiServiceRouter, name: &str, case: &str) {
    let group = format!("asg-{name}");
    create_auto_scaling_group(router, &group, case).await;
    ok(
        router,
        "CreateCapacityProvider",
        json!({
            "name": name,
            "autoScalingGroupProvider": { "autoScalingGroupArn": group },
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

/// Place one standalone task of `family` through `provider` and answer its ARN.
async fn run_task(
    router: &MultiServiceRouter,
    row: &Row,
    case: &str,
) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": row.cluster,
            "taskDefinition": row.family,
            "count": 1,
            "capacityProviderStrategy": [{ "capacityProvider": row.provider, "weight": 1 }],
        }),
        case,
    )
    .await;
    let placed = list(&body, "tasks", case);
    assert_eq!(
        placed.len(),
        1,
        "case {case:?}: expected one placed task, got {body}"
    );
    string(&placed[0], "taskArn", case)
}

/// RULE: a provider is dropped from a cluster's association unless something is still using it
/// — a task the caller has not released, or a live service whose strategy names it.
#[tokio::test]
async fn a_released_task_no_longer_holds_its_capacity_provider() {
    for row in ROWS {
        let router = service();
        let case = row.case;
        create_cluster(&router, row.cluster, case).await;
        register_capacity(&router, row.cluster, case).await;
        register_definition(&router, row.family, case).await;
        create_provider(&router, row.provider, case).await;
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
        // "Cluster attachments must be in UPDATE_COMPLETE or UPDATE_FAILED state before they
        // can be updated": the association above completes one span later, so the drop below is
        // weighed on its own merits and not refused for a cluster mid-update.
        poll_until(
            case,
            "the capacity-provider attachments update to land",
            || crate::ecs_wire::describe_cluster_attachments(&router, row.cluster, case),
            |reported| reported["attachmentsStatus"] == json!("UPDATE_COMPLETE"),
        )
        .await;

        match row.holding {
            Holding::Nothing => {}
            Holding::RunningTask => {
                run_task(&router, row, case).await;
            }
            Holding::ReleasedTask => {
                let task = run_task(&router, row, case).await;
                ok(
                    &router,
                    "StopTask",
                    json!({ "cluster": row.cluster, "task": task, "reason": "released" }),
                    case,
                )
                .await;
                let reported = described_task(&router, row.cluster, &task, case).await;
                assert_eq!(
                    reported["desiredStatus"],
                    json!("STOPPED"),
                    "case {case:?}: expected the released task to want STOPPED, got {reported}"
                );
            }
            Holding::StoppedTask => {
                let task = run_task(&router, row, case).await;
                ok(
                    &router,
                    "StopTask",
                    json!({ "cluster": row.cluster, "task": task, "reason": "released" }),
                    case,
                )
                .await;
                poll_until(
                    case,
                    "the released task to report STOPPED",
                    || described_task(&router, row.cluster, &task, case),
                    |reported| reported["lastStatus"] == json!("STOPPED"),
                )
                .await;
            }
            Holding::ServiceAtZero => {
                ok(
                    &router,
                    "CreateService",
                    json!({
                        "cluster": row.cluster,
                        "serviceName": row.family,
                        "taskDefinition": row.family,
                        "desiredCount": 0,
                        "capacityProviderStrategy": [
                            { "capacityProvider": row.provider, "weight": 1 },
                        ],
                    }),
                    case,
                )
                .await;
            }
        }

        let drop = json!({
            "cluster": row.cluster,
            "capacityProviders": [],
            "defaultCapacityProviderStrategy": [],
        });
        if row.served {
            let (status, body) = answered(&router, "PutClusterCapacityProviders", drop).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the drop to be served, got {status} with {body}"
            );
            let held = held_providers(&router, row.cluster, case).await;
            assert!(
                held.is_empty(),
                "case {case:?}: expected the association to be empty, got {held:?}"
            );
        } else {
            let (code, message) = refusal(&router, "PutClusterCapacityProviders", drop, case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                ("ResourceInUseException", IN_USE_MESSAGE),
                "case {case:?}: expected the in-use refusal, got {code} with {message:?}"
            );
            let held = held_providers(&router, row.cluster, case).await;
            assert_eq!(
                held,
                vec![row.provider.to_string()],
                "case {case:?}: a refused drop leaves the association where it was, got {held:?}"
            );
        }
    }
}
