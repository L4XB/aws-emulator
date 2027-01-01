// SPDX-License-Identifier: CC0-1.0

//! What `availabilityZoneRebalancing` a write leaves a service reporting.
//!
//! One place for both readings — the value a CREATE settles and the value an UPDATE leaves —
//! so the value a write answers with and the value every later read of the same record reports
//! cannot drift.

use super::*;

/// `availabilityZoneRebalancing` of a service whose tasks Amazon ECS may move between
/// Availability Zones.
pub const AZ_REBALANCING_ENABLED: &str = "ENABLED";

/// `availabilityZoneRebalancing` of a service whose tasks Amazon ECS leaves where they were
/// placed.
pub const AZ_REBALANCING_DISABLED: &str = "DISABLED";

/// Whether a service that states `placement_constraints` and `placement_strategy` has TASK
/// PLACEMENT of its own — placement rules that decide which container instance each task runs
/// on.
///
/// Read off the two members together because they are one statement: "the placement constraint
/// objects to use for tasks in your service" and "the placement strategy objects to use for
/// tasks in your service" (`smithy_query(query="operation",operation="CreateService")`), either
/// of which pins where a task goes.
#[must_use]
pub fn states_task_placement(
    placement_constraints: &[PlacementConstraint],
    placement_strategy: &[PlacementStrategy],
) -> bool {
    !placement_constraints.is_empty() || !placement_strategy.is_empty()
}

/// The `availabilityZoneRebalancing` a CREATE leaves a service REPORTING: the value the request
/// named, else the default the service's own task placement earns it.
///
/// Availability Zone rebalancing MOVES a service's tasks to another Availability Zone, so a
/// service that states task placement of its own ([`states_task_placement`]) has already said
/// where its tasks go and Amazon ECS leaves the rebalancing off; a service that states none is
/// left with the create default the member documents — "For create service requests, when no
/// value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults the value to
/// ENABLED" (`smithy_query(query="doc",shape="Service",
/// member="availabilityZoneRebalancing")`). RECORDED: `simparity-wire-aws-v1` records a create
/// that names no value answering `DISABLED` for a service whose request states placement
/// strategies and `ENABLED` for one that states no placement at all, which is the condition
/// that doc sentence leaves out.
///
/// Resolved ONCE, by the create: the value it settles is stored on the record
/// ([`ServiceRecord::availability_zone_rebalancing`]), so no view of the service substitutes a
/// default of its own.
#[must_use]
pub fn created_az_rebalancing(requested: Option<&str>, states_placement: bool) -> String {
    requested
        .unwrap_or(if states_placement {
            AZ_REBALANCING_DISABLED
        } else {
            AZ_REBALANCING_ENABLED
        })
        .to_string()
}

/// The `availabilityZoneRebalancing` an UPDATE leaves a service with: the value the request
/// named, else the value the service already carries.
///
/// The member's own doc states the update case: "For update service requests, when no value is
/// specified for AvailabilityZoneRebalancing, Amazon ECS defaults to the existing service's
/// AvailabilityZoneRebalancing value" — the value the record carries, whichever write settled
/// it. The clause after it, "[i]f the service never had an AvailabilityZoneRebalancing value
/// set, Amazon ECS treats this as DISABLED", names no service this store can hold: every
/// service here was created through `CreateService`, which settles the member for it
/// ([`created_az_rebalancing`]).
///
/// So an update that names none leaves the service exactly as it was, whatever else the same
/// call changes — its task placement included, which is read only by the create that settles
/// the value.
#[must_use]
pub fn az_rebalancing_after_update(requested: Option<&str>, carried: &str) -> String {
    requested.unwrap_or(carried).to_string()
}
