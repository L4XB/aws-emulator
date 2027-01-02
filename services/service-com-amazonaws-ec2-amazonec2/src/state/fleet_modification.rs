// SPDX-License-Identifier: CC0-1.0

//! What a `ModifyFleet` changes about a stored EC2 Fleet: the states a modification runs from,
//! how a target capacity is split between the capacity types, the capacity a fleet HOLDS
//! toward it, and the one writer that scales a fleet up and down.
//!
//! "Modifies the specified EC2 Fleet. You can only modify an EC2 Fleet request of type
//! `maintain`. While the EC2 Fleet is being modified, it is in the `modifying` state. To scale
//! up your EC2 Fleet, increase its target capacity … To scale down your EC2 Fleet, decrease its
//! target capacity. First, the EC2 Fleet cancels any open requests that exceed the new target
//! capacity. You can request that the EC2 Fleet terminate Spot Instances until the size of the
//! fleet no longer exceeds the new target capacity. Alternatively, you can request that the EC2
//! Fleet keep the fleet at its current size, but not replace any Spot Instances that are
//! interrupted" (`ModifyFleet`) — so the CALL places and gives up the instances the new target
//! capacity takes, and what the fleet still owes the clock is its own state word.
//!
//! The capacity is placed through the same pools and the same allocation a create places its
//! own through ([`plan_fleet_placements`]), so a fleet created at a capacity and one scaled up
//! to it hold the same instances.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

use crate::ops::types::{FleetLaunchTemplateConfig, TargetCapacitySpecification};

/// The `no-termination` member of
/// [`crate::ops::types::FLEET_EXCESS_CAPACITY_TERMINATION_POLICY_VALUES`]: "you can request
/// that the EC2 Fleet keep the fleet at its current size, but not replace any Spot Instances
/// that are interrupted or that you terminate manually" (`ModifyFleet`), which is the one
/// policy that leaves the instances a decreased target capacity no longer covers running.
pub const FLEET_EXCESS_CAPACITY_TERMINATION_POLICY_NO_TERMINATION: &str = "no-termination";

/// The `FleetStateCode` members an EC2 Fleet can be MODIFIED from: one that is holding
/// capacity, one AWS has just taken the request on, and one whose capacity is already being
/// changed. Every other member is a fleet whose deletion has been asked for or that failed, so
/// there is nothing left to modify — the same reading [`FLEET_DELETABLE_STATES`] makes of the
/// same catalog.
pub const FLEET_MODIFIABLE_STATES: &[&str] = &[
    FLEET_STATE_SUBMITTED,
    FLEET_STATE_ACTIVE,
    FLEET_STATE_MODIFYING,
];

/// Whether an EC2 Fleet in `state` can be modified ([`FLEET_MODIFIABLE_STATES`]).
pub fn fleet_state_is_modifiable(state: &str) -> bool {
    FLEET_MODIFIABLE_STATES.contains(&state)
}

/// Refuse a modification of an EC2 Fleet whose type is not [`FLEET_TYPE_MAINTAIN`]: HTTP 400
/// `UnsupportedOperation`, with EC2's own sentence for the restriction ("You can only modify an
/// EC2 Fleet request of type `maintain`", `ModifyFleet`), which carries no variable part.
pub fn fleet_type_not_modifiable<E>() -> Scaffolded<E> {
    unsupported_operation("You can only modify an EC2 Fleet request of type maintain.")
}

/// EC2's own error code for a modification of a fleet request that is not in a state from which
/// it can be modified: `FleetNotInModifiableState`, the code the EC2 error catalogue documents
/// for "the EC2 Fleet or Spot Fleet request is not in a state from which it can be modified".
///
/// The state refusal of a fleet is the fleet surface's OWN class rather than the
/// [`crate::state::INCORRECT_STATE`] every other resource of this service answers for the state
/// it is in: a client branching on it sorts a fleet it may still scale from one it may not.
/// Shared by both fleet surfaces, so the EC2 Fleet and the Spot Fleet request cannot answer one
/// violation two ways.
pub const FLEET_NOT_IN_MODIFIABLE_STATE: &str = "FleetNotInModifiableState";

/// How EC2 states that a fleet request is not in a state a modification runs from: `Fleet
/// Request: <id> is not in a modifiable state.`
///
/// Fixed text apart from the ONE variable part — the id the request named — so the sentence
/// states the rule rather than the state the fleet happens to be in. Shared by both fleet
/// surfaces, so the EC2 Fleet and the Spot Fleet request cannot word one violation two ways.
pub fn fleet_not_modifiable_message(fleet_id: &str) -> String {
    format!(
        "Fleet Request: {fleet_id} is not in a modifiable state.",
        fleet_id = echoed_resource_id(fleet_id),
    )
}

/// Refuse a modification of an EC2 Fleet that is not in a state a modification runs from
/// ([`FLEET_MODIFIABLE_STATES`]): HTTP 400 [`FLEET_NOT_IN_MODIFIABLE_STATE`] with
/// [`fleet_not_modifiable_message`].
pub fn fleet_not_modifiable<E>(fleet_id: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        FLEET_NOT_IN_MODIFIABLE_STATE,
        400,
        fleet_not_modifiable_message(fleet_id),
    )
}

/// Whether a fleet whose excess-capacity policy is `policy` TERMINATES the running instances a
/// decreased target capacity leaves it holding.
///
/// One reading of the member for every path that scales an EC2 Fleet down, so the only policy
/// that keeps the instances running is the one that says so — the reading
/// [`spot_fleet_terminates_excess_capacity`] makes of the Spot Fleet spelling of the same
/// member.
pub fn fleet_terminates_excess_capacity(policy: Option<&str>) -> bool {
    policy != Some(FLEET_EXCESS_CAPACITY_TERMINATION_POLICY_NO_TERMINATION)
}

/// How a fleet's `TargetCapacitySpecification` splits between the two capacity types this
/// service places: the On-Demand units and the Spot units it asks for.
///
/// "The number of units to request, filled using the default target capacity type"
/// (`$TotalTargetCapacity`) beside "the number of On-Demand units to request" and "the number
/// of Spot units to request" — so the capacity no member assigned is filled by the capacity
/// type `$DefaultTargetCapacityType` names. The ONE reading of that rule, so the capacity a
/// create places and the capacity a modification scales to are split the same way.
pub fn fleet_capacity_split(target: &TargetCapacitySpecification) -> (i32, i32) {
    let total = target.total_target_capacity.unwrap_or(0).max(0);
    let on_demand = target.on_demand_target_capacity.unwrap_or(0).max(0);
    let spot = target.spot_target_capacity.unwrap_or(0).max(0);
    let unassigned = total.saturating_sub(on_demand).saturating_sub(spot);
    if target.default_target_capacity_type.as_deref() == Some(DEFAULT_TARGET_CAPACITY_TYPE_ON_DEMAND)
    {
        (on_demand.saturating_add(unassigned), spot)
    } else {
        (on_demand, spot.saturating_add(unassigned))
    }
}

/// Whether one instance an EC2 Fleet placed still PROVIDES the fleet capacity: the instance
/// store holds it and it is not on its way to `terminated`
/// ([`InstanceStateName::is_terminating`]).
///
/// The ONE reading of "the fleet is holding this instance", so what a scale-up adds to and what
/// a scale-down gives up from are the same set. Narrower than the set a report of the fleet's
/// instances answers ([`fleet_active_instances`]), which carries an instance until it REACHES
/// `terminated`: an instance the fleet has given up stops providing its capacity the moment the
/// fleet gave it up, while `DescribeFleetInstances` still reports it shutting down.
pub fn fleet_instance_holds_capacity(
    store: &ComAmazonawsEc2Amazonec2State,
    instance_id: &str,
) -> bool {
    store
        .instances
        .get(instance_id)
        .is_some_and(|instance| !instance.state.is_terminating())
}

/// The capacity one EC2 Fleet currently HOLDS, as `(On-Demand, Spot)` units.
///
/// Counted over the instances that still provide the fleet capacity
/// ([`fleet_instance_holds_capacity`]), each contributing what one instance of its pool provides
/// ([`FleetPoolView::weighted_capacity`]). So the capacity a fleet reports fulfilled is the
/// capacity its own instances provide: an instance the fleet has given up, and one the instance
/// store no longer holds, contributes nothing, and a scale-up adds nothing for capacity already
/// placed.
pub fn fleet_held_capacity(
    store: &ComAmazonawsEc2Amazonec2State,
    record: &FleetRecord,
) -> (f64, f64) {
    let mut on_demand = 0.0_f64;
    let mut spot = 0.0_f64;
    for launched in &record.instances {
        if !fleet_instance_holds_capacity(store, &launched.instance_id) {
            continue;
        }
        let Some(pool) = record.pools.get(launched.pool) else {
            continue;
        };
        if pool.lifecycle == INSTANCE_LIFECYCLE_SPOT {
            spot += pool.weighted_capacity;
        } else {
            on_demand += pool.weighted_capacity;
        }
    }
    (on_demand, spot)
}

/// What a `ModifyFleet` changes about a stored EC2 Fleet, as its handler has already validated
/// it.
///
/// Every member is `None` for a request that leaves that part of the fleet as stored: "the size
/// of the EC2 Fleet", "the launch template and overrides" and whether excess capacity is
/// terminated are separate modifications, and a request names any subset of them.
#[derive(Debug, Clone, Default)]
pub struct FleetModification {
    /// "The size of the EC2 Fleet" (`ModifyFleetRequest$TargetCapacitySpecification`), as the
    /// handler resolved it: every word out of its own modelled catalog.
    pub target_capacity_specification: Option<TargetCapacitySpecification>,
    /// "Indicates whether running instances should be terminated if the total target capacity
    /// of the EC2 Fleet is decreased below the current size of the EC2 Fleet"
    /// (`$ExcessCapacityTerminationPolicy`), as a member of the modelled catalog rather than as
    /// the request's own text.
    pub excess_capacity_termination_policy: Option<&'static str>,
    /// "Reserved" (`$Context`): carried onto the stored fleet, so nothing a caller set is
    /// dropped and a describe reports what was sent.
    pub context: Option<String>,
    /// "The launch template and overrides" (`$LaunchTemplateConfigs`) as the fleet then reports
    /// them (`FleetData$LaunchTemplateConfigs`), with each launch template id and version
    /// resolved. Set exactly when `pools` is.
    pub launch_template_configs: Option<Vec<FleetLaunchTemplateConfig>>,
    /// The pools those launch template configurations resolve to ([`fleet_template_pools`]),
    /// which is where the fleet places capacity from now on.
    pub pools: Option<Vec<ResolvedFleetPool>>,
}

impl FleetRecord {
    /// Whether a modification runs from the state this fleet is in
    /// ([`fleet_state_is_modifiable`]).
    pub fn is_modifiable(&self) -> bool {
        fleet_state_is_modifiable(self.fleet_state())
    }

    /// Put this fleet in the state a modification runs through: "while the EC2 Fleet is being
    /// modified, it is in the `modifying` state" (`ModifyFleet`), reaching `active` again one
    /// [`TRANSITION_DELAY`] later.
    ///
    /// Both halves are one event of the fleet's history — the modification that started
    /// (`modify_in_progress`) and the one that completed (`modify_succeeded`), the sub types
    /// `EventInformation$EventSubType` publishes for a fleet being modified — so the sub type
    /// the clock-owed move records is carried beside it rather than taken from the state word,
    /// which is what every other move of this fleet records.
    pub(super) fn begin_modification(&mut self, at: SystemTime) {
        self.fleet.fleet_state = Some(FLEET_STATE_MODIFYING.to_string());
        self.history
            .push(fleet_change_event(EVENT_SUB_TYPE_MODIFY_IN_PROGRESS, at));
        self.pending = Some(FleetTransition::starting_now(FLEET_STATE_ACTIVE));
        self.pending_event_sub_type = Some(EVENT_SUB_TYPE_MODIFY_SUCCEEDED);
    }
}

impl ComAmazonawsEc2Amazonec2State {
    /// Apply a `ModifyFleet` to the EC2 Fleet stored under `fleet_id`.
    ///
    /// The one way a stored EC2 Fleet is modified, so what a modification changes about it — the
    /// configuration it reports, the instances it holds, the state it reports and the move the
    /// clock then owes it — cannot be applied two ways.
    ///
    /// The CALL places and gives up capacity: "to scale up your EC2 Fleet, increase its target
    /// capacity. The EC2 Fleet launches the additional Spot Instances according to the
    /// allocation strategy for the EC2 Fleet request", and "to scale down your EC2 Fleet,
    /// decrease its target capacity … You can request that the EC2 Fleet terminate Spot
    /// Instances until the size of the fleet no longer exceeds the new target capacity"
    /// (`ModifyFleet`) — so the instances are facts of this call rather than of a later instant.
    /// What the fleet still owes the clock is its own STATE word: it is answered in the
    /// non-terminal `modifying` and reaches `active` one [`TRANSITION_DELAY`] later.
    ///
    /// Answers the instances the modification MOVED towards `terminated` — a scale-down whose
    /// excess-capacity policy terminates them makes that move, and every state an instance moves
    /// into is published for whatever watches its lifecycle ([`InstanceStateNotification`]) —
    /// and `None` when the fleet was NOT modified: the id names no fleet of the account or names
    /// one in a state a modification does not run from ([`FLEET_MODIFIABLE_STATES`]). A caller
    /// resolves the fleet, its type and its state first and words those refusals itself; this
    /// guard is what keeps the store from being written behind them.
    pub fn modify_fleet(
        &mut self,
        fleet_id: &str,
        change: &FleetModification,
    ) -> Option<Vec<String>> {
        let record = self.fleets.get(fleet_id)?;
        if !record.is_modifiable() {
            return None;
        }
        let charged_before = record.payload_bytes();
        let (held_on_demand, held_spot) = fleet_held_capacity(self, record);
        let mut fleet = record.fleet.clone();

        // The configuration as the modification leaves it: every member the request named, and
        // every other one exactly as the fleet was stored with it.
        if let Some(target) = change.target_capacity_specification.clone() {
            fleet.target_capacity_specification = Some(target);
        }
        if let Some(policy) = change.excess_capacity_termination_policy {
            fleet.excess_capacity_termination_policy = Some(policy.to_string());
        }
        if let Some(context) = change.context.clone() {
            fleet.context = Some(context);
        }
        if let Some(configs) = change.launch_template_configs.clone() {
            fleet.launch_template_configs = Some(configs);
        }
        let target = fleet
            .target_capacity_specification
            .clone()
            .unwrap_or_default();
        let (on_demand_target, spot_target) = fleet_capacity_split(&target);
        let terminate_excess =
            fleet_terminates_excess_capacity(fleet.excess_capacity_termination_policy.as_deref());
        let pools = change.pools.clone();
        let at = SystemTime::now();

        let record = self.fleets.get_mut(fleet_id)?;
        record.fleet = fleet;
        if let Some(pools) = pools {
            // The pools the fleet places from NOW ON are the ones its new configuration
            // describes; the pools it placed its earlier instances in stay on the record, so
            // every instance keeps reporting the launch template and overrides it was actually
            // launched from.
            record.resolved = pools;
        }
        record.begin_modification(at);

        // The capacity itself: the fleet places what the new target asks for above what it
        // already holds, and gives up what it holds above it, one capacity type at a time.
        let mut moved: Vec<String> = Vec::new();
        self.place_fleet_scale_up(
            fleet_id,
            f64::from(on_demand_target) - held_on_demand,
            f64::from(spot_target) - held_spot,
            held_on_demand,
            held_spot,
            at,
        );
        for (lifecycle, target, held) in [
            (
                INSTANCE_LIFECYCLE_ON_DEMAND,
                f64::from(on_demand_target),
                held_on_demand,
            ),
            (INSTANCE_LIFECYCLE_SPOT, f64::from(spot_target), held_spot),
        ] {
            if target < held {
                moved.extend(self.release_fleet_capacity(
                    fleet_id,
                    lifecycle,
                    target,
                    terminate_excess,
                    at,
                ));
            }
        }

        // The capacity the fleet reports is read back through the one derivation of it, so the
        // modification leaves the fleet reporting what a describe in the same instant reports.
        self.refresh_fleet_capacity(fleet_id);
        // The configuration a modification stores is caller-chosen text like the one the create
        // stored, so what it ADDS to that charge — its launch template configurations, the pools
        // it now places from and the instances it placed — is charged here; a modification that
        // shortens it refunds nothing, which is the same conservative reading every other writer
        // of this store takes.
        let charged_after = self
            .fleets
            .get(fleet_id)
            .map_or(charged_before, FleetRecord::payload_bytes);
        self.add_stored_bytes(charged_after.saturating_sub(charged_before));
        Some(moved)
    }

    /// Place the instances an EC2 Fleet needs to cover `on_demand_capacity` more On-Demand units
    /// and `spot_capacity` more Spot units, in the pools its current configuration describes.
    ///
    /// "The EC2 Fleet launches the additional Spot Instances according to the allocation strategy
    /// for the EC2 Fleet request" (`ModifyFleet`) — the same allocation and the same placement
    /// the create places its own capacity through ([`plan_fleet_placements`],
    /// [`Self::place_fleet_instances`]), so a fleet created at a capacity and one scaled up to it
    /// hold the same instances, and the instances this places are instances of the account's own
    /// instance store.
    ///
    /// Bounded by what this store can still hold: a fleet whose new target capacity needs more
    /// instances than that places what it can and keeps reporting its capacity as not yet
    /// fulfilled, which is what AWS reports for a fleet below its target.
    fn place_fleet_scale_up(
        &mut self,
        fleet_id: &str,
        on_demand_capacity: f64,
        spot_capacity: f64,
        held_on_demand: f64,
        held_spot: f64,
        at: SystemTime,
    ) {
        if on_demand_capacity <= 0.0 && spot_capacity <= 0.0 {
            return;
        }
        let Some(record) = self.fleets.get(fleet_id) else {
            return;
        };
        let resolved = record.resolved.clone();
        if resolved.is_empty() {
            return;
        }
        let region = record.region.clone();
        let instance_tags = record.instance_tags.clone();
        let spot_options = record.fleet.spot_options.clone().unwrap_or_default();
        let on_demand_options = record.fleet.on_demand_options.clone().unwrap_or_default();
        let spot_allocation_strategy = record.spot_allocation_strategy;
        let on_demand_allocation_strategy = record.on_demand_allocation_strategy;
        let valid_until = record.fleet.valid_until.map(date_time_to_system_time);
        let maintain = record.fleet_type() == FLEET_TYPE_MAINTAIN;
        let base = record.pools.len();
        let held_instances = record
            .instances
            .iter()
            .filter(|launched| fleet_instance_holds_capacity(self, &launched.instance_id))
            .count();

        // The caller-chosen bytes one more instance of the largest pool would retain, by the one
        // definition of that charge, so the byte ceiling bounds this placement as it bounds a
        // create's.
        let per_instance = resolved
            .iter()
            .map(resolved_fleet_pool_bytes)
            .max()
            .unwrap_or(0);
        let byte_room = match per_instance {
            0 => MAX_FLEET_INSTANCES,
            bytes => MAX_STORED_BYTES.saturating_sub(self.stored_bytes()) / bytes,
        };
        let room = MAX_FLEET_INSTANCES
            .saturating_sub(held_instances)
            .min(MAX_STORED_INSTANCES.saturating_sub(self.instances.len()))
            .min(byte_room);
        let spot_room = room.min(
            MAX_STORED_SPOT_INSTANCE_REQUESTS.saturating_sub(self.spot_instance_requests.len()),
        );
        if room == 0 {
            return;
        }

        let pools = plan_fleet_placements(&FleetCapacityPlan {
            pools: &resolved,
            spot_options: &spot_options,
            on_demand_options: &on_demand_options,
            spot_allocation_strategy,
            on_demand_allocation_strategy,
            on_demand_capacity: on_demand_capacity.max(0.0),
            spot_capacity: spot_capacity.max(0.0),
            held_on_demand_capacity: held_on_demand,
            held_spot_capacity: held_spot,
            room,
            spot_room,
        });
        if pools.is_empty() {
            return;
        }
        let placed = self.place_fleet_instances(FleetPlacementSpec {
            pools: &pools,
            region: &region,
            // "When this value is `maintain`, the EC2 Fleet … continues to maintain your
            // desired Spot capacity by replenishing interrupted Spot Instances"
            // (`FleetData$Type`), which is what a `persistent` Spot Instance request does and a
            // `one-time` request does not (`SpotInstanceRequest$Type`).
            spot_request_type: if maintain {
                SPOT_INSTANCE_TYPE_PERSISTENT
            } else {
                SPOT_INSTANCE_TYPE_ONE_TIME
            },
            interruption_behavior: spot_options
                .instance_interruption_behavior
                .as_deref()
                .unwrap_or(INSTANCE_INTERRUPTION_BEHAVIOR_TERMINATE),
            valid_until,
            instance_tags: &instance_tags,
        });
        // Every instance this scale-up launched is attributed to the fleet that launched it,
        // through the same writer the create uses.
        self.tag_fleet_launched_instances(fleet_id, &placed);
        let Some(record) = self.fleets.get_mut(fleet_id) else {
            return;
        };
        // The pools this placement used are APPENDED to the fleet's pools, and each instance
        // names its pool by the index it has there ([`FleetInstanceRecord::pool`]) — so what the
        // fleet reports about an instance is the pool it was really launched in, whether that
        // pool came from the fleet's first configuration or from a later one.
        record
            .pools
            .extend(pools.iter().map(|pool| pool.view.clone()));
        record
            .instances
            .extend(placed.iter().map(|placed| FleetInstanceRecord {
                instance_id: placed.instance_id.clone(),
                spot_instance_request_id: placed.spot_instance_request_id.clone(),
                pool: base.saturating_add(placed.pool),
            }));
        // Each instance this placement launched is an event of the fleet's history, recorded at
        // the instant the modification was asked for — the same event the create records for the
        // instances it placed.
        record.history.extend(placed.iter().map(|placed| {
            fleet_instance_change_event(EVENT_SUB_TYPE_LAUNCHED, &placed.instance_id, at)
        }));
    }

    /// Give up the capacity an EC2 Fleet holds above `target` units of one capacity type.
    ///
    /// "You can request that the EC2 Fleet terminate Spot Instances until the size of the fleet
    /// no longer exceeds the new target capacity … Alternatively, you can request that the EC2
    /// Fleet keep the fleet at its current size, but not replace any Spot Instances that are
    /// interrupted or that you terminate manually" (`ModifyFleet`) — so a fleet whose
    /// excess-capacity policy keeps its instances gives up nothing at all, and one that
    /// terminates them gives up the capacity it placed LAST first: "if the allocation strategy is
    /// `lowest-price`, the EC2 Fleet terminates the instances with the highest price per unit",
    /// which this emulator holds no Spot price history to tell apart, so the order is the reverse
    /// of the one the capacity was placed in — the order every other member of a launch template
    /// configuration is read in.
    ///
    /// Answers the instances it MOVED towards `terminated`, which is empty for a fleet that keeps
    /// its excess capacity running.
    fn release_fleet_capacity(
        &mut self,
        fleet_id: &str,
        lifecycle: &str,
        target: f64,
        terminate_excess: bool,
        at: SystemTime,
    ) -> Vec<String> {
        if !terminate_excess {
            return Vec::new();
        }
        let Some(record) = self.fleets.get(fleet_id) else {
            return Vec::new();
        };
        let active: BTreeSet<String> = record
            .instances
            .iter()
            .map(|launched| launched.instance_id.clone())
            .filter(|instance_id| fleet_instance_holds_capacity(self, instance_id))
            .collect();
        // The instances of this capacity type the fleet is still holding, in the order it placed
        // them, each with what one instance of its pool provides.
        let held: Vec<(String, Option<String>, f64)> = record
            .instances
            .iter()
            .filter(|launched| active.contains(&launched.instance_id))
            .filter_map(|launched| {
                let pool = record.pools.get(launched.pool)?;
                (pool.lifecycle == lifecycle).then(|| {
                    (
                        launched.instance_id.clone(),
                        launched.spot_instance_request_id.clone(),
                        pool.weighted_capacity,
                    )
                })
            })
            .collect();
        let mut capacity = held
            .iter()
            .map(|(_, _, weighted_capacity)| *weighted_capacity)
            // Folded from a POSITIVE zero rather than summed: `Sum` for `f64` folds from a
            // negative zero.
            .fold(0.0_f64, |held, capacity| held + capacity);

        let mut moved: Vec<String> = Vec::new();
        let mut events: Vec<FleetHistoryEvent> = Vec::new();
        for (instance_id, request_id, weighted_capacity) in held.iter().rev() {
            if capacity <= target {
                break;
            }
            // The Spot Instance request the instance was placed through is cancelled through the
            // ONE writer of a request's cancellation, so a request the fleet gave up and one a
            // caller cancelled end the same way — and the fleet launches nothing more for it. An
            // On-Demand instance was placed through no request.
            if let Some(request_id) = request_id {
                self.cancel_spot_instance_request(request_id, true, at);
            }
            // "An instance termination notification was sent when a Spot Instance was terminated
            // by Amazon EC2 during scale-down, when the target capacity of the fleet was modified
            // down" (`EventInformation$EventSubType`) — one event of the fleet's history, at the
            // instant the scale-down was asked for.
            events.push(fleet_instance_change_event(
                EVENT_SUB_TYPE_TERMINATION_NOTIFIED,
                instance_id,
                at,
            ));
            // Terminated through the ONE writer of a termination, which is idempotent — so an
            // instance that was already on its way out is not one this scale-down MOVED and is
            // left out of what it answers.
            let terminated = self
                .begin_instance_termination(instance_id, at)
                .is_some_and(|previous| !previous.is_terminating());
            if terminated {
                moved.push(instance_id.clone());
            }
            capacity -= weighted_capacity;
        }
        if let Some(record) = self.fleets.get_mut(fleet_id) {
            record.history.extend(events);
        }
        moved
    }

    /// Read the capacity one EC2 Fleet reports back off the instances it holds: "the number of
    /// units fulfilled by this request compared to the set target capacity"
    /// (`FleetData$FulfilledCapacity`) and the On-Demand part of it, with the activity status
    /// those capacities leave it in — "`fulfilled` when the fleet size meets or exceeds target
    /// capacity" (`$ActivityStatus`), and a fleet short of it is still waiting for the rest.
    ///
    /// Derived through the one count of a fleet's held capacity ([`fleet_held_capacity`]), so
    /// what a fleet reports fulfilled is what its own instances provide.
    fn refresh_fleet_capacity(&mut self, fleet_id: &str) {
        let Some(record) = self.fleets.get(fleet_id) else {
            return;
        };
        let (on_demand, spot) = fleet_held_capacity(self, record);
        let total_target = record
            .fleet
            .target_capacity_specification
            .as_ref()
            .and_then(|target| target.total_target_capacity)
            .unwrap_or(0);
        let fulfilled = on_demand + spot;
        let activity_status = if fulfilled >= f64::from(total_target) {
            FLEET_ACTIVITY_STATUS_FULFILLED
        } else {
            FLEET_ACTIVITY_STATUS_PENDING_FULFILLMENT
        };
        if let Some(record) = self.fleets.get_mut(fleet_id) {
            record.fleet.fulfilled_capacity = Some(fulfilled);
            record.fleet.fulfilled_on_demand_capacity = Some(on_demand);
            record.fleet.activity_status = Some(activity_status.to_string());
        }
    }
}
