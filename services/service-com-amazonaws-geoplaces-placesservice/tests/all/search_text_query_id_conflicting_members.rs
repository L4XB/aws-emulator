// SPDX-License-Identifier: CC0-1.0

//! The members a SearchText request may not set BESIDE a `QueryId`, and the
//! `ValidationException` that names EVERY one of them.
//!
//! A `QueryId` is "the query Id returned by the suggest API. If passed in the
//! request, the SearchText API will preform a SearchText query with the improved
//! query terms for the original query made to the suggest API"
//! (`SearchTextRequest$QueryId`), and the id "retains context from the original
//! Suggest request" (`SuggestQueryResult$QueryId`): it stands for a query another
//! call already asked and shaped. So a request that names its query by an id may
//! not say again WHAT to search for (`QueryText`, the exclusivity the model states
//! outright), HOW MANY matches to answer with (`MaxResults`) or WHERE to search
//! (`BiasPosition`, `Filter.BoundingBox`, `Filter.Circle` — the three alternative
//! ways the model groups for saying where), and the refusal carries ONE
//! `ValidationException$FieldList` entry per such member the request SET, each
//! stating the pair it breaks, in the order `SearchTextRequest` declares the
//! members. A caller that drops exactly the fields the list names sends a request
//! this service answers.
//!
//! The table below spans that class: every non-empty combination of those members,
//! so the rows differ along WHICH of them accompany the id and along HOW MANY do
//! (one, two, three, four, all five). What an id DOES admit beside it is
//! [`crate::search_text_query_id_other_members`].
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::catalog_coverage_and_position_resolution::{
    any_circle, assert_refusal, REASON_FIELD_VALIDATION_FAILED,
};
use crate::places_catalog::{
    assert_member_refusal, assert_success, place_ids, text, Emulator, WORLD_BOX,
};
use crate::search_text_query_id_other_members::merged;
use crate::search_text_resumed_query::minted_query;

/// SearchText's route (`POST /v2/search-text`, this crate's `OPERATIONS.md`).
const SEARCH_TEXT: &str = "/v2/search-text";

/// The query whose Suggest-minted id every row hands back: a category term the
/// seeded catalog holds several places for, so a refused request is refused on the
/// members it set and not for want of matches.
const QUERY: &str = "coffee shop";

/// An id this service never issued, for the rows that are wrong on that count too.
const UNISSUED_ID: &str = "NOTANIDTHISSERVICEEVERISSUED";

/// The refusal an id this service never issued carries.
const INVALID_ID: &str = "'QueryId' must be a valid ID.";

/// The reason a cursor or an id this service cannot read is refused with.
const REASON_CANNOT_PARSE: &str = "CannotParse";

/// The sentence this service words a two-member exclusivity with: the pair the
/// request broke, the id first because it is the member the rule is stated about.
pub(crate) fn only_one_of(member: &str) -> String {
    format!("Only one of the following fields may be set: 'QueryId', '{member}'.")
}

/// The members a request may not set beside a `QueryId`, in the order
/// `SearchTextRequest` declares them (`smithy_query` query="shape",
/// shape="SearchTextRequest" lists `QueryText`, `QueryId`, `MaxResults`,
/// `BiasPosition`, `Filter`, …), each paired with a value its own modelled
/// constraint accepts — `MaxResults` inside `range 1..100`, a `Position` of two
/// WGS 84 coordinates, a `BoundingBox` of four — so no row is refused on the
/// value instead of on the member.
fn conflicting(term: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("QueryText", json!({"QueryText": term})),
        ("MaxResults", json!({"MaxResults": 5})),
        ("BiasPosition", json!({"BiasPosition": [-122.3493, 47.6205]})),
        (
            "Filter.BoundingBox",
            json!({"Filter": {"BoundingBox": WORLD_BOX}}),
        ),
        ("Filter.Circle", json!({"Filter": {"Circle": any_circle()}})),
    ]
}

/// Every member a request may not set beside a `QueryId` is reported: the refusal
/// carries one `FieldList` entry per such member the request SET, each naming the
/// pair it breaks, and the top-level message is the first of those pairs.
///
/// The rows are every non-empty combination of [`conflicting`], so no row's outcome
/// can come from matching one request's shape, and a request that drops them all is
/// answered.
#[tokio::test]
async fn every_member_set_beside_a_query_id_is_named_in_the_field_list() {
    let emulator = Emulator::new();
    let (query_id, term) = minted_query(&emulator, QUERY).await;
    let members = conflicting(&term);

    // The same id with none of them: the request the refusals below ask the caller
    // to send, which this service answers.
    let answered = emulator
        .post_ok("no-conflicting-member", SEARCH_TEXT, &json!({"QueryId": query_id}))
        .await;
    assert!(
        !place_ids(&answered).is_empty(),
        "case no-conflicting-member: expected the id alone to resume the query {term:?}, \
         got {answered}"
    );

    // Every non-empty subset of the members, as a bit pattern over [`conflicting`].
    for pattern in 1..(1u32 << members.len()) {
        let chosen: Vec<&(&str, Value)> = members
            .iter()
            .enumerate()
            .filter(|(index, _)| pattern & (1 << index) != 0)
            .map(|(_, member)| member)
            .collect();
        let case = chosen
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join("+");

        let mut body = json!({"QueryId": query_id});
        for (_, member) in &chosen {
            body = merged(&body, member);
        }
        let expected: Vec<(String, String)> = chosen
            .iter()
            .map(|(name, _)| ((*name).to_string(), only_one_of(name)))
            .collect();
        let call = emulator.post(SEARCH_TEXT, &body).await;
        assert_refusal(
            &case,
            &call,
            REASON_FIELD_VALIDATION_FAILED,
            &expected[0].1,
            &expected,
        );

        // The same members beside an id this service never issued: the request is
        // wrong on every count and is told all of them, the id last.
        let mut unissued = json!({"QueryId": UNISSUED_ID});
        for (_, member) in &chosen {
            unissued = merged(&unissued, member);
        }
        let mut with_id = expected.clone();
        with_id.push(("QueryId".to_string(), INVALID_ID.to_string()));
        let call = emulator.post(SEARCH_TEXT, &unissued).await;
        assert_refusal(
            &format!("{case}/unissued-id"),
            &call,
            REASON_FIELD_VALIDATION_FAILED,
            &expected[0].1,
            &with_id,
        );
    }

    // An id this service never issued, with none of the members: refused on the id
    // alone, so the entries above are the members the request set and nothing else.
    let call = emulator
        .post(SEARCH_TEXT, &json!({"QueryId": UNISSUED_ID}))
        .await;
    assert_member_refusal("unissued-id-alone", &call, "QueryId", INVALID_ID);
    assert_eq!(
        text(&call.json(), "reason"),
        REASON_CANNOT_PARSE,
        "case unissued-id-alone: expected reason {REASON_CANNOT_PARSE:?}, got {:?}",
        text(&call.json(), "reason")
    );
}

/// A row of the page-size table: the `MaxResults` a request sets beside the id, and
/// the rule it is refused on.
struct PageSizeRow {
    case: &'static str,
    max_results: i64,
    /// The member the `FieldList` names, and the rule it states.
    field: (&'static str, String),
}

/// A member's OWN modelled constraint is read before the company it keeps: a
/// `MaxResults` outside `range 1..100` is refused on the bound it broke, and one
/// inside the range is refused on the id it accompanies — never the other way
/// round, and never silently applied.
///
/// The rows are each published bound of `SearchTextRequest$MaxResults` and one value
/// past each of them.
#[tokio::test]
async fn a_member_beside_a_query_id_is_held_to_its_own_bounds_first() {
    let emulator = Emulator::new();
    let (query_id, _) = minted_query(&emulator, QUERY).await;

    let rows = [
        PageSizeRow {
            case: "below-the-floor",
            max_results: 0,
            field: ("MaxResults", "'MaxResults' must not be less than 1".to_string()),
        },
        PageSizeRow {
            case: "at-the-floor",
            max_results: 1,
            field: ("MaxResults", only_one_of("MaxResults")),
        },
        PageSizeRow {
            case: "at-the-ceiling",
            max_results: 100,
            field: ("MaxResults", only_one_of("MaxResults")),
        },
        PageSizeRow {
            case: "above-the-ceiling",
            max_results: 101,
            field: (
                "MaxResults",
                "'MaxResults' must not be greater than 100".to_string(),
            ),
        },
    ];

    for row in rows {
        let call = emulator
            .post(
                SEARCH_TEXT,
                &json!({"QueryId": query_id, "MaxResults": row.max_results}),
            )
            .await;
        assert_refusal(
            row.case,
            &call,
            REASON_FIELD_VALIDATION_FAILED,
            &row.field.1,
            &[(row.field.0.to_string(), row.field.1.clone())],
        );
    }

    // The same request without the page size: answered, so each row above is
    // refused for the member it set.
    assert_success(
        "no-page-size",
        &emulator
            .post(SEARCH_TEXT, &json!({"QueryId": query_id}))
            .await,
    );
}
