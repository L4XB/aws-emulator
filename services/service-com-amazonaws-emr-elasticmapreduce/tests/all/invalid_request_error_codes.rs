// SPDX-License-Identifier: CC0-1.0

//! The discriminator an Amazon EMR refusal carries on the session surface, on the instance
//! fleet surface, and on a value outside the band its member documents — end to end over
//! the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the
//! same bytes an SDK client sends.
//!
//! THE RULE: Amazon EMR funnels every bad request through one client error, whose
//! `ErrorCode` member ("the error code associated with the exception",
//! `smithy_query(query="shape", shape="InvalidRequestException")`) is the only non-prose
//! discriminator a client can branch on, so a refusal of a class Amazon EMR publishes a
//! code for carries that code wherever the service answers that class:
//!
//! * a resource IDENTIFIER the surface resolves nothing for is refused under that
//!   surface's malformed-identifier code — the session surface answers
//!   `MalformedSessionId`, the instance fleet surface `MalformedInstanceFleetId`, each
//!   beside its own sentence (the cluster surface's half of the same rule lives in
//!   `tests/all/cluster_id_refusal_code.rs`);
//! * a VALUE of an input member outside the band that member documents is refused under
//!   the generic input-parameter code `InvalidInputParameter`, whichever of the class's
//!   sentences it is told.
//!
//! A refusal of a class Amazon EMR publishes no code for — a step id it rejects as not
//! valid, a capacity no fleet can hold, a cluster on its way out — carries none, which is
//! what gives each code above its meaning; those rows are asserted here too.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::{
    MAX_DISTRIBUTED_STEP_CONCURRENCY_LEVEL, MAX_STEP_CONCURRENCY_LEVEL,
    MIN_STEP_CONCURRENCY_LEVEL,
};

use crate::cluster_sessions::{launch_request, ready_cluster};
use crate::job_flow_lifecycle::{
    assert_refused, at, kept_alive_request, Emr, INSTANCE_PROFILE, SERVICE_ROLE,
};
use crate::refusal_messages::message;
use crate::resource_tags::error_code;

/// The error identity every refusal below travels under: the client error these operations
/// model (`smithy_query(query="operation", operation="GetSession,ModifyInstanceFleet,
/// ModifyCluster")`).
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The discriminator the SESSION surface answers a session id it resolves no session for
/// with. Recorded behavior for the value.
const MALFORMED_SESSION_ID: &str = "MalformedSessionId";

/// The discriminator the INSTANCE FLEET surface answers a fleet id the named cluster
/// carries no fleet for with. Recorded behavior for the value.
const MALFORMED_INSTANCE_FLEET_ID: &str = "MalformedInstanceFleetId";

/// The generic discriminator a verdict on a VALUE the request carried travels under.
/// Recorded behavior for the value.
const INVALID_INPUT_PARAMETER: &str = "InvalidInputParameter";

/// How long a wait for a launched fleet to be listed may take before a case gives up: far
/// above every span this service owes a cluster, so a slow or loaded host delays a wait
/// rather than failing it.
const LISTING_DEADLINE: Duration = Duration::from_secs(90);

/// One look at the listing inside [`LISTING_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Assert one refusal: HTTP 400, the modelled client error, `expected` in `ErrorCode` and
/// `says` as the message beside it.
fn assert_code(case: &str, status: u16, payload: &Value, expected: &str, says: &str) {
    assert_refused(case, status, payload, INVALID_REQUEST_EXCEPTION);
    assert_eq!(
        error_code(payload).as_deref(),
        Some(expected),
        "case {case:?}: expected ErrorCode {expected}, got {:?} in {payload}",
        error_code(payload)
    );
    assert_eq!(
        message(case, payload),
        says,
        "case {case:?}: the surface's own sentence stands beside its code, got {payload}"
    );
}

/// Assert that a refusal of a class Amazon EMR publishes no code for carries none.
fn assert_no_code(case: &str, status: u16, payload: &Value) {
    assert_refused(case, status, payload, INVALID_REQUEST_EXCEPTION);
    assert_eq!(
        error_code(payload),
        None,
        "case {case:?}: this class carries no ErrorCode, got {:?} in {payload}",
        error_code(payload)
    );
}

/// One request per operation that resolves a `SessionId` through the modelled client
/// error, naming `session_id` on `cluster_id`.
///
/// Rows span the whole family rather than only the operation the divergence was seen on:
/// the session read, the session ENDPOINT read, and both tag operations, which resolve a
/// session under the `ClusterId` that scopes them.
///
/// `TerminateSession` is NOT a row: it is recorded answering a session id it resolves
/// nothing for through the request-validation envelope, which carries no `ErrorCode`
/// member at all (`tests/all/session_termination.rs`).
fn session_cases(cluster_id: &str, session_id: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "GetSession",
            json!({ "ClusterId": cluster_id, "SessionId": session_id }),
        ),
        (
            "GetSessionEndpoint",
            json!({ "ClusterId": cluster_id, "SessionId": session_id }),
        ),
        (
            "AddTags",
            json!({
                "ClusterId": cluster_id,
                "ResourceId": session_id,
                "Tags": [{ "Key": "stack", "Value": "Prod" }],
            }),
        ),
        (
            "RemoveTags",
            json!({ "ClusterId": cluster_id, "ResourceId": session_id, "TagKeys": ["stack"] }),
        ),
    ]
}

/// THE RULE on the session surface: every operation that resolves a session id answers the
/// session surface's discriminator beside the session sentence, for every form of id the
/// cluster carries no session under — while a session of that cluster EXISTS, so each
/// refusal is a lookup of persisted state rather than a blanket refusal of the surface.
#[tokio::test]
async fn every_unresolvable_session_id_is_refused_with_the_session_code() {
    let emr = Emr::new();
    let cluster_id = ready_cluster(
        &emr,
        "session codes",
        launch_request("session codes", Some(true)),
    )
    .await;
    let held = emr
        .ok("StartSession", json!({ "ClusterId": &cluster_id }))
        .await;
    let held_id = held["Id"]
        .as_str()
        .expect("StartSession answers an Id")
        .to_string();

    // Session ids of the form Amazon EMR mints that this cluster carries no session under:
    // one shaped like a real id, a short body, a long body, and the HELD id one character
    // off — so the refusal follows from the lookup rather than from the shape of the value.
    // A value that could name no session at all is refused on its SHAPE instead, through
    // the request-validation envelope (`tests/all/malformed_input_refusals.rs`), which has
    // no `ErrorCode` member to carry.
    let near_miss = format!("{held_id}X");
    let unresolvable = [
        "is-ZZZZZZZZZZZZZ",
        "is-1",
        "is-000000000000000000000000",
        near_miss.as_str(),
    ];

    for unknown in unresolvable {
        for (operation, body) in session_cases(&cluster_id, unknown) {
            let case = format!("{operation} with session id {unknown:?}");
            let (status, payload) = emr.call(operation, body).await;
            assert_code(
                &case,
                status,
                &payload,
                MALFORMED_SESSION_ID,
                &format!("Session id '{unknown}' is not valid."),
            );
        }
    }

    // The held session still reads back and is still taggable through the same two paths,
    // so every refusal above was a lookup: the code appears for the ids that resolve to
    // nothing and for no others.
    let read = emr
        .ok(
            "GetSession",
            json!({ "ClusterId": &cluster_id, "SessionId": &held_id }),
        )
        .await;
    assert_eq!(
        at(&read, &["Session", "Id"]).as_str(),
        Some(held_id.as_str()),
        "the held session must read back, got {read}"
    );
    assert_eq!(
        error_code(&read),
        None,
        "a served read carries no ErrorCode, got {read}"
    );
    emr.ok(
        "AddTags",
        json!({
            "ClusterId": &cluster_id,
            "ResourceId": &held_id,
            "Tags": [{ "Key": "stack", "Value": "Prod" }],
        }),
    )
    .await;

    // The same class reached from the other side: an id that names a session of ANOTHER
    // cluster is one the scoping cluster carries no session under, because the tag
    // operations resolve their `ResourceId` against that cluster alone.
    let plain = emr.run_job_flow(kept_alive_request("no sessions")).await;
    for (operation, body) in session_cases(&plain, &held_id) {
        if operation.starts_with("Get") {
            continue;
        }
        let case = format!("{operation} scoped to a cluster that holds no such session");
        let (status, payload) = emr.call(operation, body).await;
        assert_code(
            &case,
            status,
            &payload,
            MALFORMED_SESSION_ID,
            &format!("Session id '{held_id}' is not valid."),
        );
    }

    // THE OTHER HALF on this surface: a cluster whose launch enabled no session surface at
    // all is refused for the SURFACE rather than for an id, and that class is one Amazon
    // EMR publishes no code for — so `MalformedSessionId` means exactly one thing.
    for (operation, body) in [
        (
            "GetSessionEndpoint",
            json!({ "ClusterId": &plain, "SessionId": &held_id }),
        ),
        ("ListSessions", json!({ "ClusterId": &plain })),
    ] {
        let case = format!("{operation} on a cluster without the session surface");
        let (status, payload) = emr.call(operation, body).await;
        assert_no_code(&case, status, &payload);
    }
}

/// A `RunJobFlow` launching a primary and a CORE instance fleet, kept alive, so a resize
/// can be asked of a fleet the cluster really carries.
fn fleet_launch(name: &str) -> Value {
    json!({
        "Name": name,
        "ReleaseLabel": "emr-6.15.0",
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": {
            "KeepJobFlowAliveWhenNoSteps": true,
            "InstanceFleets": [
                {
                    "Name": "primary",
                    "InstanceFleetType": "MASTER",
                    "TargetOnDemandCapacity": 1,
                    "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge" }],
                },
                {
                    "Name": "core",
                    "InstanceFleetType": "CORE",
                    "TargetOnDemandCapacity": 2,
                    "InstanceTypeConfigs": [{ "InstanceType": "m5.xlarge" }],
                },
            ],
        },
    })
}

/// The id of the fleet named `name` on `cluster_id`, once the listing reports it.
///
/// The wait is on the CONDITION, with a deadline far above every span this service owes a
/// cluster, so a slow or loaded host delays the case rather than failing it.
async fn fleet_id(emr: &Emr, case: &str, cluster_id: &str, name: &str) -> String {
    let deadline = Instant::now() + LISTING_DEADLINE;
    loop {
        let listed = emr
            .ok("ListInstanceFleets", json!({ "ClusterId": cluster_id }))
            .await;
        let found = listed["InstanceFleets"].as_array().and_then(|fleets| {
            fleets
                .iter()
                .find(|fleet| fleet["Name"].as_str() == Some(name))
                .and_then(|fleet| fleet["Id"].as_str())
                .map(str::to_string)
        });
        if let Some(id) = found {
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the {name:?} fleet was never listed, last {listed}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE on the instance fleet surface: a resize naming a fleet the cluster carries
/// none of answers the fleet surface's discriminator beside the fleet sentence. Rows span
/// the forms of id a client sends — the form Amazon EMR mints, a bare prefix, the empty
/// string, a value of another form entirely, and the real fleet's id one character off —
/// while the cluster's own fleets stay reachable.
#[tokio::test]
async fn every_unresolvable_instance_fleet_id_is_refused_with_the_fleet_code() {
    let emr = Emr::new();
    let cluster_id = emr.run_job_flow(fleet_launch("fleet codes")).await;
    let core_id = fleet_id(&emr, "fleet codes", &cluster_id, "core").await;

    let near_miss = format!("{core_id}X");
    for unknown in [
        "if-ZZZZZZZZZZZZZ",
        "if-",
        "",
        "not-a-fleet-id",
        near_miss.as_str(),
    ] {
        let case = format!("ModifyInstanceFleet with fleet id {unknown:?}");
        let (status, payload) = emr
            .call(
                "ModifyInstanceFleet",
                json!({
                    "ClusterId": &cluster_id,
                    "InstanceFleet": {
                        "InstanceFleetId": unknown,
                        "TargetOnDemandCapacity": 3,
                    },
                }),
            )
            .await;
        assert_code(
            &case,
            status,
            &payload,
            MALFORMED_INSTANCE_FLEET_ID,
            &format!("Instance fleet id '{unknown}' is not valid."),
        );
    }

    // THE OTHER HALF: a capacity no fleet can be asked for is a class Amazon EMR publishes
    // no code for, even on the very fleet the rows above could not reach — so the fleet
    // code says "no such fleet" and nothing else.
    let case = "ModifyInstanceFleet with a negative target capacity";
    let (status, payload) = emr
        .call(
            "ModifyInstanceFleet",
            json!({
                "ClusterId": &cluster_id,
                "InstanceFleet": {
                    "InstanceFleetId": &core_id,
                    "TargetOnDemandCapacity": -1,
                },
            }),
        )
        .await;
    assert_no_code(case, status, &payload);

    // The real fleet is still resizable, so every refusal above was a lookup: the resize
    // reaches the fleet and `ListInstanceFleets` reports what it asked for.
    emr.ok(
        "ModifyInstanceFleet",
        json!({
            "ClusterId": &cluster_id,
            "InstanceFleet": { "InstanceFleetId": &core_id, "TargetOnDemandCapacity": 3 },
        }),
    )
    .await;
    let listed = emr
        .ok("ListInstanceFleets", json!({ "ClusterId": &cluster_id }))
        .await;
    let resized = listed["InstanceFleets"]
        .as_array()
        .and_then(|fleets| {
            fleets
                .iter()
                .find(|fleet| fleet["Id"].as_str() == Some(core_id.as_str()))
        })
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        resized["TargetOnDemandCapacity"].as_i64(),
        Some(3),
        "the resized fleet must report the capacity it was asked for, got {listed}"
    );
}

/// THE RULE on a value outside the band its member documents: both sentences
/// `ModifyCluster` words for a `StepConcurrencyLevel` it will not accept travel under the
/// generic input-parameter discriminator, so a client branching on the code reads one
/// class whichever sentence it is told.
///
/// Rows walk each published bound of both classes and one past it: the documented band is
/// "a minimum of 1 step and a maximum of 256 steps"
/// (`ModifyCluster$StepConcurrencyLevel` doc) and the highest level any step execution
/// mode runs is the service's `state::MAX_DISTRIBUTED_STEP_CONCURRENCY_LEVEL`.
#[tokio::test]
async fn a_step_concurrency_level_outside_its_band_carries_the_input_parameter_code() {
    let emr = Emr::new();
    let cluster_id = emr.run_job_flow(kept_alive_request("level codes")).await;

    let low = i64::from(MIN_STEP_CONCURRENCY_LEVEL);
    let high = i64::from(MAX_STEP_CONCURRENCY_LEVEL);
    let widest = i64::from(MAX_DISTRIBUTED_STEP_CONCURRENCY_LEVEL);
    // The bare sentence states no band at all; the other is that sentence extended with
    // the band clause, both figures being the band this service enforces.
    let bare = "Invalid step concurrency level.";
    let band = format!("{bare} Allowed level is from {low} to {high}");

    for (level, says) in [
        (low - 1, bare.to_string()),
        (-1, bare.to_string()),
        (i64::from(i32::MIN), bare.to_string()),
        (high + 1, band.clone()),
        (high + 2, band.clone()),
        (widest - 1, band.clone()),
        (widest, band.clone()),
        (widest + 1, bare.to_string()),
        (i64::from(i32::MAX), bare.to_string()),
    ] {
        let case = format!("ModifyCluster with StepConcurrencyLevel {level}");
        let (status, payload) = emr
            .call(
                "ModifyCluster",
                json!({ "ClusterId": &cluster_id, "StepConcurrencyLevel": level }),
            )
            .await;
        assert_code(&case, status, &payload, INVALID_INPUT_PARAMETER, &says);
    }

    // Both published bounds of the band are inside it: a level the cluster accepts is
    // served, carries no code, and reads back — so the code follows from the value rather
    // than from the member being present.
    for level in [low, high, (low + high) / 2] {
        let case = format!("ModifyCluster with StepConcurrencyLevel {level}");
        let answered = emr
            .ok(
                "ModifyCluster",
                json!({ "ClusterId": &cluster_id, "StepConcurrencyLevel": level }),
            )
            .await;
        assert_eq!(
            error_code(&answered),
            None,
            "case {case:?}: a served modification carries no ErrorCode, got {answered}"
        );
        let described = emr.describe_cluster(&cluster_id).await;
        assert_eq!(
            described["StepConcurrencyLevel"].as_i64(),
            Some(level),
            "case {case:?}: the stored level must read back, got {described}"
        );
    }
}
