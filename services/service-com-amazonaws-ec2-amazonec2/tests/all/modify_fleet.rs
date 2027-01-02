// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ModifyFleet`, driven over the wire the service actually speaks —
//! `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! The rules under test are:
//!
//! 1. a modification CHANGES THE STORED FLEET and the capacity it holds: "to scale up your EC2
//!    Fleet, increase its target capacity. The EC2 Fleet launches the additional Spot Instances
//!    according to the allocation strategy for the EC2 Fleet request", and "to scale down your
//!    EC2 Fleet, decrease its target capacity … You can request that the EC2 Fleet terminate
//!    Spot Instances until the size of the fleet no longer exceeds the new target capacity.
//!    Alternatively, you can request that the EC2 Fleet keep the fleet at its current size"
//!    (`ModifyFleet`) — so the instances the fleet ends up running, and the capacity it reports
//!    fulfilled, follow from the new target capacity and the excess-capacity policy, never from
//!    the call's own say-so;
//! 2. "while the EC2 Fleet is being modified, it is in the `modifying` state", which the fleet
//!    leaves for `active` on the clock — one `fleet-change` event for the modification that
//!    started (`modify_in_progress`) and one for the modification that completed
//!    (`modify_succeeded`), and an `instance-change` `termination_notified` event for each
//!    instance a scale-down terminated;
//! 3. the launch template configurations a modification names become the fleet's own, and the
//!    capacity it places next comes from the pools they describe;
//! 4. a request that names no modification, a fleet the account does not hold, a fleet of a type
//!    or in a state a modification does not run from, and a target capacity outside what the
//!    members admit are all REFUSED, `DryRun` performs nothing, and the fleet is left exactly as
//!    it was.
//!
//! Each table row is a distinct input along what those rules generalise over — which direction
//! the capacity moves, how many pools it moves over, what one instance of a pool provides, which
//! capacity type the target assigns, which excess-capacity policy is in force and which
//! unservable request is sent — so no row is the specification.

use std::collections::BTreeMap;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, EVENT_SUB_TYPE_MODIFY_IN_PROGRESS,
    EVENT_SUB_TYPE_MODIFY_SUCCEEDED, EVENT_SUB_TYPE_TERMINATION_NOTIFIED,
    FLEET_ACTIVITY_STATUS_FULFILLED, FLEET_ACTIVITY_STATUS_PENDING_FULFILLMENT,
    FLEET_EVENT_TYPE_FLEET_CHANGE, FLEET_EVENT_TYPE_INSTANCE_CHANGE,
    FLEET_EXCESS_CAPACITY_TERMINATION_POLICY_NO_TERMINATION, FLEET_STATE_ACTIVE,
    FLEET_STATE_MODIFYING, FLEET_TYPE_INSTANT, FLEET_TYPE_REQUEST,
    MAX_FLEET_TARGET_CAPACITY, SPOT_ALLOCATION_STRATEGY_DIVERSIFIED, UNSUPPORTED_OPERATION,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, indexed};
use super::rbin_retention_rules::poll_until;

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// A well-formed EC2 Fleet id no fleet of the account is stored under: the mint counts from
/// one, so a high counter value names nothing.
const UNKNOWN_FLEET_ID: &str = "fleet-0000ffff-0000-0000-0000-00000000ffff";

/// Something that is not an EC2 Fleet id at all.
const MALFORMED_FLEET_ID: &str = "fleet-not-an-id";

/// How close a reported capacity has to be to the expected one: the capacities here are whole
/// units of a pool's weight, so this only absorbs the representation of a sum of `f64`s.
const CAPACITY_TOLERANCE: f64 = 1e-9;

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// An AMI of the published catalog a fresh account can already see: read out of the service's
/// OWN state rather than written here, because a launch must name an image the account can
/// resolve.
fn image_id() -> String {
    Ec2State::default()
        .images
        .keys()
        .next()
        .cloned()
        .expect("a fresh account must publish at least one image")
}

/// Create one launch template naming `instance_type` and answer its `LaunchTemplateId`.
async fn launch_template(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
    instance_type: &str,
) -> String {
    let (status, body) = call(
        router,
        REGION,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            p("LaunchTemplateData.ImageId", image_id()),
            p("LaunchTemplateData.InstanceType", instance_type),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLaunchTemplate must succeed, got {status}: {body}"
    );
    element(&body, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: no launchTemplateId in {body}"))
}

/// One `ModifyFleet` call.
async fn modify(router: &MultiServiceRouter, params: &[(String, String)]) -> (u16, String) {
    call(router, REGION, "ModifyFleet", params).await
}

/// What a `DescribeFleets` reports about one fleet.
#[derive(Debug, Clone, PartialEq)]
struct Described {
    state: String,
    activity_status: String,
    total_target_capacity: i32,
    fulfilled_capacity: f64,
    excess_capacity_termination_policy: Option<String>,
    context: Option<String>,
    launch_template_ids: Vec<String>,
}

/// The one fleet `fleet_id` names, as a describe reports it.
async fn described(case: &str, router: &MultiServiceRouter, fleet_id: &str) -> Described {
    let (status, body) = call(
        router,
        REGION,
        "DescribeFleets",
        &indexed("FleetId", &[fleet_id]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeFleets must succeed, got {status}: {body}"
    );
    Described {
        state: element(&body, "fleetState").unwrap_or_default(),
        activity_status: element(&body, "activityStatus").unwrap_or_default(),
        total_target_capacity: element(&body, "totalTargetCapacity")
            .and_then(|value| value.parse().ok())
            .unwrap_or_default(),
        fulfilled_capacity: element(&body, "fulfilledCapacity")
            .and_then(|value| value.parse().ok())
            .unwrap_or_default(),
        excess_capacity_termination_policy: element(&body, "excessCapacityTerminationPolicy"),
        context: element(&body, "context"),
        launch_template_ids: elements(&body, "launchTemplateId"),
    }
}

/// The instance types `DescribeFleetInstances` reports for one fleet, counted by type — which
/// is WHICH POOL each instance the fleet is running was placed in, a pool being one instance
/// type in one zone.
async fn running_counts(
    case: &str,
    router: &MultiServiceRouter,
    fleet_id: &str,
) -> BTreeMap<String, usize> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeFleetInstances",
        &[p("FleetId", fleet_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeFleetInstances must succeed, got {status}: {body}"
    );
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for instance_type in elements(&body, "instanceType") {
        *counts.entry(instance_type).or_default() += 1;
    }
    counts
}

/// The `(eventType, eventSubType)` pairs of one fleet's whole stored history, in the order the
/// writers recorded them.
///
/// Read from the STATE rather than through `DescribeFleetHistory`, because an event of an EC2
/// Fleet "is delayed by up to 30 seconds before it can be described"
/// (`DescribeFleetHistory`): what this suite is about is the events the modification RECORDED,
/// not the span after which a report may carry them.
fn history_kinds(
    engine: &engine::InMemoryEngine,
    case: &str,
    fleet_id: &str,
) -> Vec<(String, String)> {
    let guard = engine.state::<Ec2State>();
    let store = guard.lock();
    let record = store
        .fleets
        .get(fleet_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the fleet {fleet_id}"));
    record
        .history
        .iter()
        .map(|event| {
            (
                event.event_type.to_string(),
                event.event_sub_type.to_string(),
            )
        })
        .collect()
}

/// How a row describes the fleet it modifies and the modification it sends.
struct Row {
    case: &'static str,
    /// The instance type and the weighted capacity of each pool the fleet is created with: one
    /// launch template override per entry.
    pools: &'static [(&'static str, &'static str)],
    /// Whether the fleet spreads its Spot capacity across every pool.
    diversified: bool,
    /// The fleet's first total target capacity.
    target_capacity: i32,
    /// The total target capacity the modification asks for.
    new_target_capacity: i32,
    /// The excess-capacity policy the modification names, if any.
    excess_capacity_termination_policy: Option<&'static str>,
    /// How many instances of each type the fleet must be running once the modification has
    /// settled.
    expected_counts: &'static [(&'static str, usize)],
    /// The capacity the fleet must then report fulfilled.
    expected_fulfilled: f64,
}

impl Row {
    fn expected_counts(&self) -> BTreeMap<String, usize> {
        self.expected_counts
            .iter()
            .map(|(instance_type, count)| ((*instance_type).to_string(), *count))
            .collect()
    }
}

/// The table rule 1 and rule 2 are asserted over: the rows differ in which direction the
/// capacity moves, how many pools it moves over, what one instance of a pool provides and which
/// excess-capacity policy is in force.
const ROWS: &[Row] = &[
    Row {
        case: "a scale-up over one pool",
        pools: &[("t3.micro", "1")],
        diversified: false,
        target_capacity: 1,
        new_target_capacity: 3,
        excess_capacity_termination_policy: None,
        expected_counts: &[("t3.micro", 3)],
        expected_fulfilled: 3.0,
    },
    Row {
        case: "a scale-up spread over two diversified pools",
        pools: &[("t3.small", "1"), ("c5.large", "1")],
        diversified: true,
        target_capacity: 2,
        new_target_capacity: 4,
        excess_capacity_termination_policy: None,
        expected_counts: &[("c5.large", 2), ("t3.small", 2)],
        expected_fulfilled: 4.0,
    },
    Row {
        case: "a scale-up over a pool whose instances provide two units each",
        pools: &[("m5.large", "2")],
        diversified: false,
        target_capacity: 2,
        new_target_capacity: 6,
        excess_capacity_termination_policy: None,
        expected_counts: &[("m5.large", 3)],
        expected_fulfilled: 6.0,
    },
    Row {
        case: "a scale-down that terminates the excess capacity",
        pools: &[("t3.micro", "1")],
        diversified: false,
        target_capacity: 3,
        new_target_capacity: 1,
        excess_capacity_termination_policy: None,
        expected_counts: &[("t3.micro", 1)],
        expected_fulfilled: 1.0,
    },
    Row {
        case: "a scale-down a no-termination policy keeps running",
        pools: &[("t3.micro", "1")],
        diversified: false,
        target_capacity: 3,
        new_target_capacity: 1,
        excess_capacity_termination_policy: Some(
            FLEET_EXCESS_CAPACITY_TERMINATION_POLICY_NO_TERMINATION,
        ),
        expected_counts: &[("t3.micro", 3)],
        expected_fulfilled: 3.0,
    },
    Row {
        case: "a modification that leaves the capacity where it is",
        pools: &[("t3.micro", "1")],
        diversified: false,
        target_capacity: 2,
        new_target_capacity: 2,
        excess_capacity_termination_policy: None,
        expected_counts: &[("t3.micro", 2)],
        expected_fulfilled: 2.0,
    },
    Row {
        case: "a scale-down to no capacity at all",
        pools: &[("t3.small", "1")],
        diversified: false,
        target_capacity: 2,
        new_target_capacity: 0,
        excess_capacity_termination_policy: None,
        expected_counts: &[],
        expected_fulfilled: 0.0,
    },
];

/// Create the `maintain` fleet one row modifies, and answer its `FleetId` beside the id of the
/// launch template its pools were drawn from.
async fn created_fleet(
    case: &str,
    router: &MultiServiceRouter,
    row: &Row,
    index: usize,
) -> (String, String) {
    let template_id = launch_template(
        case,
        router,
        &format!("modify-fleet-suite-{index}"),
        row.pools
            .first()
            .map(|(instance_type, _)| *instance_type)
            .unwrap_or("t3.micro"),
    )
    .await;
    let mut params: Params = vec![
        p(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
            template_id.clone(),
        ),
        // "You must specify a value, otherwise the request fails"
        // (`FleetLaunchTemplateSpecificationRequest$Version`).
        p(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
            "$Default",
        ),
        p(
            "TargetCapacitySpecification.TotalTargetCapacity",
            row.target_capacity.to_string(),
        ),
    ];
    for (pool, (instance_type, weight)) in row.pools.iter().enumerate() {
        let position = pool + 1;
        params.push(p(
            &format!("LaunchTemplateConfigs.1.Overrides.{position}.InstanceType"),
            *instance_type,
        ));
        params.push(p(
            &format!("LaunchTemplateConfigs.1.Overrides.{position}.WeightedCapacity"),
            *weight,
        ));
    }
    if row.diversified {
        params.push(p(
            "SpotOptions.AllocationStrategy",
            SPOT_ALLOCATION_STRATEGY_DIVERSIFIED,
        ));
    }
    let (status, body) = call(router, REGION, "CreateFleet", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateFleet must succeed, got {status}: {body}"
    );
    let fleet_id = element(&body, "fleetId")
        .unwrap_or_else(|| panic!("case {case:?}: no fleetId in {body}"));
    (fleet_id, template_id)
}

/// Rule 1 and rule 2: the capacity a modification leaves the fleet holding is the capacity the
/// new target capacity and the excess-capacity policy call for, and the fleet passes through
/// `modifying` on its way back to `active`, recording both halves of the modification.
#[tokio::test]
async fn a_modification_moves_the_fleet_to_the_capacity_the_new_target_calls_for() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator();
        let (fleet_id, _template_id) = created_fleet(case, &router, row, index).await;
        let probe_router = &router;
        let probe_fleet = fleet_id.as_str();

        // Wait for the CONDITION the fleet's first capacity being placed is — the instances it
        // launched are the ones a scale-down gives up — rather than for a span.
        let first_target = f64::from(row.target_capacity);
        poll_until(case, "the fleet's first capacity to be placed", || async move {
            let reported = described(case, probe_router, probe_fleet).await;
            reported.state == FLEET_STATE_ACTIVE && reported.fulfilled_capacity >= first_target
        })
        .await;

        let mut params: Params = vec![
            p("FleetId", fleet_id.clone()),
            p(
                "TargetCapacitySpecification.TotalTargetCapacity",
                row.new_target_capacity.to_string(),
            ),
        ];
        if let Some(policy) = row.excess_capacity_termination_policy {
            params.push(p("ExcessCapacityTerminationPolicy", policy));
        }
        let (status, body) = modify(&router, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ModifyFleet must succeed, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "return").as_deref(),
            Some("true"),
            "case {case:?}: ModifyFleet must answer return=true, got {body}"
        );

        // "While the EC2 Fleet is being modified, it is in the `modifying` state": the state the
        // call leaves the fleet in, before the clock returns it to `active`.
        let modifying = described(case, &router, &fleet_id).await;
        assert_eq!(
            modifying.state, FLEET_STATE_MODIFYING,
            "case {case:?}: the modified fleet must report {FLEET_STATE_MODIFYING}, got {modifying:?}"
        );
        assert_eq!(
            modifying.total_target_capacity, row.new_target_capacity,
            "case {case:?}: expected the new total target capacity {}, got {modifying:?}",
            row.new_target_capacity
        );

        // The fleet settles on the capacity the new target calls for: the instances it runs and
        // the capacity it reports fulfilled are the same answer, reached by the clock.
        let expected_counts = row.expected_counts();
        let expected = &expected_counts;
        let expected_fulfilled = row.expected_fulfilled;
        poll_until(case, "the modified fleet to report its new capacity", || async move {
            let reported = described(case, probe_router, probe_fleet).await;
            reported.state == FLEET_STATE_ACTIVE
                && (reported.fulfilled_capacity - expected_fulfilled).abs() < CAPACITY_TOLERANCE
                && running_counts(case, probe_router, probe_fleet).await == *expected
        })
        .await;

        let settled = described(case, &router, &fleet_id).await;
        assert_eq!(
            settled.activity_status, FLEET_ACTIVITY_STATUS_FULFILLED,
            "case {case:?}: a fleet holding its target capacity is \
             {FLEET_ACTIVITY_STATUS_FULFILLED}, got {settled:?}"
        );
        if let Some(policy) = row.excess_capacity_termination_policy {
            assert_eq!(
                settled.excess_capacity_termination_policy.as_deref(),
                Some(policy),
                "case {case:?}: expected the policy the modification named, got {settled:?}"
            );
        }

        // Both halves of the modification are events of the fleet's history, and each instance a
        // scale-down terminated is one more.
        let kinds = history_kinds(&engine, case, &fleet_id);
        for expected_event in [
            (
                FLEET_EVENT_TYPE_FLEET_CHANGE.to_string(),
                EVENT_SUB_TYPE_MODIFY_IN_PROGRESS.to_string(),
            ),
            (
                FLEET_EVENT_TYPE_FLEET_CHANGE.to_string(),
                EVENT_SUB_TYPE_MODIFY_SUCCEEDED.to_string(),
            ),
        ] {
            assert!(
                kinds.contains(&expected_event),
                "case {case:?}: expected the event {expected_event:?} in the fleet's history, \
                 got {kinds:?}"
            );
        }
        let terminations = kinds
            .iter()
            .filter(|(event_type, sub_type)| {
                event_type == FLEET_EVENT_TYPE_INSTANCE_CHANGE
                    && sub_type == EVENT_SUB_TYPE_TERMINATION_NOTIFIED
            })
            .count();
        let scaled_down = row.new_target_capacity < row.target_capacity
            && row.excess_capacity_termination_policy
                != Some(FLEET_EXCESS_CAPACITY_TERMINATION_POLICY_NO_TERMINATION);
        assert_eq!(
            terminations > 0,
            scaled_down,
            "case {case:?}: a scale-down that terminates its excess capacity records one \
             termination event per instance it gave up; got {terminations} in {kinds:?}"
        );
    }
}

/// Rule 3: "the launch template and overrides" a modification names become the fleet's own
/// configuration, and the capacity it places next is placed from the pools they describe.
#[tokio::test]
async fn the_launch_template_configurations_a_modification_names_become_the_fleets() {
    let case = "a modification that re-points the fleet at another launch template";
    let (router, _engine) = emulator();
    let row = &ROWS[0];
    let (fleet_id, first_template) = created_fleet(case, &router, row, ROWS.len()).await;
    let probe_router = &router;
    let probe_fleet = fleet_id.as_str();
    poll_until(case, "the fleet's first capacity to be placed", || async move {
        described(case, probe_router, probe_fleet)
            .await
            .fulfilled_capacity
            >= 1.0
    })
    .await;

    let second_template = launch_template(case, &router, "modify-fleet-suite-next", "c5.xlarge").await;
    let (status, body) = modify(
        &router,
        &[
            p("FleetId", fleet_id.clone()),
            // `ModifyFleetRequest$LaunchTemplateConfigs` is sent under the member's own wire
            // name, `LaunchTemplateConfig` (the model's `xmlName` for it).
            p(
                "LaunchTemplateConfig.1.LaunchTemplateSpecification.LaunchTemplateId",
                second_template.clone(),
            ),
            p(
                "LaunchTemplateConfig.1.LaunchTemplateSpecification.Version",
                "$Default",
            ),
            p("TargetCapacitySpecification.TotalTargetCapacity", "2"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ModifyFleet must succeed, got {status}: {body}"
    );

    // The fleet reports the configuration the modification named, and the instance it placed for
    // the extra unit of capacity comes from that template's own instance type — while the
    // instance the first configuration launched keeps running.
    let expected: BTreeMap<String, usize> = [("t3.micro".to_string(), 1), ("c5.xlarge".to_string(), 1)]
        .into_iter()
        .collect();
    poll_until(case, "the re-pointed fleet to settle", || async move {
        described(case, probe_router, probe_fleet).await.state == FLEET_STATE_ACTIVE
    })
    .await;
    let running = running_counts(case, &router, &fleet_id).await;
    assert_eq!(
        running, expected,
        "case {case:?}: expected the fleet to be running one instance of each pool it has \
         placed in, got {running:?}"
    );
    let settled = described(case, &router, &fleet_id).await;
    assert!(
        settled.launch_template_ids.contains(&second_template)
            && !settled.launch_template_ids.contains(&first_template),
        "case {case:?}: expected the fleet to report only the launch template {second_template}, \
         got {settled:?}"
    );
}

/// Which fleet a refusal row names.
enum Fleet {
    /// The `maintain` fleet the row created, which a modification does run on.
    Maintain,
    /// A fleet of another type, which it does not.
    OfType(&'static str),
    /// A well-formed id this account holds no fleet for.
    Unknown,
    /// Something that is not a fleet id at all.
    Malformed,
}

/// One refusal row: a request this operation cannot serve, and the code and sentence it is
/// refused with.
struct Refusal {
    case: &'static str,
    fleet: Fleet,
    /// The parameters sent beside the fleet id.
    params: fn() -> Params,
    expected_code: &'static str,
    /// A fragment the refusal's own sentence must carry.
    expected_message: &'static str,
}

/// The refusal table: each row is a different reason one `ModifyFleet` cannot be served.
const REFUSALS: &[Refusal] = &[
    Refusal {
        case: "a request that names no modification at all",
        fleet: Fleet::Maintain,
        params: Vec::new,
        expected_code: "MissingParameter",
        expected_message: "targetCapacitySpecification",
    },
    Refusal {
        case: "a negative total target capacity",
        fleet: Fleet::Maintain,
        params: || vec![p("TargetCapacitySpecification.TotalTargetCapacity", "-1")],
        expected_code: "InvalidParameterValue",
        expected_message: "totalTargetCapacity",
    },
    Refusal {
        case: "On-Demand and Spot capacities above the total",
        fleet: Fleet::Maintain,
        params: || {
            vec![
                p("TargetCapacitySpecification.TotalTargetCapacity", "2"),
                p("TargetCapacitySpecification.OnDemandTargetCapacity", "2"),
                p("TargetCapacitySpecification.SpotTargetCapacity", "1"),
            ]
        },
        expected_code: "InvalidParameterCombination",
        expected_message: "must not exceed totalTargetCapacity",
    },
    Refusal {
        case: "a target capacity measured in a unit nothing here counts",
        fleet: Fleet::Maintain,
        params: || {
            vec![
                p("TargetCapacitySpecification.TotalTargetCapacity", "2"),
                p("TargetCapacitySpecification.TargetCapacityUnitType", "vcpu"),
            ]
        },
        expected_code: "InvalidParameterCombination",
        expected_message: "targetCapacityUnitType",
    },
    Refusal {
        case: "a default capacity type drawn from a reservation",
        fleet: Fleet::Maintain,
        params: || {
            vec![
                p("TargetCapacitySpecification.TotalTargetCapacity", "2"),
                p(
                    "TargetCapacitySpecification.DefaultTargetCapacityType",
                    "capacity-block",
                ),
            ]
        },
        expected_code: UNSUPPORTED_OPERATION,
        expected_message: "defaultTargetCapacityType",
    },
    Refusal {
        case: "a total target capacity above what this emulator holds one fleet to",
        fleet: Fleet::Maintain,
        params: || {
            vec![p(
                "TargetCapacitySpecification.TotalTargetCapacity",
                (MAX_FLEET_TARGET_CAPACITY as i64 + 1).to_string(),
            )]
        },
        expected_code: "InvalidParameterValue",
        expected_message: "capacity units",
    },
    Refusal {
        case: "a Spot target capacity above that same ceiling",
        fleet: Fleet::Maintain,
        params: || {
            vec![
                p(
                    "TargetCapacitySpecification.TotalTargetCapacity",
                    i32::MAX.to_string(),
                ),
                p(
                    "TargetCapacitySpecification.SpotTargetCapacity",
                    i32::MAX.to_string(),
                ),
            ]
        },
        expected_code: "InvalidParameterValue",
        expected_message: "capacity units",
    },
    Refusal {
        case: "a fleet of type request, which holds no capacity to scale",
        fleet: Fleet::OfType(FLEET_TYPE_REQUEST),
        params: || vec![p("TargetCapacitySpecification.TotalTargetCapacity", "2")],
        expected_code: UNSUPPORTED_OPERATION,
        expected_message: "You can only modify an EC2 Fleet request of type maintain.",
    },
    Refusal {
        case: "a fleet of type instant, which places its capacity once",
        fleet: Fleet::OfType(FLEET_TYPE_INSTANT),
        params: || vec![p("TargetCapacitySpecification.TotalTargetCapacity", "2")],
        expected_code: UNSUPPORTED_OPERATION,
        expected_message: "You can only modify an EC2 Fleet request of type maintain.",
    },
    Refusal {
        case: "a well-formed fleet id the account holds no fleet for",
        fleet: Fleet::Unknown,
        params: || vec![p("TargetCapacitySpecification.TotalTargetCapacity", "2")],
        expected_code: "InvalidFleetId.NotFound",
        expected_message: UNKNOWN_FLEET_ID,
    },
    Refusal {
        case: "something that is not a fleet id at all",
        fleet: Fleet::Malformed,
        params: || vec![p("TargetCapacitySpecification.TotalTargetCapacity", "2")],
        expected_code: "InvalidFleetId.Malformed",
        expected_message: MALFORMED_FLEET_ID,
    },
];

/// Create one fleet of `fleet_type` over one pool of one unit, for a refusal row to name.
async fn refusal_fleet(case: &str, router: &MultiServiceRouter, fleet_type: Option<&str>) -> String {
    let template_id = launch_template(case, router, "modify-fleet-refusals", "t3.micro").await;
    let mut params: Params = vec![
        p(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
            template_id,
        ),
        p(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
            "$Default",
        ),
        p("TargetCapacitySpecification.TotalTargetCapacity", "1"),
    ];
    if let Some(fleet_type) = fleet_type {
        params.push(p("Type", fleet_type));
    }
    let (status, body) = call(router, REGION, "CreateFleet", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateFleet must succeed, got {status}: {body}"
    );
    element(&body, "fleetId").unwrap_or_else(|| panic!("case {case:?}: no fleetId in {body}"))
}

/// Rule 4: a request this operation cannot serve is refused with the code and sentence its
/// reason calls for, and the fleet it named is left exactly as a describe reported it.
#[tokio::test]
async fn an_unservable_modification_is_refused_and_changes_nothing() {
    for row in REFUSALS {
        let case = row.case;
        let (router, _engine) = emulator();
        let (fleet_id, named) = match row.fleet {
            Fleet::Maintain => {
                let fleet_id = refusal_fleet(case, &router, None).await;
                (Some(fleet_id.clone()), fleet_id)
            }
            Fleet::OfType(fleet_type) => {
                let fleet_id = refusal_fleet(case, &router, Some(fleet_type)).await;
                (Some(fleet_id.clone()), fleet_id)
            }
            Fleet::Unknown => (None, UNKNOWN_FLEET_ID.to_string()),
            Fleet::Malformed => (None, MALFORMED_FLEET_ID.to_string()),
        };
        let before = match fleet_id.as_deref() {
            Some(fleet_id) => Some(described(case, &router, fleet_id).await),
            None => None,
        };

        let mut params: Params = vec![p("FleetId", named.clone())];
        params.extend((row.params)());
        let (status, body) = modify(&router, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            row.expected_code,
            "case {case:?}: expected {}, got {body}",
            row.expected_code
        );
        let message = error_message(&body);
        assert!(
            message.contains(row.expected_message),
            "case {case:?}: expected a sentence carrying {:?}, got {message:?}",
            row.expected_message
        );
        if let (Some(fleet_id), Some(before)) = (fleet_id, before) {
            let after = described(case, &router, &fleet_id).await;
            assert_eq!(
                after.total_target_capacity, before.total_target_capacity,
                "case {case:?}: a refused modification must leave the fleet as it was, \
                 got {after:?} after {before:?}"
            );
            assert_ne!(
                after.state, FLEET_STATE_MODIFYING,
                "case {case:?}: a refused modification must not put the fleet in \
                 {FLEET_STATE_MODIFYING}, got {after:?}"
            );
        }
    }
}

/// Rule 4: `DryRun` answers `DryRunOperation` for a request that would otherwise have
/// succeeded, and performs nothing — neither the state move nor the capacity.
#[tokio::test]
async fn a_dry_run_performs_nothing() {
    let case = "a dry run of a modification that would have scaled the fleet up";
    let (router, _engine) = emulator();
    let fleet_id = refusal_fleet(case, &router, None).await;
    let probe_router = &router;
    let probe_fleet = fleet_id.as_str();
    poll_until(case, "the fleet's first capacity to be placed", || async move {
        described(case, probe_router, probe_fleet)
            .await
            .fulfilled_capacity
            >= 1.0
    })
    .await;
    let before = described(case, &router, &fleet_id).await;
    let running_before = running_counts(case, &router, &fleet_id).await;

    let (status, body) = modify(
        &router,
        &[
            p("FleetId", fleet_id.clone()),
            p("TargetCapacitySpecification.TotalTargetCapacity", "4"),
            p("DryRun", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 412,
        "case {case:?}: expected HTTP 412 for a dry run, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "DryRunOperation",
        "case {case:?}: expected DryRunOperation, got {body}"
    );
    let after = described(case, &router, &fleet_id).await;
    assert_eq!(
        after, before,
        "case {case:?}: a dry run must leave the fleet exactly as it was"
    );
    assert_eq!(
        running_counts(case, &router, &fleet_id).await,
        running_before,
        "case {case:?}: a dry run must launch nothing"
    );
}

/// A fleet that has been DELETED is in no state a modification runs from: the refusal names the
/// `FleetStateCode` the store holds for it, which is the state the caller has to change.
#[tokio::test]
async fn a_deleted_fleet_is_not_modifiable() {
    let case = "a modification of a fleet whose deletion has been asked for";
    let (router, _engine) = emulator();
    let fleet_id = refusal_fleet(case, &router, None).await;
    let (status, body) = call(
        &router,
        REGION,
        "DeleteFleets",
        &[
            p("FleetId.1", fleet_id.clone()),
            p("TerminateInstances", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteFleets must succeed, got {status}: {body}"
    );

    let (status, body) = modify(
        &router,
        &[
            p("FleetId", fleet_id.clone()),
            p("TargetCapacitySpecification.TotalTargetCapacity", "2"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "FleetNotInModifiableState",
        "case {case:?}: expected FleetNotInModifiableState, got {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message,
        format!("Fleet Request: {fleet_id} is not in a modifiable state."),
        "case {case:?}: expected the sentence naming the fleet, got {message:?}"
    );
}

/// The ceiling this store holds one fleet's capacity to is a BOUND, not a wall: the capacity AT
/// the ceiling is accepted, and the fleet places what this emulator has room for and keeps
/// reporting its capacity as not yet fulfilled — which is what AWS reports for a fleet below its
/// target. The refusal table above covers the values past it.
#[tokio::test]
async fn the_capacity_at_the_published_ceiling_is_accepted() {
    let case = "a target capacity exactly at the ceiling";
    let (router, _engine) = emulator();
    let fleet_id = refusal_fleet(case, &router, None).await;

    let (status, body) = modify(
        &router,
        &[
            p("FleetId", fleet_id.clone()),
            p(
                "TargetCapacitySpecification.TotalTargetCapacity",
                MAX_FLEET_TARGET_CAPACITY.to_string(),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the capacity at the ceiling must be accepted, got {status}: {body}"
    );
    let probe_router = &router;
    let probe_fleet = fleet_id.as_str();
    poll_until(case, "the fleet asked for the ceiling to settle", || async move {
        described(case, probe_router, probe_fleet).await.state == FLEET_STATE_ACTIVE
    })
    .await;
    let settled = described(case, &router, &fleet_id).await;
    assert_eq!(
        settled.total_target_capacity, MAX_FLEET_TARGET_CAPACITY,
        "case {case:?}: expected the fleet to report the capacity it was asked for, got {settled:?}"
    );
    assert_eq!(
        settled.activity_status, FLEET_ACTIVITY_STATUS_PENDING_FULFILLMENT,
        "case {case:?}: a fleet below its target capacity is \
         {FLEET_ACTIVITY_STATUS_PENDING_FULFILLMENT}, got {settled:?}"
    );
    assert!(
        settled.fulfilled_capacity > 0.0
            && settled.fulfilled_capacity < f64::from(MAX_FLEET_TARGET_CAPACITY),
        "case {case:?}: expected the fleet to report the capacity it could place, got {settled:?}"
    );
}

/// The `Context` member — "Reserved" (`ModifyFleetRequest$Context`) — is carried onto the stored
/// fleet, so nothing a caller sent is dropped and a describe reports exactly what the
/// modification set.
#[tokio::test]
async fn the_context_a_modification_names_round_trips_through_the_describe() {
    let case = "a modification that names only a context";
    let (router, _engine) = emulator();
    let fleet_id = refusal_fleet(case, &router, None).await;
    let before = described(case, &router, &fleet_id).await;
    assert_eq!(
        before.context, None,
        "case {case:?}: a fleet created without a context reports none, got {before:?}"
    );

    let (status, body) = modify(
        &router,
        &[p("FleetId", fleet_id.clone()), p("Context", "reserved-context")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ModifyFleet must succeed, got {status}: {body}"
    );
    let probe_router = &router;
    let probe_fleet = fleet_id.as_str();
    poll_until(case, "the modified fleet to report the context", || async move {
        described(case, probe_router, probe_fleet).await.context.as_deref()
            == Some("reserved-context")
    })
    .await;
    let after = described(case, &router, &fleet_id).await;
    assert_eq!(
        after.total_target_capacity, before.total_target_capacity,
        "case {case:?}: a modification that names only a context leaves the capacity alone, \
         got {after:?}"
    );
}
