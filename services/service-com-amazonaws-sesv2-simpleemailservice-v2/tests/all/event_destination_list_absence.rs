// SPDX-License-Identifier: CC0-1.0

//! What `GetConfigurationSetEventDestinations` reports for a configuration set that holds no
//! event destination, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — through the shared harness in [`crate::configuration_sets`], so routing, the
//! handler, the store and serialization are all exercised.
//!
//! The rule these cases pin: the read states the `EventDestinations` member whatever the
//! set holds — listing every destination for a set that holds one or more, and stating the
//! member as JSON `null`, not as an empty array, for a set that holds none — and a call
//! this service refused is a call that configured nothing, so it leaves the set exactly as
//! it was.
//!
//! The cases span every way a set comes to hold no destination: one freshly created, one
//! whose only create was refused, one whose destinations were all deleted one by one, and
//! one recreated under a name that used to hold destinations — and, as a table over how
//! many destinations a set holds (none, one, a few, the most one set takes), both arms of
//! the rule in one place.

use serde_json::{json, Value};

use crate::configuration_set_event_destinations::{create_set, EventDestinations};
use crate::configuration_sets::{Reply, Ses};

/// The configuration set every case reads.
const SET: &str = "events";

/// A legal CloudWatch event destination, the smallest one this service accepts.
fn definition() -> Value {
    json!({
        "Enabled": true,
        "MatchingEventTypes": ["SEND"],
        "CloudWatchDestination": {"DimensionConfigurations": [{
            "DimensionName": "campaign",
            "DimensionValueSource": "MESSAGE_TAG",
            "DefaultDimensionValue": "none",
        }]},
    })
}

/// A declaration this service refuses: one dimension past the per-destination ceiling of
/// ten, so nothing is stored.
fn refused_definition() -> Value {
    let declared: Vec<Value> = (0..=10)
        .map(|index| {
            json!({
                "DimensionName": format!("d{index:02}"),
                "DimensionValueSource": "MESSAGE_TAG",
                "DefaultDimensionValue": "none",
            })
        })
        .collect();
    json!({
        "Enabled": true,
        "MatchingEventTypes": ["SEND"],
        "CloudWatchDestination": {"DimensionConfigurations": declared},
    })
}

/// The read of `SET`'s destinations, which must be a 200.
async fn read(ses: &Ses, case: &str) -> Reply {
    let reply = ses.get_destinations(SET).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200 from the read, got {} {:?}",
        reply.status,
        reply.message()
    );
    reply
}

/// Assert the read states the `EventDestinations` member empty of a value: the member is
/// named in the body, carrying JSON `null` rather than an array.
async fn assert_states_the_member_empty(ses: &Ses, case: &str) {
    let reply = read(ses, case).await;
    assert_eq!(
        reply.pointer("/EventDestinations"),
        Some(Value::Null),
        "case {case:?}: a set holding no destination must state EventDestinations as null, got {:?}",
        reply.pointer("/EventDestinations")
    );
}

/// Assert the read reports exactly the destination names `expected`, in some order.
async fn assert_reports(ses: &Ses, case: &str, expected: &[&str]) {
    let reply = read(ses, case).await;
    let mut names: Vec<String> = match reply.member("EventDestinations") {
        Value::Array(destinations) => destinations
            .iter()
            .map(|destination| {
                destination
                    .get("Name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect(),
        other => panic!("case {case:?}: expected an array of destinations, got {other:?}"),
    };
    names.sort();
    let mut wanted: Vec<String> = expected.iter().map(ToString::to_string).collect();
    wanted.sort();
    assert_eq!(
        names, wanted,
        "case {case:?}: expected the destinations {wanted:?}, got {names:?}"
    );
}

#[tokio::test]
async fn a_set_that_has_had_no_destination_configured_states_the_member_empty() {
    let ses = Ses::new();
    create_set(&ses, SET).await;
    assert_states_the_member_empty(&ses, "a set just created").await;
    // Repeated reads report the same thing: what the set holds is its state and not a
    // one-off.
    assert_states_the_member_empty(&ses, "the same set read again").await;

    // A create this service refuses configures nothing, so the set still holds no
    // destination at all.
    let refused = ses
        .create_destination(SET, "over-the-ceiling", refused_definition())
        .await;
    assert_eq!(
        refused.status, 400,
        "the over-the-ceiling create must be refused, got {} {:?}",
        refused.status,
        refused.message()
    );
    assert_states_the_member_empty(&ses, "a set whose only create was refused").await;
}

#[tokio::test]
async fn the_array_holds_exactly_the_destinations_the_set_was_given() {
    let ses = Ses::new();
    create_set(&ses, SET).await;

    for name in ["first", "second"] {
        assert_eq!(
            ses.create_destination(SET, name, definition()).await.status,
            200,
            "case {name:?}: the create must answer HTTP 200"
        );
    }
    assert_reports(&ses, "two destinations", &["first", "second"]).await;

    assert_eq!(
        ses.delete_destination(SET, "first").await.status,
        200,
        "the delete of the first destination must answer HTTP 200"
    );
    assert_reports(&ses, "one destination left", &["second"]).await;

    assert_eq!(
        ses.delete_destination(SET, "second").await.status,
        200,
        "the delete of the last destination must answer HTTP 200"
    );
    assert_states_the_member_empty(&ses, "a set whose destinations were all deleted").await;

    // ... and a set recreated under the same name starts from no destination too.
    assert_eq!(
        ses.delete_set(SET).await.status,
        200,
        "the delete of the set must answer HTTP 200"
    );
    create_set(&ses, SET).await;
    assert_states_the_member_empty(&ses, "a set recreated under a name that held destinations")
        .await;
}

/// How many destinations a set holds, across the whole span a set may hold: none, one,
/// a few, and the most one set takes —
/// `crate::configuration_set_event_destination_ceiling` pins that ceiling at ten, so
/// this table's widest row fills the set right up to it.
const HELD_COUNTS: &[usize] = &[0, 1, 2, 5, 10];

/// The destination names a set holding `count` destinations is given.
fn names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("destination-{index:02}")).collect()
}

#[tokio::test]
async fn the_member_is_stated_whatever_the_set_holds() {
    for &count in HELD_COUNTS {
        let ses = Ses::new();
        create_set(&ses, SET).await;
        let held = names(count);
        for name in &held {
            assert_eq!(
                ses.create_destination(SET, name, definition()).await.status,
                200,
                "case {count} destinations: the create of {name:?} must answer HTTP 200"
            );
        }

        let case = format!("{count} destinations");
        if count == 0 {
            assert_states_the_member_empty(&ses, &case).await;
        } else {
            let wanted: Vec<&str> = held.iter().map(String::as_str).collect();
            assert_reports(&ses, &case, &wanted).await;
        }
    }
}

#[tokio::test]
async fn deleting_the_last_destination_leaves_the_member_empty_of_a_value() {
    for &count in HELD_COUNTS.iter().filter(|count| **count > 0) {
        let ses = Ses::new();
        create_set(&ses, SET).await;
        let held = names(count);
        for name in &held {
            assert_eq!(
                ses.create_destination(SET, name, definition()).await.status,
                200,
                "case {count} destinations: the create of {name:?} must answer HTTP 200"
            );
        }

        // Deleted one at a time: while ONE is left the member lists exactly what is left,
        // and after the delete of the last one it carries no value.
        for (deleted, name) in held.iter().enumerate() {
            assert_eq!(
                ses.delete_destination(SET, name).await.status,
                200,
                "case {count} destinations: the delete of {name:?} must answer HTTP 200"
            );
            let left: Vec<&str> = held[deleted + 1..].iter().map(String::as_str).collect();
            let case = format!("{count} destinations, {} left", left.len());
            if left.is_empty() {
                assert_states_the_member_empty(&ses, &case).await;
            } else {
                assert_reports(&ses, &case, &left).await;
            }
        }
    }
}
