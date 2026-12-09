// SPDX-License-Identifier: CC0-1.0

//! `AdditionalFeatures` gating: a member an additional feature stands for is
//! reported only when the request ASKED for that feature, and only where the
//! place's record holds it.
//!
//! Every operation that declares `AdditionalFeatures` reports those members
//! through the one projection in `crate::state` (`RequestedFeatures`), so the rule
//! is checked here as the operations SERVE it: the rows cross the six operations
//! that declare the member with the feature sets a request can ask for (none, each
//! feature alone, two together, all three) and with places whose records hold all
//! three, some of them, or none — and every member the gating does NOT decide is
//! required to come back byte for byte the same whatever was asked for.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{text, Emulator, Place};

/// The `AdditionalFeatures` values whose members this service reports, from the
/// per-operation `*AdditionalFeature` enums in the model
/// (`GetPlaceAdditionalFeature`: TimeZone | Phonemes | Access | Contact |
/// SecondaryAddresses | CrossReferences).
const FEATURE_ACCESS: &str = "Access";
/// See [`FEATURE_ACCESS`].
const FEATURE_CONTACT: &str = "Contact";
/// See [`FEATURE_ACCESS`].
const FEATURE_TIME_ZONE: &str = "TimeZone";

/// The reported members an additional feature gates, each with the feature that
/// asks for it: `Contacts` (`Contact`), `AccessPoints` (`Access`) and `TimeZone`
/// (`TimeZone`), the three the result shapes of this service declare.
const GATED: [(&str, &str); 3] = [
    ("Contacts", FEATURE_CONTACT),
    ("AccessPoints", FEATURE_ACCESS),
    ("TimeZone", FEATURE_TIME_ZONE),
];

/// One operation that declares `AdditionalFeatures`.
struct Projection {
    operation: &'static str,
    /// The gated members this operation's own result shape declares. Geocode,
    /// ReverseGeocode and Suggest declare no `Contacts`, so no feature set makes
    /// them report one.
    members: &'static [&'static str],
    /// The features this operation's own `*AdditionalFeature` enum declares, among
    /// the three above: a value outside the enum is refused before the handler
    /// runs, so a request only ever asks for these.
    features: &'static [&'static str],
}

/// Every operation that gates a reported member behind `AdditionalFeatures`, with
/// the members and the features its own shapes declare (from the model's
/// `GetPlaceAdditionalFeature`, `SearchTextAdditionalFeature`,
/// `SearchNearbyAdditionalFeature`, `GeocodeAdditionalFeature`,
/// `ReverseGeocodeAdditionalFeature` and `SuggestAdditionalFeature` enums and the
/// matching result shapes).
const PROJECTIONS: [Projection; 6] = [
    Projection {
        operation: "GetPlace",
        members: &["Contacts", "AccessPoints", "TimeZone"],
        features: &[FEATURE_CONTACT, FEATURE_ACCESS, FEATURE_TIME_ZONE],
    },
    Projection {
        operation: "SearchText",
        members: &["Contacts", "AccessPoints", "TimeZone"],
        features: &[FEATURE_CONTACT, FEATURE_ACCESS, FEATURE_TIME_ZONE],
    },
    Projection {
        operation: "SearchNearby",
        members: &["Contacts", "AccessPoints", "TimeZone"],
        features: &[FEATURE_CONTACT, FEATURE_ACCESS, FEATURE_TIME_ZONE],
    },
    Projection {
        operation: "Geocode",
        members: &["AccessPoints", "TimeZone"],
        features: &[FEATURE_ACCESS, FEATURE_TIME_ZONE],
    },
    Projection {
        operation: "ReverseGeocode",
        members: &["AccessPoints", "TimeZone"],
        features: &[FEATURE_ACCESS, FEATURE_TIME_ZONE],
    },
    Projection {
        operation: "Suggest",
        members: &["AccessPoints", "TimeZone"],
        features: &[FEATURE_ACCESS, FEATURE_TIME_ZONE],
    },
];

/// The feature sets a request can ask for: none at all (the member is omitted,
/// since `AdditionalFeatures` is modeled `len 1..6`), each of the three alone, two
/// together, and all three.
const ASKED: [&[&str]; 6] = [
    &[],
    &[FEATURE_CONTACT],
    &[FEATURE_ACCESS],
    &[FEATURE_TIME_ZONE],
    &[FEATURE_ACCESS, FEATURE_TIME_ZONE],
    &[FEATURE_CONTACT, FEATURE_ACCESS, FEATURE_TIME_ZONE],
];

/// One place of the table: a seeded record, and which gated members its record
/// actually holds something for.
struct Row {
    name: &'static str,
    place_type: &'static str,
    holds: &'static [&'static str],
}

/// Three seeded places spanning how much of the gated data a record holds: all
/// three members, two of them, and one of them.
const ROWS: [Row; 3] = [
    Row {
        name: "Space Needle",
        place_type: "PointOfInterest",
        holds: &["Contacts", "AccessPoints", "TimeZone"],
    },
    Row {
        name: "Founding Farmers",
        place_type: "PointOfInterest",
        holds: &["Contacts", "TimeZone"],
    },
    Row {
        name: "400 Broad Street",
        place_type: "PointAddress",
        holds: &["TimeZone"],
    },
];

/// The catalog record a row names, found by the place's own name and `PlaceType`.
fn seeded(emulator: &Emulator, name: &str, place_type: &str) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == name && place.place_type == place_type)
        .unwrap_or_else(|| panic!("the catalog seeds {name:?} as a {place_type}"))
}

/// Leave one place's record holding nothing for any gated member, so the rule can
/// be checked on a place that records none of them.
fn clear_gated_records(emulator: &Emulator, place_id: &str) {
    let state = emulator.engine().state::<Catalog>();
    let mut catalog = state.lock();
    let place = catalog
        .places
        .iter_mut()
        .find(|place| place.place_id == place_id)
        .expect("the catalog holds the place under test");
    place.phones.clear();
    place.websites.clear();
    place.access_points.clear();
    place.time_zone = None;
}

/// The features of `asked` this operation can be sent: a value its own enum does
/// not declare is refused at the boundary, so it never reaches a handler.
fn declared<'a>(projection: &Projection, asked: &'a [&'a str]) -> Vec<&'a str> {
    asked
        .iter()
        .copied()
        .filter(|feature| projection.features.contains(feature))
        .collect()
}

/// The request form for one operation, asking for `asked`: `(path, body)`, with no
/// `AdditionalFeatures` member at all when nothing is asked for.
fn request(operation: &str, place: &Place, asked: &[&str]) -> (String, Option<Value>) {
    let at = json!([place.position[0], place.position[1]]);
    let mut body = match operation {
        "GetPlace" => {
            let mut path = format!("/v2/place/{}", place.place_id);
            for (index, feature) in asked.iter().enumerate() {
                let separator = if index == 0 { '?' } else { '&' };
                path.push_str(&format!("{separator}additional-features={feature}"));
            }
            return (path, None);
        }
        "SearchText" => json!({ "QueryText": place.title, "MaxResults": 100 }),
        "Geocode" => json!({ "QueryText": place.title, "MaxResults": 100 }),
        "Suggest" => json!({ "QueryText": place.title, "MaxResults": 100 }),
        "SearchNearby" => json!({ "QueryPosition": at, "QueryRadius": 1, "MaxResults": 100 }),
        "ReverseGeocode" => json!({ "QueryPosition": at, "QueryRadius": 1, "MaxResults": 100 }),
        other => panic!("no request form for {other}"),
    };
    if !asked.is_empty() {
        body["AdditionalFeatures"] = json!(asked);
    }
    let path = match operation {
        "SearchText" => "/v2/search-text",
        "Geocode" => "/v2/geocode",
        "Suggest" => "/v2/suggest",
        "SearchNearby" => "/v2/search-nearby",
        "ReverseGeocode" => "/v2/reverse-geocode",
        other => panic!("no request form for {other}"),
    };
    (path.to_string(), Some(body))
}

/// Send one request, requiring a success.
async fn project(emulator: &Emulator, case: &str, path: &str, body: Option<&Value>) -> Value {
    match body {
        Some(body) => emulator.post_ok(case, path, body).await,
        None => emulator.get_ok(case, path).await,
    }
}

/// The object a response reports FOR one place, found by the `PlaceId` it reports,
/// whichever member nests it: the GetPlace response itself, a search result item,
/// or the `Place` a suggestion nests.
fn reported_for(value: &Value, place_id: &str) -> Option<Value> {
    match value {
        Value::Object(members) => {
            if members.get("PlaceId").and_then(Value::as_str) == Some(place_id) {
                return Some(value.clone());
            }
            members
                .values()
                .find_map(|nested| reported_for(nested, place_id))
        }
        Value::Array(values) => values
            .iter()
            .find_map(|nested| reported_for(nested, place_id)),
        _ => None,
    }
}

/// `reported` with every gated member removed: what the gating must leave alone.
fn without_gated(reported: &Value) -> Value {
    let mut stripped = reported.clone();
    if let Some(members) = stripped.as_object_mut() {
        for (member, _feature) in GATED {
            members.remove(member);
        }
    }
    stripped
}

/// A gated member is reported only when the request asked for its feature and the
/// place's record holds something for it — and asking for a feature changes
/// nothing else about the response.
///
/// The rows cross three seeded places (holding three, two and one of the gated
/// members) with the six feature sets a request can ask for and the six operations
/// that declare these members, so no operation can satisfy the rule with a gating
/// idiom of its own.
#[tokio::test]
async fn a_gated_member_is_reported_only_when_the_request_asks_for_its_feature() {
    let emulator = Emulator::new();
    let mut reported_members = 0_usize;
    for row in &ROWS {
        let place = seeded(&emulator, row.name, row.place_type);
        for projection in &PROJECTIONS {
            // What the operation reports when nothing was asked for: the baseline
            // every other feature set must agree with outside the gated members.
            let (path, body) = request(projection.operation, &place, &[]);
            let case = format!("{}/{}/nothing-asked", row.name, projection.operation);
            let baseline = project(&emulator, &case, &path, body.as_ref()).await;
            let baseline = reported_for(&baseline, &place.place_id).unwrap_or_else(|| {
                panic!("case {case}: expected the operation to report the place under test")
            });
            let ungated = without_gated(&baseline);

            for asked in ASKED {
                let asked = declared(projection, asked);
                let (path, body) = request(projection.operation, &place, &asked);
                let case = format!(
                    "{}/{}/{}",
                    row.name,
                    projection.operation,
                    if asked.is_empty() {
                        "nothing-asked".to_string()
                    } else {
                        asked.join("+")
                    }
                );
                let response = project(&emulator, &case, &path, body.as_ref()).await;
                let reported = reported_for(&response, &place.place_id).unwrap_or_else(|| {
                    panic!("case {case}: expected the operation to report the place under test")
                });

                for (member, feature) in GATED {
                    let expected = projection.members.contains(&member)
                        && asked.contains(&feature)
                        && row.holds.contains(&member);
                    let actual = reported.get(member);
                    assert_eq!(
                        actual.is_some(),
                        expected,
                        "case {case}: expected {member} to be reported: {expected} \
                         (the request asked for {asked:?}, the operation declares \
                         {:?}, the record holds {:?}), got {actual:?}",
                        projection.members,
                        row.holds
                    );
                    if actual.is_some() {
                        reported_members += 1;
                    }
                }

                assert_eq!(
                    without_gated(&reported),
                    ungated,
                    "case {case}: expected asking for {asked:?} to change nothing but \
                     the gated members, got {:?} instead of {ungated:?}",
                    without_gated(&reported)
                );
            }
        }
    }
    // Every row must actually have reported gated members, so the table cannot
    // pass by never reporting one: each place holds at least a `TimeZone`, asked
    // for by three of the six feature sets, in each of the six operations.
    assert!(
        reported_members >= ROWS.len() * PROJECTIONS.len() * 3,
        "expected the table to report gated members for every row, got {reported_members}"
    );
}

/// A place whose record holds nothing for a gated member reports none of it even
/// when the request asks for every feature: the feature says what to report, the
/// record says whether there is anything to report.
#[tokio::test]
async fn a_feature_the_record_holds_nothing_for_reports_no_member() {
    let emulator = Emulator::new();
    let place = seeded(&emulator, ROWS[0].name, ROWS[0].place_type);
    clear_gated_records(&emulator, &place.place_id);
    for projection in &PROJECTIONS {
        let asked = declared(projection, ASKED[ASKED.len() - 1]);
        let (path, body) = request(projection.operation, &place, &asked);
        let case = format!("{}/{}/everything-asked", place.name, projection.operation);
        let response = project(&emulator, &case, &path, body.as_ref()).await;
        let reported = reported_for(&response, &place.place_id).unwrap_or_else(|| {
            panic!("case {case}: expected the operation to report the place under test")
        });
        // The place is still reported — it is only the gated members that are not.
        assert!(
            !text(&reported, "PlaceId").is_empty(),
            "case {case}: expected the place to still be reported, got {reported:?}"
        );
        for (member, _feature) in GATED {
            let actual = reported.get(member);
            assert!(
                actual.is_none(),
                "case {case}: expected no {member} for a record holding none of it, \
                 got {actual:?}"
            );
        }
    }
}
