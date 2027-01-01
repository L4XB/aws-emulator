// SPDX-License-Identifier: CC0-1.0

//! The members a SearchText request may not set BESIDE a `QueryId`, and the members
//! it may.
//!
//! An id stands for a query another call already asked, already SHAPED and already
//! SIZED, so a request that names its query by one re-states neither the query, nor
//! the shape it was asked in, nor how much of its answer one call returns: the other
//! way of naming the query (`QueryText`, the exclusivity the model spells out —
//! "exactly one of the following fields must be set: `QueryText` or `QueryId`",
//! `SearchTextRequest$QueryId`), the limit on "the number of results returned in a
//! single call" (`SearchTextRequest$MaxResults`) and the position "the results should
//! be close to" (`SearchTextRequest$BiasPosition`), one of the three alternative ways
//! a request says WHERE, are each refused beside an id, with ONE `FieldList` entry per
//! such member the request set so a caller learns in one answer every field it has to
//! drop. Every OTHER member keeps the meaning its own documentation gives it, because
//! an id "retains context from the original Suggest request"
//! (`SuggestQueryResult$QueryId`) and says nothing about how a result is rendered or
//! priced, nor about which page to carry on from.
//!
//! The first table below spans that class: every non-empty combination of the
//! members a request can set beside an id, so the rows differ along WHICH of them
//! accompany it and along how MANY do (one, two, three, up to all six). The second is
//! the page size, each published bound of the model's own `range 1..100` and one past
//! each of them, sent beside an id and beside the query term the id stands for: a
//! value outside that range is refused on the range whichever member named the query,
//! and a value inside it is served beside the term and refused beside the id. What an
//! id retains, and what a resuming request names instead, is
//! [`crate::suggest_query_id_retained_context`].
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::catalog_coverage_and_position_resolution::{
    any_circle, assert_refusal, REASON_FIELD_VALIDATION_FAILED,
};
use crate::places_catalog::{
    assert_member_refusal, assert_success, items, place_ids, text, Emulator, WORLD_BOX,
};
use crate::search_text_query_id_other_members::{merged, world_area};
use crate::search_text_resumed_query::{minted_query, EXACTLY_ONE_AREA};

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

/// The sentence this service words a two-member exclusivity with: the pair the
/// request broke, the id first because it is the member the rule is stated about.
pub(crate) fn only_one_of(member: &str) -> String {
    format!("Only one of the following fields may be set: 'QueryId', '{member}'.")
}

/// What a member the request sets beside the id is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A member an id does not admit beside it: the other way of naming the query,
    /// the page size, or the bias position. Each one present earns its own entry.
    NotAdmitted,
    /// A member of the area group an id DOES admit (`Filter.BoundingBox`,
    /// `Filter.Circle`), held to that group's own rule — "exactly one of the
    /// following fields must be set: `BiasPosition`, `Filter.BoundingBox`, or
    /// `Filter.Circle`" (`SearchTextRequest$BiasPosition`) — rather than to the id.
    Area,
    /// Any other member: it says nothing the id says, and nothing another member
    /// says either, so it is answered beside the id.
    OfItsOwn,
}

/// A member a request can set beside a `QueryId`: its name as a refusal spells it,
/// the body fragment that sets it, and what kind of member it is.
type Companion = (&'static str, Value, Kind);

/// A page size inside the modelled `range 1..100` of `SearchTextRequest$MaxResults`:
/// a value whose outcome beside an id can only come from the MEMBER being set, never
/// from the value being out of bounds.
const PAGE_SIZE: i64 = 2;

/// The members a request can set beside a `QueryId`, in the order
/// `SearchTextRequest` declares them (`smithy_query` query="shape",
/// shape="SearchTextRequest" lists `QueryText`, `QueryId`, `MaxResults`,
/// `BiasPosition`, `Filter`, …), each paired with a value its own modelled
/// constraint accepts — `MaxResults` inside `range 1..100`, a `Position` of two
/// WGS 84 coordinates, a `BoundingBox` of four — so no row's outcome comes from the
/// value instead of from the member.
fn companions(term: &str) -> Vec<Companion> {
    vec![
        ("QueryText", json!({"QueryText": term}), Kind::NotAdmitted),
        (
            // "An optional limit for the number of results returned in a single
            // call" (`SearchTextRequest$MaxResults`): how MUCH of the query's answer
            // the call asks for, which the call that minted the id already asked,
            // so an id does not admit it beside itself.
            "MaxResults",
            json!({"MaxResults": PAGE_SIZE}),
            Kind::NotAdmitted,
        ),
        (
            "BiasPosition",
            json!({"BiasPosition": [-122.3493, 47.6205]}),
            Kind::NotAdmitted,
        ),
        (
            "Filter.BoundingBox",
            json!({"Filter": {"BoundingBox": WORLD_BOX}}),
            Kind::Area,
        ),
        (
            "Filter.Circle",
            json!({"Filter": {"Circle": any_circle()}}),
            Kind::Area,
        ),
        (
            // "A list of countries that all results must be in"
            // (`SearchTextFilter$IncludeCountries`): a member of its own, whose
            // meaning is the same whichever member named the query.
            "Filter.IncludeCountries",
            json!({"Filter": {"IncludeCountries": ["USA"]}}),
            Kind::OfItsOwn,
        ),
    ]
}

/// A refusal expected of one row: its top-level message and its `FieldList`.
type Refusal = (String, Vec<(String, String)>);

/// The members of `chosen` that are of `kind`, in the order [`companions`] lists
/// them — which is the order `SearchTextRequest` declares them in, and the order a
/// refusal reports them in.
fn of_kind(chosen: &[&Companion], kind: Kind) -> Vec<&'static str> {
    chosen
        .iter()
        .filter(|(_, _, member)| *member == kind)
        .map(|(name, _, _)| *name)
        .collect()
}

/// The refusal the members an id does not admit earn, or `None` when the request set
/// none of them: one entry per such member, each naming the pair it breaks, and the
/// first of those pairs as the top-level message.
fn not_admitted_refusal(chosen: &[&Companion]) -> Option<Refusal> {
    let named = of_kind(chosen, Kind::NotAdmitted);
    let (first, rest) = named.split_first()?;
    let fields = std::iter::once(first)
        .chain(rest.iter())
        .map(|member| ((*member).to_string(), only_one_of(member)))
        .collect();
    Some((only_one_of(first), fields))
}

/// The refusal the area group's own rule earns, or `None` when the request set at
/// most one of the members of it an id admits.
fn area_refusal(chosen: &[&Companion]) -> Option<Refusal> {
    let areas = of_kind(chosen, Kind::Area);
    (areas.len() > 1).then(|| {
        (
            EXACTLY_ONE_AREA.to_string(),
            areas
                .iter()
                .map(|member| ((*member).to_string(), EXACTLY_ONE_AREA.to_string()))
                .collect(),
        )
    })
}

/// The refusal a chosen set of companions earns, or `None` when the request is one
/// this service answers.
///
/// A member an id does not admit is refused first and on that company alone,
/// whatever else the request carries. Otherwise the only rule a companion can break
/// is the area group's own: more than one way of saying WHERE is refused naming the
/// ones the request set.
fn expected(chosen: &[&Companion]) -> Option<Refusal> {
    not_admitted_refusal(chosen).or_else(|| area_refusal(chosen))
}

/// The query text, the page size and the bias position are the members an id does
/// not admit beside it: a request that sets any of them is refused with one entry per
/// member it set, and a request that sets only members of its own is ANSWERED — held,
/// where the member belongs to the area group, to that group's own rule rather than
/// to the id.
///
/// The rows are every non-empty combination of [`companions`], so no row's outcome
/// can come from matching one request's shape.
#[tokio::test]
async fn the_members_an_id_does_not_admit_are_each_reported_beside_it() {
    let emulator = Emulator::new();
    let (query_id, term) = minted_query(&emulator, QUERY).await;
    let members = companions(&term);

    // The same id with none of them: the request every refusal below asks the
    // caller to fall back to, which this service answers with several places.
    let answered = emulator
        .post_ok("no-companion", SEARCH_TEXT, &json!({"QueryId": query_id}))
        .await;
    assert!(
        place_ids(&answered).len() >= 3,
        "case no-companion: expected the id alone to resume the query {term:?} with several \
         places, got {answered}"
    );

    // Every non-empty subset of the members, as a bit pattern over [`companions`].
    for pattern in 1..(1u32 << members.len()) {
        let chosen: Vec<&Companion> = members
            .iter()
            .enumerate()
            .filter(|(index, _)| pattern & (1 << index) != 0)
            .map(|(_, member)| member)
            .collect();
        let case = chosen
            .iter()
            .map(|(name, _, _)| *name)
            .collect::<Vec<_>>()
            .join("+");

        let mut body = json!({"QueryId": query_id});
        for (_, member, _) in &chosen {
            body = merged(&body, member);
        }
        let call = emulator.post(SEARCH_TEXT, &body).await;
        match expected(&chosen) {
            Some((message, fields)) => {
                assert_refusal(
                    &case,
                    &call,
                    REASON_FIELD_VALIDATION_FAILED,
                    &message,
                    &fields,
                );
            }
            None => assert_success(&case, &call),
        }

        // The same members beside an id this service never issued: a request that
        // also set a member the id does not admit is told both counts, the id last;
        // one that did not is refused on the id it cannot be resumed from.
        let mut unissued = json!({"QueryId": UNISSUED_ID});
        for (_, member, _) in &chosen {
            unissued = merged(&unissued, member);
        }
        let call = emulator.post(SEARCH_TEXT, &unissued).await;
        let case = format!("{case}/unissued-id");
        match not_admitted_refusal(&chosen) {
            Some((message, fields)) => {
                let mut with_id = fields;
                with_id.push(("QueryId".to_string(), INVALID_ID.to_string()));
                assert_refusal(
                    &case,
                    &call,
                    REASON_FIELD_VALIDATION_FAILED,
                    &message,
                    &with_id,
                );
            }
            None => {
                assert_member_refusal(&case, &call, "QueryId", INVALID_ID);
                assert_eq!(
                    text(&call.json(), "reason"),
                    REASON_FIELD_VALIDATION_FAILED,
                    "case {case}: expected reason {REASON_FIELD_VALIDATION_FAILED:?}, got {:?}",
                    text(&call.json(), "reason")
                );
            }
        }
    }

    // An id this service never issued, with none of the members: refused on the id
    // alone, so the entries above are the members the request set and nothing else.
    let call = emulator
        .post(SEARCH_TEXT, &json!({"QueryId": UNISSUED_ID}))
        .await;
    assert_member_refusal("unissued-id-alone", &call, "QueryId", INVALID_ID);
    assert_eq!(
        text(&call.json(), "reason"),
        REASON_FIELD_VALIDATION_FAILED,
        "case unissued-id-alone: expected reason {REASON_FIELD_VALIDATION_FAILED:?}, got {:?}",
        text(&call.json(), "reason")
    );
}

/// A row of the page-size table: the `MaxResults` the request sets, and the rule it
/// is held to.
struct PageSizeRow {
    case: &'static str,
    max_results: i64,
    /// The bound the value breaks, where it breaks one: a value outside the member's
    /// OWN modelled range is refused on that range — the constraint the model states
    /// about the value — whichever member named the query. A row inside the range
    /// breaks no bound: named beside the query TERM it is served the page it asked
    /// for, and named beside an ID it is refused as a member the id does not admit,
    /// whatever the size says.
    broken_bound: Option<&'static str>,
}

/// A `MaxResults` sizes the page of the query its own request asked: "an optional
/// limit for the number of results returned in a single call. Default value: 20"
/// (`SearchTextRequest$MaxResults`, `range 1..100`) says how MUCH of the answer one
/// call returns, which is part of what the call that minted a `QueryId` already
/// asked — so a request that names its query by a Suggest-minted id may not name a
/// size of its own and is refused on that pair, one that names none is served the
/// documented default, and a value outside the member's own range is refused on that
/// range whichever member named the query, because the range is the constraint the
/// model states about the VALUE.
///
/// The rows are each published bound of `SearchTextRequest$MaxResults`, a size
/// between them, the documented default and one value past each bound, each sent both
/// ways — by the id and by the query term the id stands for — read against the places
/// the same query answers with at its ceiling, so no expectation is a count typed out
/// by hand.
#[tokio::test]
async fn a_page_size_is_refused_beside_an_id_and_held_to_its_range_either_way() {
    let emulator = Emulator::new();
    let (query_id, term) = minted_query(&emulator, QUERY).await;
    let resumed = |max_results: Option<i64>| {
        let mut body = json!({"QueryId": query_id});
        if let Some(max_results) = max_results {
            body = merged(&body, &json!({"MaxResults": max_results}));
        }
        body
    };
    // The same query named by its TEXT, which has to name a search area itself: one
    // that excludes nothing, so the two forms run the same query.
    let by_text = |max_results: i64| {
        merged(
            &merged(&json!({"QueryText": term.clone()}), &world_area()),
            &json!({"MaxResults": max_results}),
        )
    };

    // What the query has to serve, read from the operation itself at the ceiling of
    // the member's own range: every expectation below is bounded by this.
    let available = items(
        &emulator
            .post_ok("at-the-ceiling", SEARCH_TEXT, &by_text(100))
            .await,
    )
    .len();
    assert!(
        available >= 3,
        "case at-the-ceiling: the query {term:?} must match at least three places for a page \
         size to be observable, got {available}"
    );

    let rows = [
        PageSizeRow {
            case: "below-the-floor",
            max_results: 0,
            broken_bound: Some("'MaxResults' must not be less than 1"),
        },
        PageSizeRow {
            case: "at-the-floor",
            max_results: 1,
            broken_bound: None,
        },
        PageSizeRow {
            case: "between-the-bounds",
            max_results: 2,
            broken_bound: None,
        },
        PageSizeRow {
            // "Default value: 20" (`SearchTextRequest$MaxResults`).
            case: "at-the-documented-default",
            max_results: 20,
            broken_bound: None,
        },
        PageSizeRow {
            case: "at-the-ceiling",
            max_results: 100,
            broken_bound: None,
        },
        PageSizeRow {
            case: "above-the-ceiling",
            max_results: 101,
            broken_bound: Some("'MaxResults' must not be greater than 100"),
        },
    ];

    for row in rows {
        // The same size named beside the query's own text: held to the member's own
        // bound where the value breaks one, and served the page it asked for
        // otherwise.
        let case = format!("query-text-{}", row.case);
        let call = emulator.post(SEARCH_TEXT, &by_text(row.max_results)).await;
        match row.broken_bound {
            Some(rule) => assert_member_refusal(&case, &call, "MaxResults", rule),
            None => {
                assert_success(&case, &call);
                let served = items(&call.json()).len();
                let wanted = (row.max_results as usize).min(available);
                assert_eq!(
                    served, wanted,
                    "case {case}: expected {wanted} of the {available} places the query \
                     matches for MaxResults {}, got {served}",
                    row.max_results
                );
            }
        }

        // The same size named beside the ID: a value outside the member's own range
        // is still refused on that range, and a value inside it is refused as a
        // member the id does not admit beside it.
        let case = format!("query-id-{}", row.case);
        let call = emulator
            .post(SEARCH_TEXT, &resumed(Some(row.max_results)))
            .await;
        match row.broken_bound {
            Some(rule) => assert_member_refusal(&case, &call, "MaxResults", rule),
            None => assert_refusal(
                &case,
                &call,
                REASON_FIELD_VALIDATION_FAILED,
                &only_one_of("MaxResults"),
                &[("MaxResults".to_string(), only_one_of("MaxResults"))],
            ),
        }
    }

    // No limit at all beside the id: served the documented default of 20, the bound
    // a request that names no size is held to whichever member named the query.
    let default_page = emulator
        .post_ok("no-page-size", SEARCH_TEXT, &resumed(None))
        .await;
    let served = items(&default_page).len();
    assert!(
        served == available.min(20) && default_page.get("NextToken").is_none(),
        "case no-page-size: expected the {available} places of the resumed query to be served \
         inside the documented default page of 20, got {default_page}"
    );

    // And that default page is the page the same query gives at the same size when
    // its own text named it: the size a resuming request is served is the member's
    // documented default, not an unbounded answer.
    let by_the_default = place_ids(
        &emulator
            .post_ok("query-text-at-the-default", SEARCH_TEXT, &by_text(20))
            .await,
    );
    assert_eq!(
        place_ids(&default_page),
        by_the_default,
        "case no-page-size: expected the resumed query's default page to hold the places the \
         query gives at the documented default of 20, expected {by_the_default:?}, got {:?}",
        place_ids(&default_page)
    );
}
