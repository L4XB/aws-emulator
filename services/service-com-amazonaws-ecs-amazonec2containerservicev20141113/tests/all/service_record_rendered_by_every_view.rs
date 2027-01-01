// SPDX-License-Identifier: CC0-1.0

//! The ONE service record every operation that answers with a `Service` renders, and the
//! progress the deployment it is rolling out reports once that rollout has taken it over.
//!
//! RULE: Amazon ECS resolves a service's configuration when the record is WRITTEN and keeps
//! it there, so `CreateService`, `UpdateService`, `DescribeServices` and `DeleteService` all
//! render that one record instead of each defaulting a member of its own, and a write that
//! names nothing about a member leaves it as it was. Two parts of that record carry the
//! rules this suite pins:
//!
//! * `Service$availabilityZoneRebalancing`, whose own doc states both halves
//!   (`smithy_query(query="doc", shape="Service", member="availabilityZoneRebalancing")`):
//!   "For create service requests, when no value is specified for
//!   AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED. For update
//!   service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon
//!   ECS defaults to the existing service's AvailabilityZoneRebalancing value. If the service
//!   never had an AvailabilityZoneRebalancing value set, Amazon ECS treats this as DISABLED."
//!   So the value the create resolves is what the create and the reads before the update
//!   report, and an update that names none defaults to "the existing service's
//!   AvailabilityZoneRebalancing value" — the value a REQUEST set, and `DISABLED` for a service
//!   no request ever set one on, the create's own default being what the create ANSWERS rather
//!   than a value set on the service — which is what the
//!   update's own answer, the read after it, the delete's answer and the read of the deleted
//!   service report, whatever else the update changed.
//! * the progress of the deployment the service was handed over to. `Deployment$rolloutState`
//!   (`smithy_query(query="shape", shape="Deployment")`): "When a service deployment is
//!   started, it begins in an IN_PROGRESS state. When the service reaches a steady state, the
//!   deployment transitions to a COMPLETED state", with `rolloutStateReason` "a description
//!   of the rollout state of a deployment" naming THAT deployment. A deployment that has
//!   taken the service over holds the whole of the service's desired count — `Scale` is "a
//!   floating-point percentage of the desired number of tasks", measured in `PERCENT` — and
//!   the stability the scheduler confirms for it is `STEADY_STATE`. `Deployment` declares
//!   neither `scale` nor `stabilityStatus` in the on-disk model, so those two are the
//!   service's recorded behaviour rather than a modelled member.
//!
//! The rows span what the rule generalises over: whether the create names a rebalancing value
//! and which of the two the enum declares
//! (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")` = [ENABLED, DISABLED]),
//! how many tasks the service asks for (none, and one it then gives up), and what the update
//! changes beside rebalancing (nothing, the count, the revision, the deployment parameters, a
//! forced new rollout).
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, and every clock-owed transition is waited for by POLLING the condition, so
//! nothing here depends on how fast the host runs.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, ok, poll_until, register_definition, service, string,
    with_members,
};

/// The two values `AvailabilityZoneRebalancing` declares
/// (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")`).
const ENABLED: &str = "ENABLED";
/// See [`ENABLED`].
const DISABLED: &str = "DISABLED";

/// `ScaleUnit`: the unit a deployment's share of the service is measured in.
const PERCENT: &str = "PERCENT";

/// The whole of the service's desired count, as the percentage `Scale` measures.
const WHOLE_SERVICE: f64 = 100.0;

/// `DeploymentRolloutState`: where a rollout that reached the service's steady state is.
const COMPLETED: &str = "COMPLETED";

/// The stability the scheduler confirms for a deployment holding the tasks it was asked for.
const STEADY_STATE: &str = "STEADY_STATE";

/// The cluster every row's service is created on.
const CLUSTER: &str = "onerecordcluster";

/// The family every row's service is created from.
const FAMILY: &str = "onerecordfamily";

/// A second family, so a row's update can move the service onto another revision.
const OTHER_FAMILY: &str = "onerecordother";

/// One row: what the create asks for, what the update changes, and the one rebalancing value
/// every view of that service has to report.
struct Row {
    case: &'static str,
    /// The `availabilityZoneRebalancing` the CREATE names, or `None` when it names none.
    created_with: Option<&'static str>,
    /// The count the create asks the scheduler for.
    desired_count: i64,
    /// What the update changes — it never names a rebalancing value, so the service is left
    /// with the value a request SET on it, or with the documented never-set value.
    update: fn() -> Value,
    /// The value the create and the read before the update have to report.
    expect: &'static str,
    /// The value the update, the read after it, the delete and the tombstone read have to
    /// report.
    expect_updated: &'static str,
}

/// An update that changes nothing about the service at all.
fn nothing() -> Value {
    json!({})
}

/// An update that gives up the task the service was asking for.
fn give_up_the_task() -> Value {
    json!({ "desiredCount": 0 })
}

/// An update that moves the service onto another revision.
fn other_revision() -> Value {
    json!({ "taskDefinition": OTHER_FAMILY })
}

/// An update that changes the parameters the rollout runs to.
fn deployment_configuration() -> Value {
    json!({ "deploymentConfiguration": { "maximumPercent": 150, "minimumHealthyPercent": 50 } })
}

/// An update that starts a new rollout of the configuration the service already runs.
fn forced_rollout() -> Value {
    json!({ "forceNewDeployment": true })
}

const ROWS: &[Row] = &[
    Row {
        case: "a create that names no value, the update changing nothing",
        created_with: None,
        desired_count: 0,
        update: nothing,
        expect: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that names no value, the update forcing a new rollout",
        created_with: None,
        desired_count: 0,
        update: forced_rollout,
        expect: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that names no value, the update moving it onto another revision",
        created_with: None,
        desired_count: 0,
        update: other_revision,
        expect: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that asks for a task, given up by the update",
        created_with: None,
        desired_count: 1,
        update: give_up_the_task,
        expect: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that asks for rebalancing, the update changing the deployment",
        created_with: Some(ENABLED),
        desired_count: 0,
        update: deployment_configuration,
        expect: ENABLED,
        expect_updated: ENABLED,
    },
    Row {
        case: "a create that asks for the off position, the update forcing a new rollout",
        created_with: Some(DISABLED),
        desired_count: 0,
        update: forced_rollout,
        expect: DISABLED,
        expect_updated: DISABLED,
    },
];

/// The `availabilityZoneRebalancing` one reported service record carries.
fn rebalancing(record: &Value, case: &str) -> String {
    string(record, "availabilityZoneRebalancing", case)
}

/// The service record `DescribeServices` answers with.
async fn describe(router: &MultiServiceRouter, service_name: &str, case: &str) -> Value {
    let read = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [service_name] }),
        case,
    )
    .await;
    list(&read, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one described service, got {read}"))
}

/// The service's current (`PRIMARY`) deployment, which is the first one reported.
fn primary(record: &Value, case: &str) -> Value {
    list(record, "deployments", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected a deployment, got {record}"))
}

/// `Scale$value` as the deployment REPORTS it: `Scale$value` carries a modelled default of
/// `0`, so a deployment that reports a scale whose value the wire left out holds none of the
/// service — and one that reports no scale at all reads as `None`, which no row accepts.
fn scale_value(deployment: &Value, case: &str) -> Option<f64> {
    match &deployment["scale"]["value"] {
        Value::Null => deployment["scale"]["unit"].as_str().map(|_| 0.0),
        value => Some(value.as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: expected a numeric scale.value, got {value}")
        })),
    }
}

/// RULE: the one record the create resolved is the record every later view renders — its
/// `availabilityZoneRebalancing`, and the progress of the deployment the service was handed
/// over to once the rollout the update started has reached its steady state.
#[tokio::test]
async fn every_view_of_a_service_renders_the_record_the_create_resolved() {
    let router = service();
    let setup = "setup";
    cluster_with_capacity(&router, CLUSTER, setup).await;
    register_definition(&router, FAMILY, setup).await;
    register_definition(&router, OTHER_FAMILY, setup).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let service_name = format!("onerecord{index}");
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": service_name,
            "taskDefinition": FAMILY,
            "desiredCount": row.desired_count,
            "launchType": "EC2",
        });
        if let Some(requested) = row.created_with {
            request["availabilityZoneRebalancing"] = json!(requested);
        }
        let created = ok(&router, "CreateService", request, case).await;
        let on_create = rebalancing(&created["service"], case);
        assert_eq!(
            on_create, row.expect,
            "case {case:?}: expected the create to report availabilityZoneRebalancing {:?}, got \
             {on_create:?} in {created}",
            row.expect
        );

        // The rollout the create started reaches the service's steady state on the CLOCK, so
        // the settled reading is polled for.
        assert_settled(&router, &service_name, case, "the create's rollout", row.expect).await;

        let mut patch = json!({ "cluster": CLUSTER, "service": service_name });
        with_members(&mut patch, (row.update)());
        let updated = ok(&router, "UpdateService", patch, case).await;
        let on_update = rebalancing(&updated["service"], case);
        assert_eq!(
            on_update, row.expect_updated,
            "case {case:?}: expected the update, which named no value, to report the \
             availabilityZoneRebalancing the service is left with ({:?}), got {on_update:?} in \
             {updated}",
            row.expect_updated
        );

        let settled = assert_settled(
            &router,
            &service_name,
            case,
            "the update's rollout",
            row.expect_updated,
        )
        .await;
        let settled_arn = string(&settled, "serviceArn", case);

        // The last copy of the record a client is handed renders the same one: deleting a
        // service changes none of its configuration.
        let deleted = ok(
            &router,
            "DeleteService",
            json!({ "cluster": CLUSTER, "service": service_name }),
            case,
        )
        .await;
        assert_eq!(
            (
                rebalancing(&deleted["service"], case),
                string(&deleted["service"], "serviceArn", case),
            ),
            (row.expect_updated.to_string(), settled_arn.clone()),
            "case {case:?}: expected the delete to answer with the same record the read did, \
             got {deleted}"
        );
        // "Services in the DRAINING or INACTIVE status can still be viewed with the
        // DescribeServices API operation": that view is the same record too.
        let tombstoned = describe(&router, &service_name, case).await;
        assert_eq!(
            (
                rebalancing(&tombstoned, case),
                string(&tombstoned, "serviceArn", case),
            ),
            (row.expect_updated.to_string(), settled_arn),
            "case {case:?}: expected the deleted service to still render the same record, got \
             {tombstoned}"
        );
    }
}

/// Wait for the service's current deployment to reach the steady state the rollout `what`
/// owes, and assert everything that deployment then reports about its progress, together with
/// the `availabilityZoneRebalancing` the same answer carries. Answers the settled record.
async fn assert_settled(
    router: &MultiServiceRouter,
    service_name: &str,
    case: &str,
    what: &str,
    expect_rebalancing: &str,
) -> Value {
    let settled = poll_until(
        case,
        &format!("{what} to reach the service's steady state"),
        || describe(router, service_name, case),
        |record| {
            let deployment = primary(record, case);
            deployment["stabilityStatus"] == json!(STEADY_STATE)
                && deployment["rolloutState"] == json!(COMPLETED)
        },
    )
    .await;
    let deployment = primary(&settled, case);
    let id = string(&deployment, "id", case);
    assert_eq!(
        (
            scale_value(&deployment, case),
            deployment["scale"]["unit"].as_str(),
            string(&deployment, "rolloutStateReason", case),
            rebalancing(&settled, case),
        ),
        (
            Some(WHOLE_SERVICE),
            Some(PERCENT),
            // The reason names the deployment it is about: the fixed text with that
            // deployment's own id.
            format!("ECS deployment {id} completed."),
            expect_rebalancing.to_string(),
        ),
        "case {case:?}: expected {what} to hold the whole service and say so, got {settled}"
    );
    settled
}
