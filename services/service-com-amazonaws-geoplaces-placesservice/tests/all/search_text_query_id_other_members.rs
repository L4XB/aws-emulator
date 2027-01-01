// SPDX-License-Identifier: CC0-1.0

//! What a SearchText request that names its query by a `QueryId` may carry BESIDE
//! the id.
//!
//! An id stands for a query another call already asked, shaped and sized, so
//! neither the other way of naming that query, nor the shape it was asked in, nor the
//! size of the answer may accompany it — which is what
//! [`crate::search_text_query_id_conflicting_members`] covers. EVERY
//! other member of `SearchTextRequest` keeps the meaning its own documentation gives
//! it: the page it resumes (`SearchTextRequest$NextToken`), the countries results
//! must be in (`SearchTextFilter$IncludeCountries`), the extra per-result values it
//! asks for (`SearchTextRequest$AdditionalFeatures`), the language results are
//! rendered in, the political view they are attributed under, the tier the call is
//! charged in and the travel mode that shapes relevance.
//!
//! Each test is a TABLE whose rows differ along WHICH member accompanies the id —
//! and, for each, along what that member does to the answer — rather than along one
//! request, and every row is sent both ways: by the id, and by the query term the id
//! carries. The emulator is driven as real HTTP through the same router the front
//! door serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::decode_query_id;

use crate::places_catalog::{
    assert_member_refusal, assert_success, items, place_ids, text, Emulator,
    PRICING_BUCKET_HEADER, WORLD_BOX,
};
use crate::search_text_resumed_query::minted_query;

/// SearchText's route (`POST /v2/search-text`, this crate's `OPERATIONS.md`).
const SEARCH_TEXT: &str = "/v2/search-text";

/// The query whose Suggest-minted id every row resumes: a category term the seeded
/// catalog holds places for in more than one country, so a row that filters by
/// country has something to exclude.
const QUERY: &str = "coffee shop";

/// A search area that excludes nothing, for a request that names its query by its
/// TEXT: SearchText requires exactly one member of the area group of a request that
/// says where to search (`SearchTextRequest$BiasPosition`), which
/// [`crate::search_text_resumed_query`] covers. A request that names its query by
/// an id may name one of the group too, and is answered inside the area its id
/// retained when it names none — so the rows here carry none of this.
pub(crate) fn world_area() -> Value {
    json!({"Filter": {"BoundingBox": WORLD_BOX}})
}

/// `base` with the members of `extra` written over it, merging `Filter` member by
/// member so a row's filter and the search area can live in the same request.
pub(crate) fn merged(base: &Value, extra: &Value) -> Value {
    let mut body = base.clone();
    let members = body.as_object_mut().expect("an object body");
    for (name, value) in extra.as_object().expect("an object fragment") {
        match (members.get_mut(name), value.as_object()) {
            (Some(Value::Object(held)), Some(added)) => {
                for (nested, value) in added {
                    held.insert(nested.clone(), value.clone());
                }
            }
            _ => {
                members.insert(name.clone(), value.clone());
            }
        }
    }
    body
}

/// What a member does to the places the answer holds, relative to the whole answer
/// the same query gives with no member of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Effect {
    /// Every place of the answer, in the same order: a member that shapes how a
    /// result is RENDERED, priced or ranked selects none of them away.
    EveryMatch,
    /// Only the places in the named country (`Address.Country.Code3`), which is
    /// fewer than the whole answer.
    OnlyIn(&'static str),
}

/// A row of the member table: the member set beside the query, and what it does.
struct MemberRow {
    case: &'static str,
    /// The request members this row adds beside the one that names the query.
    member: Value,
    effect: Effect,
}

/// `Address.Country.Code3` of one result item.
pub(crate) fn country(item: &Value) -> String {
    item.get("Address")
        .and_then(|address| address.get("Country"))
        .map(|country| text(country, "Code3"))
        .unwrap_or_default()
}

/// Every member `SearchTextRequest` declares that an id ADMITS beside it and that
/// selects or renders the places of the answer, as `smithy_query` (query=shape,
/// shape=SearchTextRequest) lists them: `Filter.IncludeCountries`,
/// `AdditionalFeatures`, `Language`, `PoliticalView`, `IntendedUse`, `TravelMode` and
/// `Key`.
///
/// The members an id does not admit beside it — `QueryText`, the other way of naming
/// the query, the page size and the bias position — are covered by
/// [`crate::search_text_query_id_conflicting_members`], which also covers the
/// members of the search-area group an id DOES admit; `Key` is bound
/// to the query string (`@httpQuery("key")`) and carries authorization rather than
/// any part of the query, so it is no member of a request body. `NextToken` resumes
/// a page of an answer that does not fit one, which the paging suites cover for the
/// query the id stands for.
fn rows() -> Vec<MemberRow> {
    vec![
        MemberRow {
            // `SearchTextAdditionalFeature`, the enum the list targets, is
            // `TimeZone | Phonemes | Access | Contact | CrossReferences`.
            case: "additional-features",
            member: json!({"AdditionalFeatures": ["Contact", "TimeZone", "Access"]}),
            effect: Effect::EveryMatch,
        },
        MemberRow {
            case: "language",
            member: json!({"Language": "fr"}),
            effect: Effect::EveryMatch,
        },
        MemberRow {
            case: "political-view",
            member: json!({"PoliticalView": "FR"}),
            effect: Effect::EveryMatch,
        },
        MemberRow {
            // `SearchTextIntendedUse` is `SingleUse | Storage`.
            case: "intended-use-single-use",
            member: json!({"IntendedUse": "SingleUse"}),
            effect: Effect::EveryMatch,
        },
        MemberRow {
            case: "intended-use-storage",
            member: json!({"IntendedUse": "Storage"}),
            effect: Effect::EveryMatch,
        },
        MemberRow {
            // `SearchTextTravelMode` is `Car | Scooter | Truck`.
            case: "travel-mode",
            member: json!({"TravelMode": "Truck"}),
            effect: Effect::EveryMatch,
        },
        MemberRow {
            // `CountryCodeList` takes "either their alpha-2 or alpha-3 character
            // codes" (`SearchTextFilter$IncludeCountries`).
            case: "include-countries-alpha-3",
            member: json!({"Filter": {"IncludeCountries": ["USA"]}}),
            effect: Effect::OnlyIn("USA"),
        },
        MemberRow {
            case: "include-countries-alpha-2",
            member: json!({"Filter": {"IncludeCountries": ["FR"]}}),
            effect: Effect::OnlyIn("FRA"),
        },
    ]
}

/// A resumed query carries every member the id admits beside it, and each of them
/// means the same thing beside a `QueryId` as beside the query term the id stands
/// for: the request is ANSWERED, and the id and the term answer identically, member
/// for member.
#[tokio::test]
async fn a_resumed_query_keeps_every_member_the_id_admits_beside_it() {
    let emulator = Emulator::new();
    let (query_id, term) = minted_query(&emulator, QUERY).await;
    let area = world_area();

    // The whole answer: the id alone, which says nothing of its own about where to
    // search. Each row below is read against it.
    let whole = emulator
        .post_ok("whole-answer", SEARCH_TEXT, &json!({"QueryId": query_id}))
        .await;
    let all = place_ids(&whole);
    assert!(
        all.len() > 2,
        "case whole-answer: expected the resumed query {term:?} to answer with several places, \
         got {all:?}"
    );
    assert!(
        whole.get("NextToken").is_none(),
        "case whole-answer: expected the default page to hold the whole answer, got {whole}"
    );

    for row in rows() {
        let body = merged(&json!({"QueryId": query_id}), &row.member);
        let by_id = emulator.post(SEARCH_TEXT, &body).await;
        assert_success(row.case, &by_id);

        // The same request with the query named by the TERM the id carries, over a
        // search area that excludes nothing — the one such a request has to name: a
        // `QueryId` "will preform a SearchText query with the improved query terms
        // for the original query" (`SearchTextRequest$QueryId`), so nothing about
        // the rest of the request may depend on which member named the query.
        let twin = merged(&merged(&json!({"QueryText": term}), &area), &row.member);
        let by_text = emulator.post(SEARCH_TEXT, &twin).await;
        assert_success(row.case, &by_text);
        assert_eq!(
            by_id.json(),
            by_text.json(),
            "case {}: expected the id and the term it carries to answer identically, got {} \
             for the id and {} for the term",
            row.case,
            by_id.json(),
            by_text.json()
        );
        assert_eq!(
            by_id.header(PRICING_BUCKET_HEADER),
            by_text.header(PRICING_BUCKET_HEADER),
            "case {}: expected the same pricing tier whichever member named the query, got {:?} \
             for the id and {:?} for the term",
            row.case,
            by_id.header(PRICING_BUCKET_HEADER),
            by_text.header(PRICING_BUCKET_HEADER)
        );

        let answered = by_id.json();
        let ids = place_ids(&answered);
        match row.effect {
            Effect::EveryMatch => assert_eq!(
                ids, all,
                "case {}: expected the whole answer, expected {all:?}, got {ids:?}",
                row.case
            ),
            Effect::OnlyIn(code) => {
                assert!(
                    !ids.is_empty() && ids.len() < all.len(),
                    "case {}: expected some but not all of the {} matches, got {ids:?}",
                    row.case,
                    all.len()
                );
                for item in items(&answered) {
                    assert_eq!(
                        country(&item),
                        code,
                        "case {}: expected every place to be in {code}, got {:?} for {:?}",
                        row.case,
                        country(&item),
                        text(&item, "Title")
                    );
                }
                for id in &ids {
                    assert!(
                        all.contains(id),
                        "case {}: expected every place the filter keeps to be a match of the \
                         query, got {id:?}",
                        row.case
                    );
                }
            }
        }
    }
}

/// The members that shape how a result is RENDERED or priced do so on a resumed
/// query too: the extra values asked for are reported, the political view asked for
/// is echoed, and a request that declares `IntendedUse: Storage` is charged in
/// another tier than one that does not — none of which is dropped because an id
/// named the query.
#[tokio::test]
async fn a_resumed_query_renders_and_prices_by_the_members_it_carries() {
    let emulator = Emulator::new();
    let (query_id, _) = minted_query(&emulator, QUERY).await;
    let resumed = |extra: Value| merged(&json!({"QueryId": query_id}), &extra);

    // `AdditionalFeatures` is "a list of optional additional parameters, such as
    // time zone, that can be requested for each result": what it asks for is
    // reported, and what it does not ask for is not.
    let asked = emulator
        .post_ok(
            "additional-features",
            SEARCH_TEXT,
            &resumed(json!({"AdditionalFeatures": ["Contact", "TimeZone"]})),
        )
        .await;
    for (feature, member) in [("Contact", "Contacts"), ("TimeZone", "TimeZone")] {
        assert!(
            items(&asked)
                .iter()
                .any(|item| item.get(member).is_some()),
            "case additional-features: expected {member:?} on a result when the resumed query \
             asks for {feature:?}, got {asked}"
        );
    }
    let unasked = emulator
        .post_ok("no-additional-features", SEARCH_TEXT, &resumed(json!({})))
        .await;
    for member in ["Contacts", "TimeZone"] {
        assert!(
            items(&unasked).iter().all(|item| item.get(member).is_none()),
            "case no-additional-features: expected no {member:?} when the resumed query asks \
             for none, got {unasked}"
        );
    }

    // A `PoliticalView` is echoed on every result in the alpha-3 form the items
    // model (`CountryCode3`), whichever accepted form it was asked with.
    for (case, requested, expected) in [("alpha-2", "FR", "FRA"), ("alpha-3", "JPN", "JPN")] {
        let viewed = emulator
            .post_ok(case, SEARCH_TEXT, &resumed(json!({"PoliticalView": requested})))
            .await;
        let returned = items(&viewed);
        assert!(
            !returned.is_empty(),
            "case {case}: expected a political view to leave the resumed query's results, \
             got {viewed}"
        );
        for item in returned {
            assert_eq!(
                text(&item, "PoliticalView"),
                expected,
                "case {case}: expected the view echoed as {expected}, got {:?}",
                text(&item, "PoliticalView")
            );
        }
    }

    // "When storing SearchText responses, you must set this field to Storage …
    // These requests will be charged at a higher rate" (`SearchTextRequest`
    // `$IntendedUse`): the tier a storing request is charged in is not the tier a
    // single-use one is.
    let single_use = emulator.post(SEARCH_TEXT, &resumed(json!({}))).await;
    assert_success("intended-use-default", &single_use);
    let declared = emulator
        .post(SEARCH_TEXT, &resumed(json!({"IntendedUse": "SingleUse"})))
        .await;
    assert_success("intended-use-single-use", &declared);
    let storage = emulator
        .post(SEARCH_TEXT, &resumed(json!({"IntendedUse": "Storage"})))
        .await;
    assert_success("intended-use-storage", &storage);
    assert_eq!(
        single_use.header(PRICING_BUCKET_HEADER),
        declared.header(PRICING_BUCKET_HEADER),
        "case intended-use-default: expected an absent IntendedUse to be charged like \
         SingleUse, got {:?} and {:?}",
        single_use.header(PRICING_BUCKET_HEADER),
        declared.header(PRICING_BUCKET_HEADER)
    );
    assert_ne!(
        storage.header(PRICING_BUCKET_HEADER),
        single_use.header(PRICING_BUCKET_HEADER),
        "case intended-use-storage: expected a storing resumed query to be charged in another \
         tier than a single-use one, got {:?} for both",
        storage.header(PRICING_BUCKET_HEADER)
    );
}

/// Suggest's route, which mints the `QueryId` a resumed query is named by.
const SUGGEST: &str = "/v2/suggest";

/// `NextToken` is "a unique pagination token for each page"
/// (`SearchTextRequest$NextToken`), and a page belongs to the QUERY it was issued
/// for: a token issued for ANOTHER query — the free-form search of the term the id
/// stands for, which is a query of no declared kind and so selects other places
/// ([`crate::search_text_resumed_query_kind`]) — names no page of the resumed query
/// and is refused, whichever page of that other query it names.
///
/// A resuming request names no page size of its own — `MaxResults` is a member an id
/// does NOT admit beside it
/// ([`crate::search_text_query_id_conflicting_members`]) — so it is served the
/// documented default of 20, and a resumed query the catalog answers with fewer
/// places than that default is served whole, with no cursor to carry on from.
///
/// The rows differ along the page of the foreign query the refused token names (the
/// first, and the one after it).
#[tokio::test]
async fn a_token_another_query_issued_names_no_page_of_a_resumed_query() {
    let emulator = Emulator::new();
    let area = world_area();

    let suggested = emulator
        .post_ok(
            "mint",
            SUGGEST,
            &merged(&json!({"QueryText": QUERY}), &area),
        )
        .await;
    let query_id = items(&suggested)
        .iter()
        .filter_map(|item| item.get("Query").map(|query| text(query, "QueryId")))
        .find(|id| !id.is_empty())
        .unwrap_or_else(|| panic!("case mint: expected Suggest to mint a QueryId, got {suggested}"));
    let term = decode_query_id(&query_id)
        .unwrap_or_else(|| panic!("case mint: expected {query_id:?} to be an id this service issued"))
        .term;

    // The whole answer of the resumed query: it is served inside the documented
    // default page, because the request names no size of its own.
    let whole = emulator
        .post_ok("whole-answer", SEARCH_TEXT, &json!({"QueryId": query_id}))
        .await;
    let all = place_ids(&whole);
    assert!(
        all.len() > 2,
        "case whole-answer: expected the resumed query {term:?} to answer with several places, \
         got {all:?}"
    );
    assert!(
        all.len() <= 20 && whole.get("NextToken").is_none(),
        "case whole-answer: expected the {} places of the resumed query to be served whole \
         inside the documented default page, with no cursor to carry on from, got {whole}",
        all.len()
    );

    // The same query named by its TEXT, paged one place at a time: it is a query of
    // its own, and the tokens it hands out are tokens of THAT query.
    let by_text = |size: i64| {
        merged(
            &merged(&json!({"QueryText": term.clone()}), &area),
            &json!({"MaxResults": size}),
        )
    };
    let first = emulator
        .post_ok("another-query-first-page", SEARCH_TEXT, &by_text(1))
        .await;
    let after_first = text(&first, "NextToken");
    assert!(
        !after_first.is_empty(),
        "case another-query-first-page: expected the free-form search of {term:?} to hand out a \
         token of its own, got {first}"
    );
    let second = emulator
        .post_ok(
            "another-query-second-page",
            SEARCH_TEXT,
            &merged(&by_text(1), &json!({"NextToken": after_first.clone()})),
        )
        .await;
    let after_second = text(&second, "NextToken");
    assert!(
        !after_second.is_empty(),
        "case another-query-second-page: expected a NextToken after the second place of the \
         free-form search of {term:?}, got {second}"
    );

    // Neither of those tokens names a page of the resumed query: the cursor belongs
    // to the query that issued it, so the resuming request is refused on it rather
    // than carried on at that offset.
    for (case, foreign) in [
        ("after-the-first", after_first),
        ("after-the-second", after_second),
    ] {
        let refused = emulator
            .post(
                SEARCH_TEXT,
                &json!({"QueryId": query_id, "NextToken": foreign}),
            )
            .await;
        assert_member_refusal(
            case,
            &refused,
            "NextToken",
            "'NextToken' must be a valid token.",
        );
    }
}

