// SPDX-License-Identifier: CC0-1.0

//! The `availabilityZoneRebalancing` a service CARRIES, across every call that reports it.
//!
//! RULE: `Service$availabilityZoneRebalancing` is a per-service property reported by every
//! view of the service's record, settled by the write that resolved it. The member's
//! own doc states every half
//! (`smithy_query(query="doc", shape="Service", member="availabilityZoneRebalancing")`):
//!
//! > "For create service requests, when no value is specified for
//! > AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED. For update
//! > service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon
//! > ECS defaults to the existing service's AvailabilityZoneRebalancing value. If the
//! > service never had an AvailabilityZoneRebalancing value set, Amazon ECS treats this as
//! > DISABLED."
//!
//! So the create answers with the value it resolves — the one its request named, else the
//! default the service's own task placement earns it: a service that states where its tasks go
//! (a placement strategy or a placement constraint) is left with the rebalancing off, and one
//! that states no placement takes the documented create default. An update that names none
//! defaults to "the existing service's AvailabilityZoneRebalancing value", whatever else that
//! update changes and whatever placement IT states.
//! `CreateService`,
//! `DescribeServices`, `UpdateService`
//! and `DeleteService` all answer with the same `Service` record, so all four report the one
//! value.
//!
//! The rows span what the rule generalises over: whether the create names a value and which
//! of the two the enum declares
//! (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")` = [ENABLED,
//! DISABLED]), what else the create states about its own placement (nothing, a strategy, a
//! constraint), what the UPDATE changes beside rebalancing (a count, a revision, a placement
//! strategy, a deployment configuration, nothing at all), and whether that update names a
//! value of its own.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front
//! door a client uses, so a value not computed from the stored record cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, ok, register_definition, service, string, with_members};

/// The two values `AvailabilityZoneRebalancing` declares
/// (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")`).
const ENABLED: &str = "ENABLED";
/// See [`ENABLED`].
const DISABLED: &str = "DISABLED";

/// The cluster every row's service is created on.
const CLUSTER: &str = "rebalancecarried";

/// The family every row's service is created from.
const FAMILY: &str = "rebalancecarriedfamily";

/// The second family, so a row's update can move the service onto another revision without
/// naming anything about rebalancing.
const OTHER_FAMILY: &str = "rebalancecarriedother";

/// One row: what the create states, what the update states, and the value each has to report.
struct Row {
    case: &'static str,
    /// The `availabilityZoneRebalancing` the CREATE names, or `None` when it names none.
    created_with: Option<&'static str>,
    /// What the create states about its own placement, beside the members every row carries.
    create_also: fn() -> Value,
    /// The `availabilityZoneRebalancing` the UPDATE names, or `None` when it names none.
    updated_with: Option<&'static str>,
    /// What the update changes beside rebalancing, which the rule generalises over.
    update_also: fn() -> Value,
    /// What the create, and the read taken before the update, must report.
    expect_created: &'static str,
    /// What the update, the read after it and the delete must report: the value the service
    /// already carries, or the one this update named.
    expect_after_update: &'static str,}

/// A row that states nothing beyond the members every row carries.
fn nothing() -> Value {
    json!({})
}

/// A `placementStrategy` that packs the service's tasks onto the fullest candidate: the
/// service states where its tasks go itself.
fn binpack() -> Value {
    json!({ "placementStrategy": [{ "type": "binpack", "field": "memory" }] })
}

/// A `placementConstraint` that narrows the candidates to one instance type
/// (`PlacementConstraint$expression`: "A cluster query language expression to apply to the
/// constraint").
fn member_of() -> Value {
    json!({
        "placementConstraints": [
            { "type": "memberOf", "expression": "attribute:ecs.instance-type =~ t2.*" },
        ],
    })
}

/// An update that spreads the service's tasks over the Availability Zones: a placement the
/// service did not state at create time, which does not re-run the create's own default.
fn spread() -> Value {
    json!({
        "placementStrategy": [{ "type": "spread", "field": "attribute:ecs.availability-zone" }],
    })
}

/// An update that changes the count the scheduler works to.
fn desired_count() -> Value {
    json!({ "desiredCount": 0 })
}

/// An update that moves the service onto another revision.
fn other_revision() -> Value {
    json!({ "taskDefinition": OTHER_FAMILY })
}

/// An update that changes the deployment parameters.
fn deployment_configuration() -> Value {
    json!({ "deploymentConfiguration": { "maximumPercent": 150, "minimumHealthyPercent": 50 } })
}

const ROWS: &[Row] = &[
    Row {
        case: "a create that names neither a value nor a placement, scaled by the update",
        created_with: None,
        create_also: nothing,
        updated_with: None,
        update_also: desired_count,
        expect_created: ENABLED,
        expect_after_update: ENABLED,
    },
    Row {
        case: "a create that names no value, the update stating a placement strategy",
        created_with: None,
        create_also: nothing,
        updated_with: None,
        update_also: spread,
        expect_created: ENABLED,
        expect_after_update: ENABLED,
    },
    Row {
        case: "a create that names no value, the update changing nothing but the deployment",
        created_with: None,
        create_also: nothing,
        updated_with: None,
        update_also: deployment_configuration,
        expect_created: ENABLED,
        expect_after_update: ENABLED,
    },
    Row {
        case: "a create that states where its tasks pack, moved onto another revision",
        created_with: None,
        create_also: binpack,
        updated_with: None,
        update_also: other_revision,
        expect_created: DISABLED,
        expect_after_update: DISABLED,
    },
    Row {
        case: "a create that narrows its candidates, scaled by the update",
        created_with: None,
        create_also: member_of,
        updated_with: None,
        update_also: desired_count,
        expect_created: DISABLED,
        expect_after_update: DISABLED,
    },
    Row {
        case: "a create that asks for rebalancing while stating where its tasks pack",
        created_with: Some(ENABLED),
        create_also: binpack,
        updated_with: None,
        update_also: nothing,
        expect_created: ENABLED,
        expect_after_update: ENABLED,
    },
    Row {
        case: "a create that asks for the off position, scaled by the update",
        created_with: Some(DISABLED),
        create_also: nothing,
        updated_with: None,
        update_also: desired_count,
        expect_created: DISABLED,
        expect_after_update: DISABLED,
    },
    Row {
        case: "an update that names the off position over the create's own default",
        created_with: None,
        create_also: nothing,
        updated_with: Some(DISABLED),
        update_also: desired_count,
        expect_created: ENABLED,
        expect_after_update: DISABLED,
    },
    Row {
        case: "an update that asks for rebalancing over a create that stated a placement",
        created_with: None,
        create_also: binpack,
        updated_with: Some(ENABLED),
        update_also: nothing,
        expect_created: DISABLED,
        expect_after_update: ENABLED,
    },
];

/// The `availabilityZoneRebalancing` one reported service record carries.
fn reported(record: &Value, case: &str) -> String {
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
    read["services"][0].clone()
}

/// RULE: the `availabilityZoneRebalancing` every call that reports the service renders is the
/// one its record holds — settled by the create from the value its request named and the task
/// placement it stated, and kept by an update that names none, whatever else that update
/// changes.
#[tokio::test]
async fn every_view_of_a_service_reports_the_rebalancing_value_it_carries() {
    let router = service();
    let setup = "setup";
    create_cluster(&router, CLUSTER, setup).await;
    register_definition(&router, FAMILY, setup).await;
    register_definition(&router, OTHER_FAMILY, setup).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let service_name = format!("rebalancecarried{index}");
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": service_name,
            "taskDefinition": FAMILY,
            // These rows are about the stored record, so no row asks for a task.
            "desiredCount": 0,
            "launchType": "EC2",
        });
        with_members(&mut request, (row.create_also)());
        if let Some(requested) = row.created_with {
            request["availabilityZoneRebalancing"] = json!(requested);
        }
        let created = ok(&router, "CreateService", request, case).await;
        let on_create = reported(&created["service"], case);
        assert_eq!(
            on_create, row.expect_created,
            "case {case:?}: expected the create to report availabilityZoneRebalancing {:?}, \
             got {on_create:?} in {created}",
            row.expect_created
        );

        let before = reported(&describe(&router, &service_name, case).await, case);
        assert_eq!(
            before, row.expect_created,
            "case {case:?}: expected the read before the update to report {:?}, got {before:?}",
            row.expect_created
        );

        let mut patch = json!({ "cluster": CLUSTER, "service": service_name });
        with_members(&mut patch, (row.update_also)());
        if let Some(requested) = row.updated_with {
            patch["availabilityZoneRebalancing"] = json!(requested);
        }
        let updated = ok(&router, "UpdateService", patch, case).await;
        let on_update = reported(&updated["service"], case);
        assert_eq!(
            on_update, row.expect_after_update,
            "case {case:?}: expected the update to report availabilityZoneRebalancing {:?}, \
             got {on_update:?} in {updated}",
            row.expect_after_update
        );

        let after = reported(&describe(&router, &service_name, case).await, case);
        assert_eq!(
            after, row.expect_after_update,
            "case {case:?}: expected the read after the update to report {:?}, got {after:?}",
            row.expect_after_update
        );

        // The last copy of the record a client is given reports the same value: deleting a
        // service changes none of its configuration.
        let deleted = ok(
            &router,
            "DeleteService",
            json!({ "cluster": CLUSTER, "service": service_name }),
            case,
        )
        .await;
        let on_delete = reported(&deleted["service"], case);
        assert_eq!(
            on_delete, row.expect_after_update,
            "case {case:?}: expected the delete to report availabilityZoneRebalancing {:?}, \
             got {on_delete:?} in {deleted}",
            row.expect_after_update
        );
        // And the record a read of the deleted service answers with still carries it.
        let tombstoned = reported(&describe(&router, &service_name, case).await, case);
        assert_eq!(
            tombstoned, row.expect_after_update,
            "case {case:?}: expected the deleted service to still report {:?}, got \
             {tombstoned:?}",
            row.expect_after_update
        );
    }
}
