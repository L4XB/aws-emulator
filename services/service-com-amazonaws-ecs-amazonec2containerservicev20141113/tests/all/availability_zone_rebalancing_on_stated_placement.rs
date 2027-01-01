// SPDX-License-Identifier: CC0-1.0

//! The `availabilityZoneRebalancing` a CREATE settles for a service that states task placement
//! of its own.
//!
//! RULE: Availability Zone rebalancing MOVES a service's tasks to another Availability Zone, so
//! a create that states task placement — a `placementConstraints` entry ("the placement
//! constraint objects to use for tasks in your service") or a `placementStrategy` entry ("the
//! placement strategy objects to use for tasks in your service",
//! `smithy_query(query="operation", operation="CreateService")`) — has already said where its
//! tasks go and is left with the rebalancing off, while a create that states no placement takes
//! the create default the member documents: "For create service requests, when no value is
//! specified for AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED"
//! (`smithy_query(query="doc", shape="Service", member="availabilityZoneRebalancing")`). The
//! doc sentence states that default with no condition on it; the condition is RECORDED
//! behaviour, `simparity-wire-aws-v1` recording a create that names no value answering
//! `DISABLED` for a service whose request states placement strategies. A value the request
//! NAMES is what the service carries either way — the default is only what a create naming none
//! falls back on.
//!
//! The rows span what the rule generalises over: how much placement the create states (none,
//! one strategy rule, the five its member admits, one constraint, the ten its member admits,
//! both members at once) and which value the create names beside it (none, and each of the two
//! the enum declares — `smithy_query(query="shape", shape="AvailabilityZoneRebalancing")` =
//! [ENABLED, DISABLED]). Each row is checked on the create's own answer, on the read after it —
//! the value is settled once and stored — and across an update that names no value, which
//! leaves it alone.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so a value not computed from the stored record cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, ok, register_definition, service, string, with_members};

/// The two values `AvailabilityZoneRebalancing` declares
/// (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")`).
const ENABLED: &str = "ENABLED";
/// See [`ENABLED`].
const DISABLED: &str = "DISABLED";

/// The cluster every row's service is created on.
const CLUSTER: &str = "rebalancestatedplacement";

/// The family every row's service is created from.
const FAMILY: &str = "rebalancestatedplacementfamily";

/// The most placement rules each member admits: "You can specify up to 10 constraints for each
/// task" (`CreateServiceRequest$placementConstraints`) and "a maximum of 5 strategy rules for
/// each service" (`CreateServiceRequest$placementStrategy`).
const MAX_CONSTRAINTS: usize = 10;
const MAX_STRATEGIES: usize = 5;

/// `count` placement CONSTRAINTS, alternating between the two members
/// `PlacementConstraintType` declares (`smithy_query(query="shape",
/// shape="com.amazonaws.ecs#PlacementConstraintType")`: `distinctInstance`, `memberOf`).
fn constraints(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                if index % 2 == 0 {
                    json!({ "type": "memberOf", "expression": "attribute:slot == alpha" })
                } else {
                    json!({ "type": "distinctInstance" })
                }
            })
            .collect(),
    )
}

/// `count` placement STRATEGY rules, cycling through the three members
/// `PlacementStrategyType` declares (`smithy_query(query="shape",
/// shape="com.amazonaws.ecs#PlacementStrategyType")`: `random`, `spread`, `binpack`), each
/// with a field its own type admits.
fn strategies(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| match index % 3 {
                0 => json!({ "type": "spread", "field": "instanceId" }),
                1 => json!({ "type": "random" }),
                _ => json!({ "type": "binpack", "field": "memory" }),
            })
            .collect(),
    )
}

/// One row: the placement the create states, and whether that is placement at all.
struct Row {
    case: &'static str,
    /// The placement members the create carries, on top of what every row states.
    places: fn() -> Value,
    /// Whether this row's create states task placement, which is what decides the default the
    /// create falls back on.
    states_placement: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a create that states no placement at all",
        places: || json!({}),
        states_placement: false,
    },
    Row {
        case: "a create whose placement members are both empty lists",
        places: || json!({ "placementConstraints": [], "placementStrategy": [] }),
        states_placement: false,
    },
    Row {
        case: "a create stating one strategy rule",
        places: || json!({ "placementStrategy": strategies(1) }),
        states_placement: true,
    },
    Row {
        case: "a create stating every strategy rule its member admits",
        places: || json!({ "placementStrategy": strategies(MAX_STRATEGIES) }),
        states_placement: true,
    },
    Row {
        case: "a create stating one placement constraint",
        places: || json!({ "placementConstraints": constraints(1) }),
        states_placement: true,
    },
    Row {
        case: "a create stating every constraint its member admits",
        places: || json!({ "placementConstraints": constraints(MAX_CONSTRAINTS) }),
        states_placement: true,
    },
    Row {
        case: "a create stating both a constraint and a strategy rule",
        places: || {
            json!({
                "placementConstraints": constraints(1),
                "placementStrategy": strategies(2),
            })
        },
        states_placement: true,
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

/// Create one row's service, naming `requested` when it is `Some`, and answer what the create
/// reported, what a read after it reports and what an update that names no value leaves.
async fn drive(
    router: &MultiServiceRouter,
    row: &Row,
    service_name: &str,
    requested: Option<&str>,
    case: &str,
) -> (String, String, String) {
    let mut request = json!({
        "cluster": CLUSTER,
        "serviceName": service_name,
        "taskDefinition": FAMILY,
        // These rows are about the stored record, so no row asks for a task.
        "desiredCount": 0,
        "launchType": "EC2",
    });
    with_members(&mut request, (row.places)());
    if let Some(value) = requested {
        request["availabilityZoneRebalancing"] = json!(value);
    }
    let created = ok(router, "CreateService", request, case).await;
    let on_create = reported(&created["service"], case);
    let on_read = reported(&describe(router, service_name, case).await, case);
    let updated = ok(
        router,
        "UpdateService",
        json!({ "cluster": CLUSTER, "service": service_name, "desiredCount": 0 }),
        case,
    )
    .await;
    let on_update = reported(&updated["service"], case);
    (on_create, on_read, on_update)
}

/// RULE: a create that names no `availabilityZoneRebalancing` is left with the rebalancing OFF
/// where it states task placement of its own, and with the documented create default where it
/// states none — and a value the create NAMES is what the service carries either way.
#[tokio::test]
async fn a_create_that_states_task_placement_settles_rebalancing_off() {
    let router = service();
    let setup = "setup";
    create_cluster(&router, CLUSTER, setup).await;
    register_definition(&router, FAMILY, setup).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // A create that names NO value: the default its own placement earns it.
        let defaulted = if row.states_placement {
            DISABLED
        } else {
            ENABLED
        };
        let (on_create, on_read, on_update) = drive(
            &router,
            row,
            &format!("statedplacement{index}"),
            None,
            case,
        )
        .await;
        assert_eq!(
            on_create, defaulted,
            "case {case:?}: a create naming no value must report availabilityZoneRebalancing \
             {defaulted:?}, got {on_create:?}"
        );
        assert_eq!(
            on_read, defaulted,
            "case {case:?}: the read must report what the create settled, expected \
             {defaulted:?}, got {on_read:?}"
        );
        assert_eq!(
            on_update, defaulted,
            "case {case:?}: an update naming no value must leave {defaulted:?}, got \
             {on_update:?}"
        );

        // And a create that NAMES either value of the enum carries that one, whatever it
        // states about its placement — so no row above passes by reporting a constant.
        for named in [ENABLED, DISABLED] {
            let (on_create, on_read, on_update) = drive(
                &router,
                row,
                &format!("statedplacement{index}{}", named.to_ascii_lowercase()),
                Some(named),
                case,
            )
            .await;
            assert_eq!(
                on_create, named,
                "case {case:?}: a create naming {named:?} must report it, got {on_create:?}"
            );
            assert_eq!(
                on_read, named,
                "case {case:?}: the read after a create naming {named:?} must report it, got \
                 {on_read:?}"
            );
            assert_eq!(
                on_update, named,
                "case {case:?}: an update naming no value must leave the {named:?} the create \
                 named, got {on_update:?}"
            );
        }
    }
}
