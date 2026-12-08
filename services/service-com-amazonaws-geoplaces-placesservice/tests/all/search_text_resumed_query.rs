// SPDX-License-Identifier: CC0-1.0

//! What a SearchText request says about WHERE to search, and what a request that
//! resumes a Suggest query says about it instead.
//!
//! "Exactly one of the following fields must be set: `BiasPosition`,
//! `Filter.BoundingBox`, or `Filter.Circle`" (`SearchTextRequest$BiasPosition`):
//! the three are alternative ways to say where, and SearchText requires exactly one
//! of them of a request that says it. A request that names its query by a `QueryId`
//! says nothing of its own about where — the area group is among the members an id
//! does not admit beside it, which
//! [`crate::search_text_query_id_conflicting_members`] covers — so such a request
//! names none of the group, and the query runs inside the area the Suggest request
//! that minted the id named ([`crate::suggest_query_id_retained_context`]), over the
//! whole catalog when it named none.
//!
//! Each test is a TABLE whose rows differ along what its rule generalises over —
//! which members of the area group the request sets, how the query is NAMED (by its
//! text or by an id standing for it), and which query an id was minted for — rather
//! than along one request. The emulator is driven as real HTTP through the same
//! router the front door serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::decode_query_id;

use crate::catalog_coverage_and_position_resolution::{
    any_circle, assert_refusal, REASON_FIELD_VALIDATION_FAILED,
};
use crate::places_catalog::{assert_success, items, place_ids, text, Emulator, WORLD_BOX};
use crate::search_text_query_id_conflicting_members::only_one_of;

/// SearchText's route (`POST /v2/search-text`, this crate's `OPERATIONS.md`).
const SEARCH_TEXT: &str = "/v2/search-text";

/// Suggest's route, which mints the `QueryId` SearchText resumes.
const SUGGEST: &str = "/v2/suggest";

/// The members of the search-area group, in the order `SearchTextRequest`
/// declares them — the order a group refusal names them in.
const AREA_GROUP: [&str; 3] = ["BiasPosition", "Filter.BoundingBox", "Filter.Circle"];

/// The refusal the area group carries on SearchText, which requires exactly one
/// of its members of a request that says where to search.
const EXACTLY_ONE_AREA: &str = "Exactly one of the following fields must be set: 'BiasPosition', \
                                'Filter.BoundingBox', 'Filter.Circle'.";

/// A `QueryId` Suggest minted for `query`, and the query TERM the id carries: the
/// query a SearchText request that hands the id back runs, so the same query named
/// the other way is `QueryText: term`.
pub(crate) async fn minted_query(emulator: &Emulator, query: &str) -> (String, String) {
    let suggested = emulator
        .post_ok("mint", SUGGEST, &json!({"QueryText": query}))
        .await;
    let query_id = items(&suggested)
        .iter()
        .filter_map(|item| item.get("Query").map(|query| text(query, "QueryId")))
        .find(|id| !id.is_empty())
        .unwrap_or_else(|| {
            panic!("case mint: expected Suggest to mint a QueryId for {query:?}, got {suggested}")
        });
    let resumed = decode_query_id(&query_id).unwrap_or_else(|| {
        panic!("case mint: expected {query_id:?} to be an id this service issued")
    });
    (query_id, resumed.term)
}

/// `base` with the members of `area` written beside it: the search area a
/// SearchText request that names its query by text has to name, added to a body
/// that names the query.
pub(crate) fn with_area(base: &Value, area: &Value) -> Value {
    let mut body = base.clone();
    let members = body.as_object_mut().expect("an object body");
    for (name, value) in area.as_object().expect("an object search area") {
        members.insert(name.clone(), value.clone());
    }
    body
}

/// A resumed query is ANSWERED with no member of the area group at all: the id
/// carries the query another call already placed, so the request names no area and
/// is answered with the places the same query answers with over an area that
/// excludes nothing.
///
/// The rows differ along the query the id was minted for, which is what the rule
/// generalises over.
#[tokio::test]
async fn a_resumed_query_is_answered_with_no_search_area_of_its_own() {
    let emulator = Emulator::new();
    let world_box = json!({"Filter": {"BoundingBox": WORLD_BOX}});

    // Each id here is minted for a Suggest request that named no area, so the id
    // retains none and the resumed query runs over the whole catalog.
    for query in ["coffee shop", "coffee"] {
        let (query_id, term) = minted_query(&emulator, query).await;
        let by_id = emulator
            .post_ok(query, SEARCH_TEXT, &json!({"QueryId": query_id}))
            .await;
        let ids = place_ids(&by_id);
        assert!(
            !ids.is_empty(),
            "case {query}: expected the resumed query {term:?} to answer with places, \
             got {by_id}"
        );

        // The same query named by its TEXT, which has to name an area itself: one
        // that excludes nothing, so the two requests run the same query.
        let by_text = emulator
            .post_ok(
                query,
                SEARCH_TEXT,
                &with_area(&json!({"QueryText": term}), &world_box),
            )
            .await;
        assert_eq!(
            by_id, by_text,
            "case {query}: expected the id to answer as the term it stands for over an area \
             that excludes nothing, got {by_id} for the id and {by_text} for the term"
        );
    }
}

/// A row of the area-group table: which members of the group the request sets.
struct GroupRow {
    case: &'static str,
    /// `BiasPosition`, `Filter.BoundingBox`, `Filter.Circle`, in the group's order.
    set: [bool; 3],
}

/// Every combination of the area group a request can carry: none, each member on
/// its own, each pair, all three.
fn group_rows() -> [GroupRow; 8] {
    [
        GroupRow {
            case: "none",
            set: [false, false, false],
        },
        GroupRow {
            case: "bias-only",
            set: [true, false, false],
        },
        GroupRow {
            case: "box-only",
            set: [false, true, false],
        },
        GroupRow {
            case: "circle-only",
            set: [false, false, true],
        },
        GroupRow {
            case: "bias-and-box",
            set: [true, true, false],
        },
        GroupRow {
            case: "bias-and-circle",
            set: [true, false, true],
        },
        GroupRow {
            case: "box-and-circle",
            set: [false, true, true],
        },
        GroupRow {
            case: "all-three",
            set: [true, true, true],
        },
    ]
}

/// The members of the group a row sets, as a request body fragment.
fn area_of(row: &GroupRow) -> Value {
    let mut area = json!({});
    let members = area.as_object_mut().expect("an object search area");
    if row.set[0] {
        members.insert("BiasPosition".to_string(), json!([-122.3493, 47.6205]));
    }
    let mut filter = json!({});
    let filter_members = filter.as_object_mut().expect("an object filter");
    if row.set[1] {
        filter_members.insert("BoundingBox".to_string(), json!(WORLD_BOX));
    }
    if row.set[2] {
        filter_members.insert("Circle".to_string(), any_circle());
    }
    if !filter_members.is_empty() {
        members.insert("Filter".to_string(), filter);
    }
    area
}

/// The members of [`AREA_GROUP`] a row sets, in the group's order.
fn present(row: &GroupRow) -> Vec<&'static str> {
    AREA_GROUP
        .iter()
        .zip(row.set)
        .filter(|(_, set)| *set)
        .map(|(member, _)| *member)
        .collect()
}

/// "Exactly one of the following fields must be set: `BiasPosition`,
/// `Filter.BoundingBox`, or `Filter.Circle`" (`SearchTextRequest$BiasPosition`) is
/// the rule for a request that says where to search: exactly one member of the
/// group is answered, and none or more than one is refused — the refusal naming the
/// members the request SET, and every member of the group when it set none, because
/// any one of them could have satisfied the rule.
///
/// The rows are every combination of the group a request can carry.
#[tokio::test]
async fn the_search_area_group_is_required_of_a_request_that_names_its_query_by_text() {
    let emulator = Emulator::new();

    for row in group_rows() {
        let case = format!("query-text-{}", row.case);
        let body = with_area(&json!({"QueryText": "coffee shop"}), &area_of(&row));
        let call = emulator.post(SEARCH_TEXT, &body).await;
        let present = present(&row);
        if present.len() == 1 {
            assert_success(&case, &call);
            continue;
        }
        let named = if present.is_empty() {
            AREA_GROUP.to_vec()
        } else {
            present
        };
        let fields: Vec<(String, String)> = named
            .iter()
            .map(|member| ((*member).to_string(), EXACTLY_ONE_AREA.to_string()))
            .collect();
        assert_refusal(
            &case,
            &call,
            REASON_FIELD_VALIDATION_FAILED,
            EXACTLY_ONE_AREA,
            &fields,
        );
    }
}

/// A request that names its query by an id sets NO member of the area group: the
/// request that sets none is answered, and one that sets any is refused with an
/// entry per member it set — the pair that member breaks with the id — whichever
/// members and however many of them.
///
/// The rows are every combination of the group a request can carry, so no row's
/// outcome can come from matching one request's shape.
#[tokio::test]
async fn a_request_that_names_its_query_by_an_id_sets_no_member_of_the_search_area_group() {
    let emulator = Emulator::new();
    let (query_id, _) = minted_query(&emulator, "coffee shop").await;

    for row in group_rows() {
        let case = format!("query-id-{}", row.case);
        let body = with_area(&json!({"QueryId": query_id}), &area_of(&row));
        let call = emulator.post(SEARCH_TEXT, &body).await;
        let present = present(&row);
        if present.is_empty() {
            assert_success(&case, &call);
            continue;
        }
        let fields: Vec<(String, String)> = present
            .iter()
            .map(|member| ((*member).to_string(), only_one_of(member)))
            .collect();
        assert_refusal(
            &case,
            &call,
            REASON_FIELD_VALIDATION_FAILED,
            &fields[0].1,
            &fields,
        );
    }
}
