// SPDX-License-Identifier: CC0-1.0

//! What an UPDATE that names no `availabilityZoneRebalancing` leaves a service with, whatever
//! else that update carries.
//!
//! RULE: `availabilityZoneRebalancing` is resolved from the value a REQUEST set on the
//! service —
//! as the member's own documentation says
//! (`smithy_query(query="doc", shape="Service", member="availabilityZoneRebalancing")`):
//!
//! > "For update service requests, when no value is specified for
//! > AvailabilityZoneRebalancing, Amazon ECS defaults to the existing service's
//! > AvailabilityZoneRebalancing value. If the service never had an
//! > AvailabilityZoneRebalancing value set, Amazon ECS treats this as DISABLED."
//!
//! Every service REPORTS a value: a create that named none is ANSWERED with the create's own
//! default ("when no value is specified ... Amazon ECS defaults the value to ENABLED") without
//! the service ever having had a value SET — the two sentences are about different things, the
//! first about what a create answers and the second about what an update resolves against. So an
//! update that names none defaults to the value a REQUEST set, and for a service no request ever
//! set one on the closing sentence is what it reaches: `DISABLED`, whatever else that update
//! carries and whatever the create answered. From then on that resolved value is the existing
//! service's value, so a further update naming none keeps it.
//!
//! The rows span what the rule generalises over: whether the create named a value and which of
//! the two the enum declares (`smithy_query(query="shape",
//! shape="AvailabilityZoneRebalancing")` = [ENABLED, DISABLED]), and WHICH member the update
//! carries instead of rebalancing — a count, a forced redeployment, a grace period, the
//! deployment parameters — because what the update leaves is resolved from what a request SET,
//! not from what else the update asks for. Every row's service lives in the one cluster and
//! is read back through a single `DescribeServices` naming all of them, so a value reported
//! from anything but that service's own record cannot pass.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front
//! door a client uses.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, ok, register_definition, service, string};

/// The two values `AvailabilityZoneRebalancing` declares
/// (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")`).
const ENABLED: &str = "ENABLED";
/// See [`ENABLED`].
const DISABLED: &str = "DISABLED";

/// The cluster every row's service is created on.
const CLUSTER: &str = "rebalanceneverset";

/// The family every row's service is created from.
const FAMILY: &str = "rebalanceneversetfamily";

/// One row: what the create named, what the update carries instead of rebalancing, and the
/// value the service reports before and after that update.
struct Row {
    case: &'static str,
    /// The `availabilityZoneRebalancing` the CREATE names, or `None` when it names none — the
    /// service it leaves reports the create's own default.
    created_with: Option<&'static str>,
    /// The members the UPDATE carries; it never names rebalancing.
    update_carries: fn() -> Value,
    /// What the create, and a read taken before the update, must report.
    expect_created: &'static str,
    /// What the update, and every read after it, must report: the value a REQUEST set on the
    /// service, else the value the member's doc treats a service that never had one as.
    expect_updated: &'static str,
}

/// An update that changes the count the scheduler works to.
fn desired_count() -> Value {
    json!({ "desiredCount": 0 })
}

/// An update that re-rolls the service's tasks without changing its configuration
/// (`UpdateService$forceNewDeployment`: "you can update a service's tasks to use a newer
/// Docker image with the same image/tag combination").
fn force_new_deployment() -> Value {
    json!({ "forceNewDeployment": true })
}

/// An update that changes how long the service's health checks are given before they count.
fn grace_period() -> Value {
    json!({ "healthCheckGracePeriodSeconds": 30 })
}

/// An update that changes the deployment parameters the rollout works to.
fn deployment_configuration() -> Value {
    json!({ "deploymentConfiguration": { "maximumPercent": 150, "minimumHealthyPercent": 50 } })
}

const ROWS: &[Row] = &[
    Row {
        case: "a create that named no value, scaled by the update",
        created_with: None,
        update_carries: desired_count,
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that named no value, re-rolled by the update",
        created_with: None,
        update_carries: force_new_deployment,
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that named no value, given a grace period by the update",
        created_with: None,
        update_carries: grace_period,
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that named no value, re-configured by the update",
        created_with: None,
        update_carries: deployment_configuration,
        expect_created: ENABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that SET the on position, scaled by the update",
        created_with: Some(ENABLED),
        update_carries: desired_count,
        expect_created: ENABLED,
        expect_updated: ENABLED,
    },
    Row {
        case: "a create that SET the on position, re-rolled by the update",
        created_with: Some(ENABLED),
        update_carries: force_new_deployment,
        expect_created: ENABLED,
        expect_updated: ENABLED,
    },
    Row {
        case: "a create that SET the off position, given a grace period by the update",
        created_with: Some(DISABLED),
        update_carries: grace_period,
        expect_created: DISABLED,
        expect_updated: DISABLED,
    },
    Row {
        case: "a create that SET the off position, re-configured by the update",
        created_with: Some(DISABLED),
        update_carries: deployment_configuration,
        expect_created: DISABLED,
        expect_updated: DISABLED,
    },
];

/// The name of the service one row acts on.
fn service_name(index: usize) -> String {
    format!("neverset{index}")
}

/// Read every row's service in ONE `DescribeServices`, answering the records it reports keyed
/// by service name.
async fn describe_all(router: &MultiServiceRouter, case: &str) -> Vec<(String, String)> {
    let names: Vec<String> = (0..ROWS.len()).map(service_name).collect();
    let read = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": names }),
        case,
    )
    .await;
    read["services"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeServices answered no services list"))
        .iter()
        .map(|record| {
            (
                string(record, "serviceName", case),
                string(record, "availabilityZoneRebalancing", case),
            )
        })
        .collect()
}

/// The value one read of all the services reports for one of them.
fn reported_for(records: &[(String, String)], name: &str, case: &str) -> String {
    records
        .iter()
        .find(|(reported, _)| reported == name)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("case {case:?}: no record for {name:?} in {records:?}"))
}

/// RULE: an update that names no `availabilityZoneRebalancing` defaults the member to the value
/// a REQUEST set on the service, and to `DISABLED` for a service no request ever set one on —
/// whatever else that update carries, and for every service independently.
#[tokio::test]
async fn an_update_that_names_none_resolves_against_what_a_request_set() {
    let router = service();
    let setup = "setup";
    create_cluster(&router, CLUSTER, setup).await;
    register_definition(&router, FAMILY, setup).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = service_name(index);
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": FAMILY,
            // These rows are about the stored record, so no row asks for a task.
            "desiredCount": 0,
            "launchType": "EC2",
        });
        if let Some(requested) = row.created_with {
            request["availabilityZoneRebalancing"] = json!(requested);
        }
        let created = ok(&router, "CreateService", request, case).await;
        let on_create = string(&created["service"], "availabilityZoneRebalancing", case);
        assert_eq!(
            on_create, row.expect_created,
            "case {case:?}: expected the create to report availabilityZoneRebalancing {:?}, \
             got {on_create:?} in {created}",
            row.expect_created
        );
    }

    // Before any update, each service reports what its own create left: the read of them all
    // at once tells a per-service value from one constant for every service.
    let before = describe_all(&router, "before the updates").await;
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = service_name(index);
        let reported = reported_for(&before, &name, case);
        assert_eq!(
            reported, row.expect_created,
            "case {case:?}: expected the read before the update to report {:?}, got \
             {reported:?} in {before:?}",
            row.expect_created
        );
    }

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = service_name(index);
        let mut patch = json!({ "cluster": CLUSTER, "service": name });
        let carried = (row.update_carries)();
        for (member, value) in carried
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the row's update members are an object"))
        {
            patch[member] = value.clone();
        }
        let updated = ok(&router, "UpdateService", patch, case).await;
        let on_update = string(&updated["service"], "availabilityZoneRebalancing", case);
        assert_eq!(
            on_update, row.expect_updated,
            "case {case:?}: expected the update to report availabilityZoneRebalancing {:?}, \
             got {on_update:?} in {updated}",
            row.expect_updated
        );
    }

    // What the updates left is what the records hold, each service its own.
    let after = describe_all(&router, "after the updates").await;
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = service_name(index);
        let reported = reported_for(&after, &name, case);
        assert_eq!(
            reported, row.expect_updated,
            "case {case:?}: expected the read after the update to report {:?}, got \
             {reported:?} in {after:?}",
            row.expect_updated
        );
    }

    // Once an update has resolved the value, a further update that names none keeps it: the
    // value is the service's own from then on.
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = service_name(index);
        let again = ok(
            &router,
            "UpdateService",
            json!({ "cluster": CLUSTER, "service": name, "desiredCount": 0 }),
            case,
        )
        .await;
        let repeated = string(&again["service"], "availabilityZoneRebalancing", case);
        assert_eq!(
            repeated, row.expect_updated,
            "case {case:?}: expected a repeated update to keep {:?}, got {repeated:?} in \
             {again}",
            row.expect_updated
        );
    }
}
