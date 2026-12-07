// SPDX-License-Identifier: CC0-1.0

//! What a `SearchListings` RESULT PAGE restates about the catalog it pages over: which record
//! each review source of a row reports about, what rating each of them reports, and which
//! record the page ranks first.
//!
//! Three rules, all of them properties of the catalog's own records rather than of one query:
//!
//! * a review entry announces where its reviews are READ exactly where the source it names
//!   keeps a page of THAT listing's reviews — the marketplace's own source, holding at least
//!   one review of it — and announces nothing otherwise; and customer reviews are the
//!   EXCEPTION in a catalog of this breadth, so most rows of a page carry no "read the reviews"
//!   link at all, which is what the absent optional member tells a client
//!   (`ReviewSourceSummary$sourceUrl`, "The URL where you can read the reviews at their
//!   source", OPTIONAL beside the required `sourceName`, `sourceId`, `averageRating` and
//!   `totalReviews` —
//!   `smithy_query(query="shape",shape="ReviewSummary,ReviewSourceSummary,ReviewSourceId")`);
//! * each entry's `averageRating` ("The average customer rating") is the average over the
//!   reviews THAT source holds (`totalReviews`, "The total number of customer reviews"), so two
//!   sources reporting about one listing report ratings of their own, and the listing-level
//!   rating `sortBy=AVERAGE_CUSTOMER_RATING` and the `MIN`/`MAX_AVERAGE_CUSTOMER_RATING`
//!   filters select by is the review-count-weighted mean across a record's entries;
//! * position 0 of page 1 is the TOP-RANKED match of the whole match set under the sort the
//!   request asked for (`sortBy` default `RELEVANCE`, `sortOrder` default `DESCENDING`), the
//!   same record a repeated call answers there, and the pages of a walk restate that one
//!   ordering — so a client that reads the first result, or pages the match set, is answered
//!   from one stable ranking rather than from a fresh one per call.
//!
//! [`crate::review_source_entries_announce_served_pages`] pins the per-entry announcing rule
//! over the authorities a client can state, and [`crate::refined_search_pagination`] pins that
//! a walk visits every match once; this suite adds what neither covers: the proportions of the
//! catalog the first rule implies, the per-source ratings the second one is about, and the HEAD
//! of page 1 the third one fixes.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table,
//! input validation and the handlers are exercised end to end.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::state::{
    serves_the_reviews_of, REVIEW_SOURCE,
};

use crate::catalog_drilldown::{array, average_rating, call, ids, ok, router, text};

/// `SearchListingsInput$maxResults` is `@range 1..100`, so one page of this size carries the
/// whole seeded catalog.
const MAX_PAGE: u64 = 100;

/// How close two readings of one rating have to be to count as the same value: the ratings are
/// carried as decimal strings and recombined as a weighted mean, so the comparison is made to
/// within a rounding step rather than bit for bit.
const RATING_TOLERANCE: f64 = 1e-9;

/// One review entry of one row, as the response states it.
#[derive(Debug, Clone)]
struct Entry {
    source_id: String,
    average_rating: f64,
    total_reviews: i64,
    announces_a_page: bool,
}

/// The review entries of a listing summary (or of a `GetListing` answer).
fn entries(summary: &Value) -> Vec<Entry> {
    let Some(review_summary) = summary.get("reviewSummary") else {
        return Vec::new();
    };
    array(review_summary, "reviewSourceSummaries")
        .iter()
        .map(|source| Entry {
            source_id: text(source, "sourceId"),
            average_rating: text(source, "averageRating").parse().unwrap_or(f64::NAN),
            total_reviews: source
                .get("totalReviews")
                .and_then(Value::as_i64)
                .unwrap_or_default(),
            announces_a_page: source.get("sourceUrl").is_some(),
        })
        .collect()
}

/// One page of listing summaries for `query`, at the page size `max_results`.
async fn search(router: &MultiServiceRouter, query: &Value, max_results: u64) -> Vec<Value> {
    let mut input = query.clone();
    input["maxResults"] = json!(max_results);
    let body = ok(router, "searchListings", &input).await;
    array(&body, "listingSummaries")
}

/// The whole seeded catalog, as one page of listing summaries.
async fn whole_catalog(router: &MultiServiceRouter) -> Vec<Value> {
    let summaries = search(router, &json!({}), MAX_PAGE).await;
    assert!(
        summaries.len() > 1,
        "case setup: the seeded catalog must report more than one listing, got {}",
        summaries.len()
    );
    summaries
}

/// RULE: an entry announces where its reviews are read exactly where the source it names keeps
/// a page of that listing's reviews, and a record no source holds reviews of announces nothing
/// at all — and that is the ORDINARY row of a catalog this wide, so one page of results carries
/// rows of both kinds with the unreviewed ones in the majority.
///
/// Rows: every listing of the catalog, which spans what the rule generalises over — the source
/// an entry names (the marketplace's own and each outside source the model declares), how many
/// reviews it reports (many, few, none) and how many sources report about one record (none,
/// one, two, three).
#[tokio::test]
async fn a_record_announces_a_reviews_page_only_where_a_source_holds_reviews_of_it() {
    let router = router();
    let summaries = whole_catalog(&router).await;

    let mut with_a_page = 0_usize;
    let mut without_any_reviews = 0_usize;
    let mut outside_sources_reporting_reviews = 0_usize;
    for summary in &summaries {
        let listing_id = text(summary, "listingId");
        let entries = entries(summary);
        for entry in &entries {
            let keeps_a_page =
                serves_the_reviews_of(&entry.source_id) && entry.total_reviews > 0;
            assert_eq!(
                entry.announces_a_page, keeps_a_page,
                "case {listing_id} {}: an entry reporting {} reviews announces where they are \
                 read exactly where this origin keeps that page, got {entry:?}",
                entry.source_id, entry.total_reviews
            );
            if !serves_the_reviews_of(&entry.source_id) && entry.total_reviews > 0 {
                outside_sources_reporting_reviews += 1;
            }
        }
        if entries.iter().any(|entry| entry.announces_a_page) {
            with_a_page += 1;
        }
        if entries.iter().all(|entry| entry.total_reviews == 0) {
            without_any_reviews += 1;
        }
    }

    assert!(
        with_a_page > 0 && outside_sources_reporting_reviews > 0,
        "case the catalog: it must hold records whose reviews this origin keeps a page of, and \
         entries of an outside source reporting reviews it keeps no page for, got {with_a_page} \
         and {outside_sources_reporting_reviews} over {} listings",
        summaries.len()
    );
    assert!(
        without_any_reviews * 2 > summaries.len(),
        "case the catalog: customer reviews are the exception in a catalog this wide, so the \
         records nobody has reviewed, which announce no reviews page, must be most of it, got \
         {without_any_reviews} of {} listings",
        summaries.len()
    );
}

/// RULE: every source reporting about one record reports a rating of ITS OWN, so a record's
/// sources may disagree in either direction, and a source holding none of its reviews averages
/// nothing and reports the zero rating.
///
/// Rows: every listing of the catalog that more than one source reports about, which spans what
/// the rule generalises over — an outside source rating a record above the marketplace's own
/// source, one rating it below, one agreeing with it, and one holding no reviews of it at all.
#[tokio::test]
async fn every_review_source_of_a_record_reports_its_own_rating() {
    let router = router();
    let summaries = whole_catalog(&router).await;

    let mut rated_higher = 0_usize;
    let mut rated_lower = 0_usize;
    let mut agreeing = 0_usize;
    let mut holding_none = 0_usize;
    for summary in &summaries {
        let listing_id = text(summary, "listingId");
        let entries = entries(summary);
        let Some(marketplace) = entries
            .iter()
            .find(|entry| entry.source_id == REVIEW_SOURCE.0)
        else {
            continue;
        };
        for entry in entries.iter().filter(|entry| !serves_the_reviews_of(&entry.source_id)) {
            assert!(
                (0.0..=5.0).contains(&entry.average_rating),
                "case {listing_id} {}: a rating is a value of the 0.0-5.0 range the \
                 MIN/MAX_AVERAGE_CUSTOMER_RATING filters bound, got {}",
                entry.source_id,
                entry.average_rating
            );
            if entry.total_reviews == 0 {
                assert_eq!(
                    entry.average_rating, 0.0,
                    "case {listing_id} {}: a source holding none of this record's reviews \
                     averages nothing, so it reports the zero rating, got {}",
                    entry.source_id, entry.average_rating
                );
                holding_none += 1;
                continue;
            }
            if entry.average_rating > marketplace.average_rating {
                rated_higher += 1;
            } else if entry.average_rating < marketplace.average_rating {
                rated_lower += 1;
            } else {
                agreeing += 1;
            }
        }
    }

    assert!(
        rated_higher > 0 && rated_lower > 0 && agreeing > 0 && holding_none > 0,
        "case the catalog: its records must span the ways an outside source can rate one — above \
         the marketplace's own source, below it, in agreement with it, and holding none of its \
         reviews — got higher {rated_higher}, lower {rated_lower}, agreeing {agreeing}, holding \
         none {holding_none}"
    );
}

/// The bounds the rating filters are driven over: both ends of the range the filters document
/// and values inside it.
///
/// Source: `SearchFilter$filterValues` — the range filters "accept a single value between 0.0
/// and 5.0" (`smithy_query(query="shape",shape="SearchFilter")`).
const RATING_BOUNDS: &[&str] = &["0.0", "1.0", "2.5", "3.0", "4.0", "4.5", "5.0"];

/// The bounds past each end of that range, which name no rating and are refused.
const RATING_BOUNDS_PAST_THE_RANGE: &[&str] = &["-0.1", "5.1"];

/// RULE: the rating a record is SELECTED and SORTED by is the review-count-weighted mean of
/// what its sources report, so a rating filter admits exactly the records whose mean satisfies
/// it and the rating ordering runs over that same value.
///
/// Rows: every published bound of the documented rating range ([`RATING_BOUNDS`]) as a minimum
/// and as a maximum, plus the two directions of the rating sort, over the whole catalog.
#[tokio::test]
async fn the_rating_a_record_is_filtered_and_sorted_by_is_the_weighted_mean_of_its_sources() {
    let router = router();
    let catalog = whole_catalog(&router).await;
    // What the rule says each record's rating is, read off the entries the response states.
    let rating_of: Vec<(String, f64)> = catalog
        .iter()
        .map(|summary| {
            let entries = entries(summary);
            let weighted: f64 = entries
                .iter()
                .filter(|entry| entry.total_reviews > 0)
                .map(|entry| entry.average_rating * entry.total_reviews as f64)
                .sum();
            let reviews: f64 = entries
                .iter()
                .filter(|entry| entry.total_reviews > 0)
                .map(|entry| entry.total_reviews as f64)
                .sum();
            let mean = if reviews > 0.0 { weighted / reviews } else { 0.0 };
            (text(summary, "listingId"), mean)
        })
        .collect();

    for summary in &catalog {
        let listing_id = text(summary, "listingId");
        let (_, expected) = rating_of
            .iter()
            .find(|(id, _)| *id == listing_id)
            .expect("every row of the page is a row of the page");
        assert!(
            (average_rating(summary) - expected).abs() < RATING_TOLERANCE,
            "case {listing_id}: the record's rating is the review-count-weighted mean of its \
             sources, expected {expected}, got {}",
            average_rating(summary)
        );
    }

    for bound in RATING_BOUNDS {
        let limit: f64 = bound.parse().expect("the bound is a decimal rating");
        for (filter_type, admits) in [
            ("MIN_AVERAGE_CUSTOMER_RATING", true),
            ("MAX_AVERAGE_CUSTOMER_RATING", false),
        ] {
            let case = format!("{filter_type}={bound}");
            let selected = search(
                &router,
                &json!({
                    "filters": [{ "filterType": filter_type, "filterValues": [bound] }],
                }),
                MAX_PAGE,
            )
            .await;
            let selected = ids(&selected, "listingId");
            let expected: Vec<String> = rating_of
                .iter()
                .filter(|(_, rating)| {
                    if admits {
                        *rating >= limit
                    } else {
                        *rating <= limit
                    }
                })
                .map(|(id, _)| id.clone())
                .collect();
            let mut sorted_selected = selected.clone();
            sorted_selected.sort();
            let mut sorted_expected = expected.clone();
            sorted_expected.sort();
            assert_eq!(
                sorted_selected, sorted_expected,
                "case {case}: the filter must admit exactly the records whose weighted mean \
                 rating satisfies the bound, got {selected:?} against {expected:?}"
            );
        }
    }

    // A bound past either end of the documented range names no rating, so the request is
    // refused for what it says rather than answered with some match set.
    for bound in RATING_BOUNDS_PAST_THE_RANGE {
        for filter_type in ["MIN_AVERAGE_CUSTOMER_RATING", "MAX_AVERAGE_CUSTOMER_RATING"] {
            let case = format!("{filter_type}={bound}");
            let (status, body) = call(
                &router,
                "searchListings",
                &json!({
                    "filters": [{ "filterType": filter_type, "filterValues": [bound] }],
                }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case}: a rating outside the documented range must be refused, got \
                 {status} with {body}"
            );
            assert_eq!(
                body.get("__type").and_then(Value::as_str),
                Some("ValidationException"),
                "case {case}: the refusal must be the modelled ValidationException, got {body}"
            );
        }
    }

    for sort_order in ["DESCENDING", "ASCENDING"] {
        let page = search(
            &router,
            &json!({ "sortBy": "AVERAGE_CUSTOMER_RATING", "sortOrder": sort_order }),
            MAX_PAGE,
        )
        .await;
        let ratings: Vec<f64> = page.iter().map(average_rating).collect();
        for window in ratings.windows(2) {
            let ordered = if sort_order == "ASCENDING" {
                window[0] <= window[1]
            } else {
                window[0] >= window[1]
            };
            assert!(
                ordered,
                "case sortOrder={sort_order}: the rating ordering must run over the weighted \
                 mean of each record's sources, got {ratings:?}"
            );
        }
    }
}

/// One query the head-of-page rule is driven over.
struct Ranking {
    /// What the row is, for every assertion of it.
    case: &'static str,
    /// The `SearchListings` input, minus the sort and paging members the walk sets.
    query: Value,
}

/// The queries the head of page 1 is asserted over: the rows differ along what the rule
/// generalises over — the match set the query selects (the whole catalog, a keyword query
/// matching many records, a two-word query, a facet-refined one, a rating-filtered one and one
/// matching a single record).
fn rankings() -> Vec<Ranking> {
    vec![
        Ranking {
            case: "the whole catalog",
            query: json!({}),
        },
        Ranking {
            case: "a keyword query",
            query: json!({ "searchText": "data" }),
        },
        Ranking {
            case: "a two-word keyword query",
            query: json!({ "searchText": "platform monitoring" }),
        },
        Ranking {
            case: "a fulfillment-refined query",
            query: json!({
                "filters": [{ "filterType": "FULFILLMENT_OPTION_TYPE", "filterValues": ["SAAS"] }],
            }),
        },
        Ranking {
            case: "a rating-filtered query",
            query: json!({
                "filters": [{
                    "filterType": "MIN_AVERAGE_CUSTOMER_RATING",
                    "filterValues": ["3.0"],
                }],
            }),
        },
        Ranking {
            case: "a narrow keyword query",
            query: json!({ "searchText": "firewall" }),
        },
    ]
}

/// RULE: position 0 of page 1 is the top-ranked match of the WHOLE match set under the sort the
/// request asked for, a repeated call answers the same record there, and every page of a walk
/// restates that one ordering.
///
/// Rows: every query of [`rankings`] crossed with both `sortBy` values and both `sortOrder`
/// values and three page sizes (one record, a few, the modelled default), so the head is
/// asserted for a page that carries the whole match set and for pages far smaller than it.
#[tokio::test]
async fn page_one_position_zero_is_the_top_ranked_match_of_the_whole_match_set() {
    let router = router();
    for ranking in rankings() {
        for sort_by in ["RELEVANCE", "AVERAGE_CUSTOMER_RATING"] {
            for sort_order in ["DESCENDING", "ASCENDING"] {
                let mut query = ranking.query.clone();
                query["sortBy"] = json!(sort_by);
                query["sortOrder"] = json!(sort_order);
                let case = format!("{} sortBy={sort_by} sortOrder={sort_order}", ranking.case);

                // The whole match set in the order the query asks for, which one largest page
                // carries: the catalog holds fewer listings than that.
                let whole = search(&router, &query, MAX_PAGE).await;
                assert!(
                    !whole.is_empty(),
                    "case {case}: the query must match listings of the seeded catalog"
                );
                let ranked = ids(&whole, "listingId");

                // The record the ranking puts first is the extremum of the match set under the
                // sort key the request named, and the pages agree on it.
                if sort_by == "AVERAGE_CUSTOMER_RATING" {
                    let ratings: Vec<f64> = whole.iter().map(average_rating).collect();
                    let extremum = ratings
                        .iter()
                        .copied()
                        .fold(f64::NAN, |held, rating| match sort_order {
                            "ASCENDING" => rating.min(held),
                            _ => rating.max(held),
                        });
                    assert!(
                        (ratings[0] - extremum).abs() < RATING_TOLERANCE,
                        "case {case}: position 0 must carry the extreme rating of the match set, \
                         expected {extremum}, got {} (whole set {ratings:?})",
                        ratings[0]
                    );
                }

                for max_results in [1_u64, 3, 25] {
                    let page = ids(&search(&router, &query, max_results).await, "listingId");
                    let expected: Vec<String> = ranked
                        .iter()
                        .take(max_results as usize)
                        .cloned()
                        .collect();
                    assert_eq!(
                        page, expected,
                        "case {case} maxResults={max_results}: page 1 must be the head of the \
                         one ranking the whole match set has, got {page:?} against {expected:?}"
                    );
                }

                // A repeated call answers the same head: the ranking is the catalog's, not one
                // computed afresh per call.
                let again = ids(&search(&router, &query, 1).await, "listingId");
                assert_eq!(
                    again,
                    ranked[..1].to_vec(),
                    "case {case}: a repeated call must answer the same top-ranked record, got \
                     {again:?} against {:?}",
                    &ranked[..1]
                );
            }
        }
    }
}
