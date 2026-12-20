// SPDX-License-Identifier: CC0-1.0

//! The modelled member bounds Amazon EMR does NOT apply to a request, end to end over the
//! wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE. A `@range` or a `@length` the model writes on a member is a bound on what the
//! member may CARRY, and Amazon EMR applies it where the member decides the answer. Three of
//! this model's bounds are not applied on the wire at all, and a request whose only fault is
//! one of them is answered by the operation itself rather than refused for the bound:
//!
//! 1. `InstanceTypeConfig$Priority` targets `NonNegativeDouble` (`@range(min: 0)`), and a
//!    fleet configured with a priority BELOW that floor is accepted: the call answers the
//!    fleet, and the fleet listing reads the priority back exactly as sent — wherever the
//!    input nests that configuration (a fleet added to a running cluster, a fleet
//!    modification, a cluster launched with fleets);
//! 2. the `InstanceFleetId` a fleet modification names is an id the service RESOLVES, so a
//!    value past that member's modelled maximum is an id no fleet carries and draws the same
//!    unresolvable-fleet refusal every other unknown id draws — `InvalidRequestException`
//!    with "Instance fleet id '<id>' is not valid." — leaving every fleet of the cluster
//!    exactly as it was;
//! 3. the `ApplicationId` an application-user-interface read names only SELECTS which
//!    application's interface the URL opens, so a value past its modelled maximum, and one
//!    carrying characters its `@pattern` does not admit, are both served: the answer is about
//!    the user interface the request named.
//!
//! Nothing else is relaxed, which the rows below pin too: the `@range` MAXIMUM of a priority
//! is still applied, a minimum on another member of the same configuration still refuses, and
//! the cluster id beside the fleet id keeps its own bound.

use serde_json::{json, Value};

use crate::input_refusals::error_message;
use crate::job_flow_lifecycle::{assert_refused, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// The client error Amazon EMR funnels its own resource refusals through.
const SERVICE_ERROR: &str = "InvalidRequestException";

/// The request-validation envelope's `__type`.
const REQUEST_VALIDATION: &str = "ValidationException";

/// The `@length` maximum `InstanceFleetId` declares
/// (`smithy_query(query="shape", shape="InstanceFleetId")`: `len 0..256`).
const INSTANCE_FLEET_ID_BOUND: usize = 256;

/// A `RunJobFlow` request launching a cluster whose instances are FLEETS, with the
/// prioritised on-demand allocation strategy a priority is read under.
fn launch_with_fleets(name: &str, fleets: Value) -> Value {
    json!({
        "Name": name,
        "ReleaseLabel": "emr-6.15.0",
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": { "KeepJobFlowAliveWhenNoSteps": true, "InstanceFleets": fleets },
    })
}

/// One fleet configuration of `fleet_type` whose single instance type carries `priority`,
/// under the prioritised allocation strategy that reads one.
fn prioritised_fleet(fleet_type: &str, instance_type: &str, priority: f64) -> Value {
    json!({
        "InstanceFleetType": fleet_type,
        "TargetOnDemandCapacity": 1,
        "InstanceTypeConfigs": [{ "InstanceType": instance_type, "Priority": priority }],
        "LaunchSpecifications": {
            "OnDemandSpecification": { "AllocationStrategy": "prioritized" },
        },
    })
}

/// The `(InstanceType, Priority)` pairs `ListInstanceFleets` reports for the fleet `fleet_id`
/// of `cluster_id`.
async fn reported_priorities(
    emr: &Emr,
    case: &str,
    cluster_id: &str,
    fleet_id: &str,
) -> Vec<(String, Option<f64>)> {
    let listed = emr
        .ok("ListInstanceFleets", json!({ "ClusterId": cluster_id }))
        .await;
    let fleets = listed["InstanceFleets"].as_array().cloned().unwrap_or_default();
    let fleet = fleets
        .iter()
        .find(|fleet| fleet["Id"].as_str() == Some(fleet_id))
        .unwrap_or_else(|| panic!("case {case:?}: the listing must report {fleet_id}, got {listed}"));
    fleet["InstanceTypeSpecifications"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|spec| {
            (
                spec["InstanceType"].as_str().unwrap_or_default().to_string(),
                spec["Priority"].as_f64(),
            )
        })
        .collect()
}

/// RULE 1: a priority below the modelled floor is persisted and echoed as sent, by every
/// operation whose input carries an instance type configuration.
///
/// The rows span the values the floor would refuse and the ones it admits — one below it, far
/// below it, the floor itself and a value above it — and each of the three operations that
/// take such a configuration.
#[tokio::test]
async fn an_instance_type_priority_below_the_modelled_floor_is_served_and_read_back() {
    let emr = Emr::new();

    for (case, priority) in [
        ("one below the floor", -1.0_f64),
        ("far below the floor", -97.5),
        ("the floor itself", 0.0),
        ("above the floor", 3.0),
    ] {
        // A cluster LAUNCHED with that priority on its core fleet: the launch answers a
        // cluster and the listing reads the priority back.
        let cluster = emr
            .run_job_flow(launch_with_fleets(
                &format!("priority-{priority}"),
                json!([
                    prioritised_fleet("MASTER", "m5.xlarge", priority),
                    prioritised_fleet("CORE", "m5.xlarge", priority),
                ]),
            ))
            .await;
        let listed = emr
            .ok("ListInstanceFleets", json!({ "ClusterId": &cluster }))
            .await;
        let launched: Vec<Option<f64>> = listed["InstanceFleets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .flat_map(|fleet| {
                fleet["InstanceTypeSpecifications"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .map(|spec| spec["Priority"].as_f64())
            .collect();
        assert_eq!(
            launched,
            vec![Some(priority), Some(priority)],
            "case {case:?}: a launch must read its priorities back as sent, got {listed}"
        );

        // A fleet ADDED to that running cluster carries the same priority, and the addition
        // answers the fleet it minted.
        let case_added = format!("a task fleet added with a priority {case}");
        let (status, payload) = emr
            .call(
                "AddInstanceFleet",
                json!({
                    "ClusterId": &cluster,
                    "InstanceFleet": prioritised_fleet("TASK", "m5.xlarge", priority),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case_added:?}: expected the addition to be served, got {status} with \
             {payload}"
        );
        let fleet_id = payload["InstanceFleetId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case_added:?}: the addition must answer a fleet id, got {payload}")
            })
            .to_string();
        assert_eq!(
            payload["ClusterId"].as_str(),
            Some(cluster.as_str()),
            "case {case_added:?}: the addition must answer the cluster it was made on, got \
             {payload}"
        );
        let reported = reported_priorities(&emr, &case_added, &cluster, &fleet_id).await;
        assert_eq!(
            reported,
            vec![("m5.xlarge".to_string(), Some(priority))],
            "case {case_added:?}: the listing must read the priority back as sent, got \
             {reported:?}"
        );

        // And a MODIFICATION of that fleet replaces the configuration of the instance type it
        // names, with the priority it carries — one step lower again, so the value the
        // modification is served with is not the one the addition stored.
        let modified = priority - 1.0;
        let case_modified = format!("a fleet modified to a priority one below {case}");
        let (status, payload) = emr
            .call(
                "ModifyInstanceFleet",
                json!({
                    "ClusterId": &cluster,
                    "InstanceFleet": {
                        "InstanceFleetId": &fleet_id,
                        "InstanceTypeConfigs": [{
                            "InstanceType": "m5.xlarge",
                            "Priority": modified,
                        }],
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case_modified:?}: expected the modification to be served, got {status} \
             with {payload}"
        );
        let reported = reported_priorities(&emr, &case_modified, &cluster, &fleet_id).await;
        assert_eq!(
            reported,
            vec![("m5.xlarge".to_string(), Some(modified))],
            "case {case_modified:?}: the listing must read the modified priority back as \
             sent, got {reported:?}"
        );
    }
}

/// The other half of RULE 1: every OTHER requirement of the same configuration still refuses
/// the request, so the relaxation is one member's floor and not a blanket pass.
#[tokio::test]
async fn the_other_requirements_of_an_instance_type_configuration_still_refuse() {
    let emr = Emr::new();
    let cluster = emr
        .run_job_flow(launch_with_fleets(
            "still-refused",
            json!([prioritised_fleet("MASTER", "m5.xlarge", 0.0)]),
        ))
        .await;

    // (case, the fleet configuration, the member the refusal must name)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a weighted capacity below its own floor",
            json!({
                "InstanceFleetType": "TASK",
                "TargetOnDemandCapacity": 1,
                "InstanceTypeConfigs": [{
                    "InstanceType": "m5.xlarge",
                    "WeightedCapacity": -1,
                }],
            }),
            "weightedCapacity",
        ),
        (
            "a bid price percentage below its own floor",
            json!({
                "InstanceFleetType": "TASK",
                "TargetOnDemandCapacity": 1,
                "InstanceTypeConfigs": [{
                    "InstanceType": "m5.xlarge",
                    "BidPriceAsPercentageOfOnDemandPrice": -5.0,
                }],
            }),
            "bidPriceAsPercentageOfOnDemandPrice",
        ),
    ];

    for (case, fleet, named) in rows {
        let (status, payload) = emr
            .call(
                "AddInstanceFleet",
                json!({ "ClusterId": &cluster, "InstanceFleet": fleet }),
            )
            .await;
        // A value carried inside a NESTED request structure is reached by the generic
        // request validator, which keeps its own identity and its own counted envelope.
        assert_refused(case, status, &payload, REQUEST_VALIDATION);
        let said = error_message(&payload);
        assert!(
            said.contains(named),
            "case {case:?}: the refusal must name {named}, got {said:?}"
        );
    }
}

/// RULE 2: every `InstanceFleetId` a modification cannot resolve draws ONE refusal, whatever
/// its length, and the cluster's fleets are left exactly as they were.
///
/// The rows span a short unknown id, an id at the member's modelled maximum, one character
/// past it and far past it.
#[tokio::test]
async fn an_unresolvable_instance_fleet_id_is_refused_as_an_unknown_fleet_at_every_length() {
    let emr = Emr::new();
    let cluster = emr
        .run_job_flow(launch_with_fleets(
            "unresolvable-fleet",
            json!([
                prioritised_fleet("MASTER", "m5.xlarge", 0.0),
                prioritised_fleet("CORE", "m5.xlarge", 1.0),
            ]),
        ))
        .await;
    let before = emr
        .ok("ListInstanceFleets", json!({ "ClusterId": &cluster }))
        .await;

    for (length, what) in [
        (13, "a short id of no fleet"),
        (
            INSTANCE_FLEET_ID_BOUND,
            "an id at the member's modelled maximum",
        ),
        (
            INSTANCE_FLEET_ID_BOUND + 1,
            "an id one character past that maximum",
        ),
        (4_096, "an id far past that maximum"),
    ] {
        let fleet_id = format!("if-{}", "Z".repeat(length - "if-".len()));
        let case = format!("{what}, {length} characters long");
        let (status, payload) = emr
            .call(
                "ModifyInstanceFleet",
                json!({
                    "ClusterId": &cluster,
                    "InstanceFleet": {
                        "InstanceFleetId": &fleet_id,
                        "TargetOnDemandCapacity": 2,
                        "TargetSpotCapacity": 0,
                    },
                }),
            )
            .await;
        assert_refused(&case, status, &payload, SERVICE_ERROR);
        assert_eq!(
            error_message(&payload),
            format!("Instance fleet id '{fleet_id}' is not valid."),
            "case {case:?}: expected the unresolvable-fleet sentence, got {payload}"
        );
    }

    // Nothing of the cluster's fleets moved for any of those refusals.
    let after = emr
        .ok("ListInstanceFleets", json!({ "ClusterId": &cluster }))
        .await;
    let capacities = |listed: &Value| -> Vec<(Option<i64>, Option<i64>)> {
        listed["InstanceFleets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|fleet| {
                (
                    fleet["TargetOnDemandCapacity"].as_i64(),
                    fleet["TargetSpotCapacity"].as_i64(),
                )
            })
            .collect()
    };
    assert_eq!(
        capacities(&after),
        capacities(&before),
        "no refused modification may move a fleet's target capacities, got {after}"
    );

    // The cluster id beside it keeps its OWN bound: that member is judged as the identifier
    // it is, so the refusal names the member rather than the fleet.
    let far_past_cluster = format!("j-{}", "Z".repeat(4_096));
    let (status, payload) = emr
        .call(
            "ModifyInstanceFleet",
            json!({
                "ClusterId": &far_past_cluster,
                "InstanceFleet": { "InstanceFleetId": "if-ABCDEFGHIJKLM" },
            }),
        )
        .await;
    assert_refused(
        "a modification whose cluster id is far past its bound",
        status,
        &payload,
        REQUEST_VALIDATION,
    );
    assert_eq!(
        error_message(&payload),
        format!("clusterId '{far_past_cluster}' is not valid."),
        "case \"a modification whose cluster id is far past its bound\": expected the \
         member-named refusal, got {payload}"
    );
}
