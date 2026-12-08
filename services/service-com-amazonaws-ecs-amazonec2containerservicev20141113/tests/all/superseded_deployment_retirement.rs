// SPDX-License-Identifier: CC0-1.0

//! When a deployment a newer rollout SUPERSEDED stops being one of the service's — and with
//! it the service revision that deployment rolled out.
//!
//! The rule under test:
//!
//! > `Service$deployments` is "the current state of deployments for the service" and
//! > `Service$currentServiceRevisions` "the list of the service revisions".
//! > `Deployment$status` says which deployments that state holds: `PRIMARY` is "the most
//! > recent deployment of a service", `ACTIVE` "a service deployment that still has running
//! > tasks, but are in the process of being replaced with a new `PRIMARY` deployment", and
//! > `INACTIVE` "a deployment that has been completely replaced". So a deployment a newer
//! > rollout supersedes is reported while that replacement is under way and retired once it
//! > holds no task of its own — the tasks that were being replaced are gone — whatever the
//! > rollout that replaced it goes on to do.
//!
//! The retirement is the CLOCK's, not the call's, in both halves of each row below: the
//! recorded responses of the real service have the call that supersedes a deployment answer
//! with that deployment beside the rollout replacing it — a deployment holding no task
//! included, with both entries' requested task counts at zero — and the next read of the same
//! service report the new rollout alone. So every row reads the superseding response first and
//! then polls the service for the retirement, and a row whose superseded deployment held no
//! task is no exception to the first reading.
//!
//! The rows span what the rule generalises over: how many tasks the superseded deployment was
//! holding (none, one, two), what starts the rollout that replaces it (a new revision of the
//! family, or a forced new deployment of the one already deployed), and — the case the rule
//! turns on — whether that rollout can place a task AT ALL. A service in a cluster with no
//! capacity registered to it has a rollout that can never place its task, so it never puts
//! the task set the service wants in place and never reaches a terminal rollout state; the
//! deployment it superseded has still been completely replaced, and a service whose rollout
//! is stuck must not go on reporting it (and its revision) for ever.
//!
//! Nothing here reaches into the state struct: every value asserted is read back through
//! `UpdateService` and `DescribeServices`, the same front door a client uses, and every wait
//! is for the CONDITION the clock owes rather than for a span.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, count, create_cluster, list, ok, poll_until, register_definition,
    service, string,
};

/// `Deployment$status` of the service's most recent deployment.
const PRIMARY: &str = "PRIMARY";

/// `Deployment$status` of a deployment that is still being replaced.
const ACTIVE: &str = "ACTIVE";

/// `Deployment$rolloutState` of a rollout that is still under way.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// One row: the service it drives, the cluster it runs in, how many tasks its first
/// deployment holds when the next rollout starts, and what starts that rollout.
struct Row {
    case: &'static str,
    cluster: &'static str,
    service: &'static str,
    family: &'static str,
    /// `Service$desiredCount` of the service while its first rollout runs, which is also how
    /// many tasks of its own the superseded deployment holds when the next one starts.
    desired: i64,
    /// What the update asks the service to run, where it changes the count.
    updated_desired: Option<i64>,
    /// Whether the replacing rollout is started by moving the service onto a SECOND revision
    /// of its family; `false` forces a new deployment of the revision already deployed.
    onto_another_revision: bool,
    /// Whether the cluster has capacity for the rollout's tasks at all.
    placeable: bool,
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "another revision replacing a deployment that holds one task",
            cluster: "supersededplaceable",
            service: "revisiononetask",
            family: "supersededrevisionone",
            desired: 1,
            updated_desired: None,
            onto_another_revision: true,
            placeable: true,
        },
        Row {
            case: "a forced new deployment replacing a deployment that holds two tasks",
            cluster: "supersededplaceable",
            service: "forcetwotasks",
            family: "supersededforcetwo",
            desired: 2,
            updated_desired: None,
            onto_another_revision: false,
            placeable: true,
        },
        Row {
            case: "a forced new deployment replacing a deployment that holds no task",
            cluster: "supersededplaceable",
            service: "forcenotasks",
            family: "supersededforcezero",
            desired: 0,
            updated_desired: None,
            onto_another_revision: false,
            placeable: true,
        },
        Row {
            case: "a rollout that can place no task, replacing a deployment that holds none",
            cluster: "supersededunplaceable",
            service: "revisionunplaceable",
            family: "supersededunplaceable",
            desired: 0,
            updated_desired: Some(1),
            onto_another_revision: true,
            placeable: false,
        },
    ]
}

/// One service as `DescribeServices` reports it.
async fn describe(router: &MultiServiceRouter, row: &Row) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": row.cluster, "services": [row.service] }),
        row.case,
    )
    .await;
    list(&body, "services", row.case)
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the service {} back, got {body}",
                row.case, row.service
            )
        })
}

/// The ids the service reports deployments under, in the order it reports them.
fn deployment_ids(service_view: &Value, case: &str) -> Vec<String> {
    list(service_view, "deployments", case)
        .iter()
        .map(|deployment| string(deployment, "id", case))
        .collect()
}

/// The ARNs `currentServiceRevisions` reports, in the order it reports them.
fn revision_arns(service_view: &Value, case: &str) -> Vec<String> {
    list(service_view, "currentServiceRevisions", case)
        .iter()
        .map(|revision| string(revision, "arn", case))
        .collect()
}

/// The deployment of `service_view` whose id is `id`, or `None` when the service does not
/// report it.
fn deployment(service_view: &Value, id: &str, case: &str) -> Option<Value> {
    list(service_view, "deployments", case)
        .into_iter()
        .find(|deployment| string(deployment, "id", case) == id)
}

/// The service's `PRIMARY` deployment.
fn primary(service_view: &Value, case: &str) -> Value {
    list(service_view, "deployments", case)
        .into_iter()
        .find(|deployment| string(deployment, "status", case) == PRIMARY)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a PRIMARY deployment, got {service_view}")
        })
}

/// Register one revision of `row`'s family and create its service on it.
async fn create_service(router: &MultiServiceRouter, row: &Row) {
    let revision = register_definition(router, row.family, row.case).await;
    ok(
        router,
        "CreateService",
        json!({
            "cluster": row.cluster,
            "serviceName": row.service,
            "taskDefinition": revision,
            "desiredCount": row.desired,
            "launchType": "EC2",
        }),
        row.case,
    )
    .await;
}

#[tokio::test]
async fn a_completely_replaced_deployment_and_its_revision_are_retired_from_the_service() {
    let router = service();
    // One cluster with capacity registered to it, where a rollout can place its tasks, and one
    // with none, where it can place nothing at all.
    cluster_with_capacity(&router, "supersededplaceable", "the cluster with capacity").await;
    create_cluster(&router, "supersededunplaceable", "the cluster with no capacity").await;

    let rows = rows();
    for row in &rows {
        create_service(&router, row).await;
    }

    // Each row's first rollout reaches the task set it was asked for: that is the deployment
    // the next rollout supersedes, and the tasks it holds are what the rule turns on.
    let mut superseded = Vec::new();
    for row in &rows {
        let settled = poll_until(
            row.case,
            "the first rollout to complete with the task set the service wants",
            || describe(&router, row),
            |view| {
                let deployment = primary(view, row.case);
                string(&deployment, "rolloutState", row.case) == "COMPLETED"
                    && count(&deployment, "runningCount", row.case) == row.desired
            },
        )
        .await;
        let first = primary(&settled, row.case);
        let revisions = revision_arns(&settled, row.case);
        assert_eq!(
            revisions.len(),
            1,
            "case {:?}: expected the created service to report the one revision it runs, got \
             {settled}",
            row.case
        );
        superseded.push((
            string(&first, "id", row.case),
            revisions
                .into_iter()
                .next()
                .expect("the service reported one current revision"),
        ));
    }

    // And each is superseded by a rollout of its own kind. The call that starts it answers
    // with the service's deployment state at that instant — the rollout it started, and the
    // deployment it has only just taken the service off — which is the reading the recorded
    // responses of the real service have for such a call, whether or not the deployment it
    // replaced held a task.
    for (index, row) in rows.iter().enumerate() {
        let (old_id, old_revision) = &superseded[index];
        let mut request = json!({ "cluster": row.cluster, "service": row.service });
        if row.onto_another_revision {
            request["taskDefinition"] =
                json!(register_definition(&router, row.family, row.case).await);
        } else {
            request["forceNewDeployment"] = json!(true);
        }
        if let Some(desired) = row.updated_desired {
            request["desiredCount"] = json!(desired);
        }
        let body = ok(&router, "UpdateService", request, row.case).await;
        let updated = body["service"].clone();
        let started = primary(&updated, row.case);
        let new_id = string(&started, "id", row.case);
        assert_ne!(
            &new_id, old_id,
            "case {:?}: expected the update to start a deployment of its own, got {updated}",
            row.case
        );
        assert_eq!(
            deployment_ids(&updated, row.case),
            vec![new_id.clone(), old_id.clone()],
            "case {:?}: expected the rollout the update started and the deployment it is \
             replacing, got {updated}",
            row.case
        );
        let replaced = deployment(&updated, old_id, row.case).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the deployment {old_id} the update replaced, got {updated}",
                row.case
            )
        });
        assert_eq!(
            string(&replaced, "status", row.case),
            ACTIVE,
            "case {:?}: expected the deployment being replaced to be {ACTIVE}, got {replaced}",
            row.case
        );
        assert!(
            revision_arns(&updated, row.case).contains(old_revision),
            "case {:?}: expected the revision {old_revision} of the deployment being replaced, \
             got {updated}",
            row.case
        );
    }

    // Where every row ends up: the deployment the rollout replaced holds no task of its own,
    // so it "has been completely replaced" and is retired from the service's deployments —
    // and the revision it rolled out is retired from `currentServiceRevisions` with it. The
    // retirement is the clock's, so it is polled for rather than timed.
    for (index, row) in rows.iter().enumerate() {
        let (old_id, old_revision) = &superseded[index];
        let settled = poll_until(
            row.case,
            "the completely replaced deployment to be retired from the service",
            || describe(&router, row),
            |view| deployment(view, old_id, row.case).is_none(),
        )
        .await;
        assert_eq!(
            deployment_ids(&settled, row.case),
            vec![string(&primary(&settled, row.case), "id", row.case)],
            "case {:?}: expected the service to report only the rollout that replaced {old_id}, \
             got {settled}",
            row.case
        );
        assert!(
            revision_arns(&settled, row.case).len() == 1
                && (!row.onto_another_revision
                    || !revision_arns(&settled, row.case).contains(old_revision)),
            "case {:?}: expected the revision {old_revision} of the completely replaced \
             deployment to be retired with it, leaving the one its replacement targets, got \
             {settled}",
            row.case
        );
    }

    // And the row whose rollout can place NO task is the case the rule turns on: its own
    // rollout is still under way — it never placed the task the service wants, so it has
    // neither completed nor failed — and the deployment it replaced was retired all the same.
    let stuck = rows
        .iter()
        .find(|row| !row.placeable)
        .expect("one row runs where nothing can be placed");
    let view = describe(&router, stuck).await;
    let rollout = primary(&view, stuck.case);
    assert_eq!(
        (
            string(&rollout, "rolloutState", stuck.case),
            count(&rollout, "runningCount", stuck.case),
            count(&view, "desiredCount", stuck.case),
        ),
        (
            IN_PROGRESS.to_string(),
            0,
            stuck.updated_desired.unwrap_or(stuck.desired)
        ),
        "case {:?}: expected a rollout still under way with none of the tasks it wants, got \
         {view}",
        stuck.case
    );
}
