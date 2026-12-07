// SPDX-License-Identifier: CC0-1.0

//! The elastic capacity a location reports is a projection of the location's STORED
//! configuration, so only a call that configures that location's capacity moves it.
//!
//! THE RULE (`smithy_query(query="shape", shape="LocationState")` for the members,
//! `shape="LocationConfiguration"` for the settings): `LocationState::OnDemandCapacity`
//! reports the ELASTIC capacity of the location — everything it may hold above the
//! always-on capacity that "is allocated to you and is never released back to the
//! service", i.e. capacity the service "can allocate in response to stream requests, and
//! then de-allocate when the session has terminated" — whichever of the two spellings of
//! that one elastic setting its configuration carried (`LocationConfiguration::OnDemandCapacity`
//! is `@deprecated` "in favor of explicit MaximumCapacity values" and "cannot be used with
//! MaximumCapacity ... in the same location configuration"), while `MaximumCapacity` and
//! `TargetIdleCapacity` report the setting of their own name.
//!
//! `location_state_capacity_members` pins that rule over the configurations a create may
//! carry and `location_state_on_demand_headroom` over the moves an update makes to them.
//! This suite adds the dimension neither spans: the capacity echo is held in state, so it
//! survives every call that changes the group SOMEWHERE ELSE. One group holds three
//! locations, one per configuration kind, and the rows below are asserted again after each
//! change that names no capacity at all — an application associated, the default
//! application moved, an application disassociated, the group tagged and untagged, a
//! sibling location released, and a plain second read. A projection that recomputed the
//! member from the group's roll-up, from the call's own request, or that dropped the stored
//! setting on an unrelated write, diverges here.
//!
//! The row shape, the member list, the group reader and the assertion come from
//! [`crate::location_state_capacity_members`], so there is one harness for the rule rather
//! than a second copy of it. Every assertion reads a RESPONSE BODY, and every wait polls
//! for the CONDITION the next call needs, never for a span.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::application_read_projection::{poll_until, stream_group_fully_active};
use crate::location_state_capacity_members::{
    assert_members, name_of, named_state, read_group, Row,
};
use crate::stream_group_capacity::group_with_locations;
use crate::stream_workflow::{as_label, call, emulator, ready_application, REGION};

/// The three locations of the group, one per configuration kind: the elastic capacity
/// named under the member that deprecates the other, the same bound under an always-on
/// floor that reaches it, and the deprecated member over a floor of its own.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the maximum alone: all of it is elastic",
            configuration: json!({"LocationName": REGION, "MaximumCapacity": 2}),
            reported: BTreeMap::from([
                ("AlwaysOnCapacity", 2),
                ("OnDemandCapacity", 2),
                ("MaximumCapacity", 2),
            ]),
        },
        Row {
            case: "an always-on floor that reaches the maximum over it: nothing is elastic",
            configuration: json!({
                "LocationName": "us-east-1",
                "AlwaysOnCapacity": 2,
                "MaximumCapacity": 2,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 2), ("MaximumCapacity", 2)]),
        },
        Row {
            case: "the deprecated spelling over an always-on floor",
            configuration: json!({
                "LocationName": "eu-west-1",
                "AlwaysOnCapacity": 1,
                "OnDemandCapacity": 3,
            }),
            reported: BTreeMap::from([("AlwaysOnCapacity", 1), ("OnDemandCapacity", 3)]),
        },
    ]
}

/// Assert every row of `rows` reports exactly the capacities it stores, in `body`.
fn assert_every_location(body: &Value, rows: &[Row], read: &str) {
    for row in rows {
        assert_members(
            &named_state(&body["LocationStates"], name_of(row), row.case),
            row,
            read,
        );
    }
}

/// The reported state of the location named `name`, or `None` when the group no longer
/// holds it — which is what a released location becomes once the clock has released its
/// capacity.
fn optional_state(states: &Value, name: &str) -> Option<Value> {
    states
        .as_array()
        .into_iter()
        .flatten()
        .find(|state| state["LocationName"] == json!(name))
        .cloned()
}

#[tokio::test]
async fn a_change_elsewhere_in_the_group_leaves_every_location_capacity_echo() {
    let router = emulator();
    let (_, default_arn) = ready_application(&router, "elastic-persistence-default").await;
    let (promoted_id, _) = ready_application(&router, "elastic-persistence-promoted").await;
    let (churned_id, _) = ready_application(&router, "elastic-persistence-churned").await;

    let rows = rows();
    let (group_id, group_arn, created) = group_with_locations(
        &router,
        "elastic-persistence",
        &default_arn,
        std::slice::from_ref(&rows[0].configuration),
    )
    .await;
    assert_members(
        &named_state(&created["LocationStates"], REGION, rows[0].case),
        &rows[0],
        "the create",
    );

    // The other two locations join the group: "To add a new location and specify its
    // capacity, call AddStreamGroupLocations."
    stream_group_fully_active(&router, &group_id, "the group before the locations join").await;
    let joining: Vec<Value> = rows[1..]
        .iter()
        .map(|row| row.configuration.clone())
        .collect();
    let (status, added) = call(
        &router,
        "POST",
        &format!("/streamgroups/{group_id}/locations"),
        Some(json!({"LocationConfigurations": joining})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the locations joining the group\": expected AddStreamGroupLocations 200, \
         got {status} {added}"
    );
    for row in &rows[1..] {
        assert_members(
            &named_state(&added["Locations"], name_of(row), row.case),
            row,
            "the add",
        );
    }
    let active = stream_group_fully_active(&router, &group_id, "every location ACTIVE").await;
    assert_every_location(&active, &rows, "a read once every location is ACTIVE");

    // ---- an application associated with the group ----
    let (status, associated) = call(
        &router,
        "POST",
        &format!("/streamgroups/{group_id}/associations"),
        Some(json!({"ApplicationIdentifiers": [promoted_id.clone(), churned_id.clone()]})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"applications associated\": expected AssociateApplications 200, \
         got {status} {associated}"
    );
    assert_every_location(
        &read_group(&router, &group_id, "a read after AssociateApplications").await,
        &rows,
        "a read after AssociateApplications",
    );

    // ---- the default application moved, by a request that names no capacity ----
    stream_group_fully_active(&router, &group_id, "the group before the update").await;
    let (status, updated) = call(
        &router,
        "PATCH",
        &format!("/streamgroups/{group_id}"),
        Some(json!({"DefaultApplicationIdentifier": promoted_id})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the default application moved\": expected UpdateStreamGroup 200, \
         got {status} {updated}"
    );
    // "If the request is successful, Amazon GameLift Streams returns the complete updated
    // metadata for the stream group", so the update's own reply carries the same echo.
    assert_every_location(&updated, &rows, "the reply of the update");
    assert_every_location(
        &read_group(&router, &group_id, "a read after UpdateStreamGroup").await,
        &rows,
        "a read after UpdateStreamGroup",
    );

    // ---- an application disassociated from the group ----
    let (status, disassociated) = call(
        &router,
        "POST",
        &format!("/streamgroups/{group_id}/disassociations"),
        Some(json!({"ApplicationIdentifiers": [churned_id]})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an application disassociated\": expected DisassociateApplications 200, \
         got {status} {disassociated}"
    );
    assert_every_location(
        &read_group(&router, &group_id, "a read after DisassociateApplications").await,
        &rows,
        "a read after DisassociateApplications",
    );

    // ---- the group tagged, then untagged ----
    let (status, tagged) = call(
        &router,
        "POST",
        &format!("/tags/{}", as_label(&group_arn)),
        Some(json!({"Tags": {"owner": "capacity-echo"}})),
    )
    .await;
    assert_eq!(
        status, 204,
        "case \"the group tagged\": expected TagResource 204, got {status} {tagged}"
    );
    assert_every_location(
        &read_group(&router, &group_id, "a read after TagResource").await,
        &rows,
        "a read after TagResource",
    );
    let (status, untagged) = call(
        &router,
        "DELETE",
        &format!("/tags/{}?tagKeys=owner", as_label(&group_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "case \"the group untagged\": expected UntagResource 204, got {status} {untagged}"
    );
    assert_every_location(
        &read_group(&router, &group_id, "a read after UntagResource").await,
        &rows,
        "a read after UntagResource",
    );

    // ---- a plain second read: a read reports the configuration, it does not consume it ----
    assert_every_location(
        &read_group(&router, &group_id, "a second read").await,
        &rows,
        "a second read",
    );

    // ---- one location released, leaving the locations beside it alone ----
    let released = name_of(&rows[2]).to_string();
    stream_group_fully_active(&router, &group_id, "the group before the location is released").await;
    let (status, removal) = call(
        &router,
        "DELETE",
        &format!("/streamgroups/{group_id}/locations?locations={released}"),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "case \"a location released\": expected RemoveStreamGroupLocations 204, \
         got {status} {removal}"
    );
    // "REMOVING: Amazon GameLift Streams is working to remove this location": while the
    // group still reports it, it is REMOVING and still reports the capacity its
    // configuration asked for. Read rather than polled for that status: the clock is owed
    // the release from the call above, so waiting for `REMOVING` would be racing it.
    let releasing = read_group(&router, &group_id, "a read while the location is released").await;
    if let Some(state) = optional_state(&releasing["LocationStates"], &released) {
        assert_eq!(
            state["Status"],
            json!("REMOVING"),
            "case \"a location released\": a location the group still reports is REMOVING, \
             got {state}"
        );
        assert_members(&state, &rows[2], "a read while the location is released");
    }
    assert_every_location(
        &releasing,
        &rows[..2],
        "a read of the locations beside the released one",
    );
    // Once the clock has released the location's capacity, the group holds the other two
    // and they report exactly what they did before. Polled for that CONDITION.
    let settled = poll_until(
        &router,
        &format!("/streamgroups/{group_id}"),
        "the released location gone",
        |body| optional_state(&body["LocationStates"], &released).is_none(),
    )
    .await;
    assert_every_location(
        &settled,
        &rows[..2],
        "a read once the released location is gone",
    );
}
