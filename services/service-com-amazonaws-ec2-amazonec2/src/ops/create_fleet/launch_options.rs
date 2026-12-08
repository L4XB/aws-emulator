// SPDX-License-Identifier: CC0-1.0

//! The option structures a `CreateFleet` resolves: the fleet's Spot and On-Demand
//! configurations as it will be STORED, with every word out of its own modelled catalog and
//! the documented defaults filled in, and the members only a fleet of one type may name.
//!
//! A child module of this operation rather than more lines beside its handler, because it is
//! one concern of its own: everything a request says about HOW the fleet is managed, read once
//! and stored as EC2 read it, so a describe reports the configuration the service resolved
//! rather than the request's own text. The pools the fleet places capacity IN, and the
//! allocation of a target capacity across them, are shared with the modification of a fleet
//! and so live in [`crate::state`] ([`crate::state::fleet_template_pools`],
//! [`crate::state::plan_fleet_placements`]).

use super::*;

/// A fleet's option structure as it will be STORED, beside the member of the fleet's own
/// modelled allocation-strategy catalog that structure's strategy names.
///
/// The two are kept apart because they answer different questions: the stored structure
/// carries the token the fleet READS BACK — which may be the Spot Fleet spelling of the
/// strategy ([`crate::state::fleet_allocation_strategy`]) — while every placement decision
/// below is made on the modelled word.
pub(super) struct ResolvedOptions<T> {
    /// The option structure the fleet is stored with.
    pub(super) options: T,
    /// The member of the fleet's own modelled catalog the structure's strategy names.
    pub(super) allocation_strategy: &'static str,
}

/// The fleet's Spot configuration as it will be STORED: every word out of its own modelled
/// catalog, with the documented defaults filled in, so a describe reports the configuration
/// EC2 read rather than the request's text.
///
/// The members `SpotOptionsRequest` documents as "supported only for fleets of type
/// `instant`" are refused for a fleet of any other type, rather than accepted as a
/// preference nothing of its kind acts on.
pub(super) fn resolved_spot_options(
    request: Option<&SpotOptionsRequest>,
    fleet_type: &str,
) -> Result<ResolvedOptions<SpotOptions>, CreateFleetError> {
    use crate::scaffolded::Scaffolded;
    use crate::state::{
        DEFAULT_SPOT_ALLOCATION_STRATEGY, DEFAULT_SPOT_INSTANCE_POOLS_TO_USE_COUNT,
        INSTANCE_INTERRUPTION_BEHAVIOR_TERMINATE, SPOT_ALLOCATION_STRATEGY_LOWEST_PRICE,
        fleet_allocation_strategy, modelled_catalog_word, validate_hourly_price,
    };

    // "Default: `lowest-price`" (`SpotOptionsRequest$AllocationStrategy`), with the token the
    // fleet reads it back as resolved beside it.
    let allocation_strategy = fleet_allocation_strategy(
        request.and_then(|options| options.allocation_strategy.as_deref()),
        SPOT_ALLOCATION_STRATEGY_VALUES,
        "spotOptions.allocationStrategy",
        DEFAULT_SPOT_ALLOCATION_STRATEGY,
    )?;
    // "The behavior when a Spot Instance is interrupted. Default: `terminate`"
    // (`SpotOptionsRequest$InstanceInterruptionBehavior`).
    let interruption_behavior = modelled_catalog_word(
        request.and_then(|options| options.instance_interruption_behavior.as_deref()),
        SPOT_INSTANCE_INTERRUPTION_BEHAVIOR_VALUES,
        "spotOptions.instanceInterruptionBehavior",
        Some(INSTANCE_INTERRUPTION_BEHAVIOR_TERMINATE),
    )?;
    // "The number of Spot pools across which to allocate your target Spot capacity"
    // (`$InstancePoolsToUseCount`): a count of no pools allocates across nothing.
    if let Some(count) = request.and_then(|options| options.instance_pools_to_use_count) {
        if count < 1 {
            return Err(Scaffolded::invalid_parameter_value(format!(
                "Invalid value '{count}' for spotOptions.instancePoolsToUseCount. \
                 It must be at least 1"
            )));
        }
        // "Supported only when Spot `AllocationStrategy` is set to `lowest-price`"
        // (`$InstancePoolsToUseCount`): every other strategy decides which pools the
        // capacity is drawn from itself, so a count given beside one is refused rather than
        // accepted and left unapplied.
        if allocation_strategy.canonical != SPOT_ALLOCATION_STRATEGY_LOWEST_PRICE {
            return Err(Scaffolded::invalid_parameter_combination(format!(
                "spotOptions.instancePoolsToUseCount is supported only when \
                 spotOptions.allocationStrategy is \
                 {SPOT_ALLOCATION_STRATEGY_LOWEST_PRICE}"
            )));
        }
    }
    validate_hourly_price(
        "spotOptions.maxTotalPrice",
        request.and_then(|options| options.max_total_price.as_deref()),
    )?;
    let single_instance_type = request.and_then(|options| options.single_instance_type);
    let single_availability_zone = request.and_then(|options| options.single_availability_zone);
    let min_target_capacity = request.and_then(|options| options.min_target_capacity);
    instant_only_fleet_options(
        "spotOptions",
        fleet_type,
        single_instance_type,
        single_availability_zone,
        min_target_capacity,
    )?;
    // "The strategies for managing your Spot Instances that are at an elevated risk of being
    // interrupted" (`$MaintenanceStrategies`): a preference the fleet keeps, with its one
    // word read out of the modelled `FleetReplacementStrategy` catalog.
    let maintenance_strategies = match request.and_then(|options| options.maintenance_strategies.as_ref())
    {
        None => None,
        Some(strategies) => {
            let rebalance = match strategies.capacity_rebalance.as_ref() {
                None => None,
                Some(rebalance) => Some(FleetSpotCapacityRebalance {
                    replacement_strategy: modelled_catalog_word(
                        rebalance.replacement_strategy.as_deref(),
                        FLEET_REPLACEMENT_STRATEGY_VALUES,
                        "spotOptions.maintenanceStrategies.capacityRebalance.replacementStrategy",
                        None,
                    )?
                    .map(str::to_string),
                    termination_delay: rebalance.termination_delay,
                }),
            };
            Some(FleetSpotMaintenanceStrategies {
                capacity_rebalance: rebalance,
            })
        }
    };
    Ok(ResolvedOptions {
        options: SpotOptions {
            allocation_strategy: Some(allocation_strategy.reported.to_string()),
            maintenance_strategies,
            instance_interruption_behavior: interruption_behavior.map(str::to_string),
            // The number of Spot pools the capacity is allocated across, where the strategy
            // in force allocates across a number of them at all: the count the request
            // asked for, or the service's own where it asked for none.
            instance_pools_to_use_count: (allocation_strategy.canonical
                == SPOT_ALLOCATION_STRATEGY_LOWEST_PRICE)
                .then(|| {
                    request
                        .and_then(|options| options.instance_pools_to_use_count)
                        .unwrap_or(DEFAULT_SPOT_INSTANCE_POOLS_TO_USE_COUNT)
                }),
            single_instance_type,
            single_availability_zone,
            min_target_capacity,
            max_total_price: request.and_then(|options| options.max_total_price.clone()),
        },
        allocation_strategy: allocation_strategy.canonical,
    })
}

/// The fleet's On-Demand configuration as it will be STORED, on the same contract as
/// [`resolved_spot_options`].
pub(super) fn resolved_on_demand_options(
    request: Option<&OnDemandOptionsRequest>,
    fleet_type: &str,
) -> Result<ResolvedOptions<OnDemandOptions>, CreateFleetError> {
    use crate::state::{
        DEFAULT_FLEET_ON_DEMAND_ALLOCATION_STRATEGY, fleet_allocation_strategy,
        modelled_catalog_word, validate_hourly_price,
    };

    // "Default: `lowest-price`" (`OnDemandOptionsRequest$AllocationStrategy`), read the same
    // way the Spot options' own strategy is.
    let allocation_strategy = fleet_allocation_strategy(
        request.and_then(|options| options.allocation_strategy.as_deref()),
        FLEET_ON_DEMAND_ALLOCATION_STRATEGY_VALUES,
        "onDemandOptions.allocationStrategy",
        DEFAULT_FLEET_ON_DEMAND_ALLOCATION_STRATEGY,
    )?;
    validate_hourly_price(
        "onDemandOptions.maxTotalPrice",
        request.and_then(|options| options.max_total_price.as_deref()),
    )?;
    let single_instance_type = request.and_then(|options| options.single_instance_type);
    let single_availability_zone = request.and_then(|options| options.single_availability_zone);
    let min_target_capacity = request.and_then(|options| options.min_target_capacity);
    instant_only_fleet_options(
        "onDemandOptions",
        fleet_type,
        single_instance_type,
        single_availability_zone,
        min_target_capacity,
    )?;
    // "The strategy for using unused Capacity Reservations for fulfilling On-Demand
    // capacity. Supported only for fleets of type `instant`"
    // (`OnDemandOptionsRequest$CapacityReservationOptions`), with its one word read out of
    // the modelled `FleetCapacityReservationUsageStrategy` catalog.
    let capacity_reservation_options =
        match request.and_then(|options| options.capacity_reservation_options.as_ref()) {
            None => None,
            Some(options) => {
                if fleet_type != crate::state::FLEET_TYPE_INSTANT {
                    return Err(crate::scaffolded::Scaffolded::invalid_parameter_combination(
                        format!(
                            "onDemandOptions.capacityReservationOptions is supported only \
                             for fleets of type {}",
                            crate::state::FLEET_TYPE_INSTANT
                        ),
                    ));
                }
                Some(CapacityReservationOptions {
                    usage_strategy: modelled_catalog_word(
                        options.usage_strategy.as_deref(),
                        FLEET_CAPACITY_RESERVATION_USAGE_STRATEGY_VALUES,
                        "onDemandOptions.capacityReservationOptions.usageStrategy",
                        None,
                    )?
                    .map(str::to_string),
                })
            }
        };
    Ok(ResolvedOptions {
        options: OnDemandOptions {
            allocation_strategy: Some(allocation_strategy.reported.to_string()),
            capacity_reservation_options,
            single_instance_type,
            single_availability_zone,
            min_target_capacity,
            max_total_price: request.and_then(|options| options.max_total_price.clone()),
        },
        allocation_strategy: allocation_strategy.canonical,
    })
}

/// Hold the three option members both option structures document as "supported only for
/// fleets of type `instant`" to that rule, and the minimum target capacity to the bound and
/// the combination its own documentation publishes.
///
/// `member` names the option structure the refusal is about, so one rule is stated once for
/// the Spot and the On-Demand options rather than twice.
fn instant_only_fleet_options(
    member: &str,
    fleet_type: &str,
    single_instance_type: Option<bool>,
    single_availability_zone: Option<bool>,
    min_target_capacity: Option<i32>,
) -> Result<(), CreateFleetError> {
    use crate::scaffolded::Scaffolded;
    use crate::state::{FLEET_TYPE_INSTANT, MAX_FLEET_MIN_TARGET_CAPACITY};

    let instant = fleet_type == FLEET_TYPE_INSTANT;
    for (named, asked) in [
        ("singleInstanceType", single_instance_type == Some(true)),
        (
            "singleAvailabilityZone",
            single_availability_zone == Some(true),
        ),
        ("minTargetCapacity", min_target_capacity.is_some()),
    ] {
        if asked && !instant {
            return Err(Scaffolded::invalid_parameter_combination(format!(
                "{member}.{named} is supported only for fleets of type {FLEET_TYPE_INSTANT}"
            )));
        }
    }
    if let Some(minimum) = min_target_capacity {
        // "The minimum target capacity … If this minimum capacity isn't reached, no
        // instances are launched. Constraints: Maximum value of `1000`"
        // (`SpotOptionsRequest$MinTargetCapacity`).
        if !(1..=MAX_FLEET_MIN_TARGET_CAPACITY).contains(&minimum) {
            return Err(Scaffolded::invalid_parameter_value(format!(
                "Invalid value '{minimum}' for {member}.minTargetCapacity. \
                 It must be between 1 and {MAX_FLEET_MIN_TARGET_CAPACITY}"
            )));
        }
        // "At least one of the following must be specified: `SingleAvailabilityZone` |
        // `SingleInstanceType`" (the same sentence on both option structures).
        if single_instance_type != Some(true) && single_availability_zone != Some(true) {
            return Err(Scaffolded::invalid_parameter_combination(format!(
                "{member}.minTargetCapacity requires {member}.singleAvailabilityZone or \
                 {member}.singleInstanceType"
            )));
        }
    }
    Ok(())
}
