// SPDX-License-Identifier: CC0-1.0

//! What a `SearchListings` page COMPOSES is the catalog's own, and only the authority it
//! publishes an address on is the request's.
//!
//! Two things decide the page a client is shown: WHICH record each position carries, and WHAT
//! each summary announces for the client to dereference. Both are properties of the stored
//! records and of the query:
//!
//! * `listingSummaries` is the `@paginated` items member of a read whose `sortBy` defaults to
//!   `RELEVANCE` and whose `sortOrder` defaults to `DESCENDING`
//!   (`smithy_query(query="operation",operation="SearchListings")`), and the model states no
//!   ranking function, so what it fixes is that a query has ONE ordering over its match set:
//!   position 0 of page 1 is that ordering's head, each page is its prefix from the boundary the
//!   previous page stopped at, and neither moves with the request that asks for it;
//! * `ReviewSourceSummary$sourceUrl` is OPTIONAL — "The URL where you can read the reviews at
//!   their source" — beside the `@required` `sourceName`, `sourceId`, `averageRating` and
//!   `totalReviews` (`smithy_query(query="shape",shape="ReviewSourceSummary")`), so an entry
//!   announces an address exactly where a page of THAT listing's reviews is kept, and the
//!   address is published on the scheme and authority the ANSWERING request arrived on, where
//!   this origin serves it.
//!
//! So one query answered at two authorities answers the same records, in the same order, with
//! the same entries announcing a page and the same record path after the authority — the
//! authority alone differs. This suite pins that pairing, which is what a client refining and
//! paging a search reads: [`crate::search_result_page_composition`] pins the head of the
//! ordering and [`crate::unreviewed_listings_announce_no_reviews_page`] the presence rule, each
//! over one authority; [`crate::announced_address_authority`] pins the authority over one page
//! shape. What none of them covers is that the two are INDEPENDENT of each other — that neither
//! the ranking nor what a summary announces follows the request — which is this suite's rule.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table and
//! the handlers are exercised end to end, and each published address is fetched the way a
//! browser holding one does: anonymously, over the path alone.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::announced_address_authority::{
    assert_summary_addresses, dialled_from, Dialled, DIALLED, SERVED_BASE,
};
use crate::catalog_drilldown::{array, ids, text};
use crate::listing_media_addresses::router_served_at;
use crate::refined_search_pagination::facet_values;
use crate::unreviewed_listings_announce_no_reviews_page::{assert_entry_follows_the_rule, entries};

/// The largest page `SearchListingsInput$maxResults` admits (`@range 1..100`), which is how the
/// whole of a query's ordering is read in one call: the seeded catalog holds fewer listings than
/// that.
const MAX_PAGE: u64 = 100;

/// The page size the composition rows below are read at: smaller than every match set here, so
/// a page is a genuine prefix of its ordering rather than all of it.
const PAGE: u64 = 10;

/// How many summaries of a page have their announced addresses FETCHED per row. Every summary's
/// addresses are asserted; the fetches that prove the address is served at the authority it was
/// announced on are taken on the first few, which keeps the suite's call count bounded.
const FETCHED_PER_ROW: usize = 2;

/// The page sizes a walk is taken at below: one record per page, and a few — both far smaller
/// than any match set here, so every row crosses a page boundary.
const WALKED_AT: [u64; 2] = [1, 3];

/// The authorities each query below is asked at, named by their row in [`DIALLED`] — the one
/// table of authorities this crate keeps. They differ in KIND, which is what the rule
/// generalises over: the socket this process is served on, a port it is not served on but was
/// reached through, and a host AWS publishes its own endpoints at (which cannot lead a fetch
/// back here, so the served socket is published instead).
const ASKED_AT: [&str; 3] = [
    "the served socket itself",
    "a port this process is not served on",
    "an endpoint host AWS publishes its own services at",
];

/// The rows of [`DIALLED`] named by [`ASKED_AT`].
fn asked_at() -> Vec<Dialled> {
    let rows: Vec<Dialled> = DIALLED
        .iter()
        .copied()
        .filter(|row| ASKED_AT.contains(&row.case))
        .collect();
    assert_eq!(
        rows.len(),
        ASKED_AT.len(),
        "case the authority table: every authority named must be a row of DIALLED, got {:?}",
        rows.iter().map(|row| row.case).collect::<Vec<_>>()
    );
    rows
}

/// The queries the composition is read over: the rows differ along what the rule generalises
/// over — the whole catalog, a refinement by a facet value the service itself offers, a keyword
/// query, and a query narrowed to the records the catalog holds reviews of (so a page opens with
/// a summary that announces where they are read as well as with one that announces none).
///
/// The facet value is read off `SearchFacets` rather than written here, so the refinement is one
/// the catalog actually offers.
async fn queries(router: &MultiServiceRouter) -> Vec<(String, Value)> {
    let (category, _count) = facet_values(router, "CATEGORY")
        .await
        .first()
        .cloned()
        .expect("the catalog offers a CATEGORY facet value");
    vec![
        ("the whole catalog".to_string(), json!({})),
        (
            format!("refined by CATEGORY={category}"),
            json!({ "filters": [{ "filterType": "CATEGORY", "filterValues": [category] }] }),
        ),
        (
            "a keyword query".to_string(),
            json!({ "searchText": "data" }),
        ),
        (
            "the records this catalog holds reviews of".to_string(),
            json!({
                "filters": [{
                    "filterType": "MIN_AVERAGE_CUSTOMER_RATING",
                    "filterValues": ["3.0"],
                }],
            }),
        ),
    ]
}

/// One `SearchListings` page, asked for as a client that reached this emulator the way `row`
/// states, at page size `max_results` and from `token` where one was handed out.
async fn page_asked_at(
    router: &MultiServiceRouter,
    row: Dialled,
    query: &Value,
    max_results: u64,
    token: Option<&str>,
) -> Value {
    let mut input = query.clone();
    input["maxResults"] = json!(max_results);
    if let Some(token) = token {
        input["nextToken"] = json!(token);
    }
    dialled_from(
        router,
        row.host_header,
        row.target_authority,
        "searchListings",
        &input,
    )
    .await
}

/// The continuation token a page handed out, which is how the next page of the same query is
/// asked for.
fn continuation(page: &Value) -> Option<String> {
    page.get("nextToken")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// What one summary of a page COMPOSES, with the authority it was announced on removed: the
/// record it carries, what each of its review entries states, and the path of each address it
/// publishes.
///
/// Everything here is a property of the RECORD, so two authorities answering one query have to
/// compose it identically — which is what comparing this value across authorities asserts.
#[derive(Debug, PartialEq, Eq)]
struct Composed {
    /// The listing this position carries.
    listing_id: String,
    /// One entry per review source, as `(sourceId, totalReviews, announces a page)`.
    entries: Vec<(String, i64, bool)>,
    /// The path of each address the summary publishes, in the order it publishes them: what is
    /// left of the address once the authority it was announced on is taken off it.
    record_paths: Vec<String>,
}

/// The part of a published address AFTER the authority, which is the RECORD's own part of it.
fn record_path(case: &str, base: &str, url: &str) -> String {
    url.strip_prefix(base)
        .unwrap_or_else(|| {
            panic!("case {case}: expected an address published on {base:?}, got {url:?}")
        })
        .to_string()
}

/// RULE, over one summary of one answered page: it announces its own listing's logo and the
/// reviews page of every source that keeps one, on the authority this request arrived on, and
/// each entry announces an address exactly where a page of this listing's reviews is kept.
///
/// Returns what the summary composed, with the authority taken off every address, and counts the
/// entries that announced a page and those that announced none into `announcing` / `silent`, so
/// the caller can require its table to have met both kinds.
async fn composed_summary(
    router: &MultiServiceRouter,
    case: &str,
    row: Dialled,
    summary: &Value,
    fetch_documents: bool,
    announcing: &mut usize,
    silent: &mut usize,
) -> Composed {
    let listing_id = text(summary, "listingId");
    let case = format!("{case} {listing_id}");
    assert_summary_addresses(
        router,
        &case,
        row.expected_base,
        row.stated(),
        summary,
        fetch_documents,
    )
    .await;

    let mut composed = Composed {
        listing_id: listing_id.clone(),
        entries: Vec::new(),
        record_paths: vec![record_path(
            &case,
            row.expected_base,
            &text(summary, "logoThumbnailUrl"),
        )],
    };
    for entry in entries(summary) {
        let announces =
            assert_entry_follows_the_rule(&case, row.expected_base, &listing_id, &entry);
        if announces {
            *announcing += 1;
        } else {
            *silent += 1;
        }
        if let Some(url) = &entry.source_url {
            composed
                .record_paths
                .push(record_path(&case, row.expected_base, url));
        }
        composed
            .entries
            .push((entry.source_id, entry.total_reviews, announces));
    }
    composed
}

/// RULE: the page a query composes is the catalog's own — the same records in the same order,
/// the same entries announcing a page of reviews, and the same record path after the authority —
/// whichever authority the client asked for it at; only the authority each published address
/// names follows the request, and it is the one that request arrived on.
///
/// Rows: every query of [`queries`] crossed with every authority of [`asked_at`], on the first
/// page of a walk and on the page its continuation token leads to — so the rule is asserted at a
/// page boundary as well as at the head of the ordering.
#[tokio::test]
async fn one_query_composes_one_page_whatever_authority_asked_for_it() {
    let router = router_served_at(SERVED_BASE);
    let rows = asked_at();
    let (mut announcing, mut silent) = (0_usize, 0_usize);
    let mut continued = 0_usize;

    for (query_case, query) in queries(&router).await {
        // What the first authority of the table composed, which every other authority's answer
        // for the same query is compared against.
        let mut reference: Option<Vec<Vec<Composed>>> = None;
        for row in &rows {
            let case = format!("{query_case} dialled {:?}", row.case);
            // The first page, and the page the token it handed out leads to: a continuation
            // token names a query, so the page it leads to is composed from the same records.
            let mut pages: Vec<Vec<Composed>> = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let page = page_asked_at(&router, *row, &query, PAGE, token.as_deref()).await;
                let summaries = array(&page, "listingSummaries");
                assert!(
                    !summaries.is_empty(),
                    "case {case}: the seeded catalog must answer this query with summaries, got \
                     {page}"
                );
                let mut composed: Vec<Composed> = Vec::new();
                for (position, summary) in summaries.iter().enumerate() {
                    composed.push(
                        composed_summary(
                            &router,
                            &case,
                            *row,
                            summary,
                            position < FETCHED_PER_ROW,
                            &mut announcing,
                            &mut silent,
                        )
                        .await,
                    );
                }
                pages.push(composed);
                token = continuation(&page);
                if token.is_none() || pages.len() == 2 {
                    break;
                }
            }
            if pages.len() == 2 {
                continued += 1;
            }
            match &reference {
                None => reference = Some(pages),
                Some(reference) => assert_eq!(
                    &pages, reference,
                    "case {case}: the records a query composes, their review entries and the \
                     record path of every address they publish may not follow the authority the \
                     request arrived on, got {pages:?} against {reference:?}"
                ),
            }
        }
    }

    assert!(
        announcing > 0 && silent > 0,
        "case the query table: the rows must have met an entry that announces where its reviews \
         are read and one that announces none, got {announcing} announcing and {silent} silent"
    );
    assert!(
        continued > 0,
        "case the query table: the rows must have compared a page reached through a continuation \
         token, got {continued}"
    );
}

/// RULE: a query has ONE ordering over its match set, so page 1 opens with that ordering's head
/// and each page continues it from the boundary the page before stopped at — whatever page size
/// the client asks for, and whatever authority it asks at. The ranking is the catalog's, so the
/// request cannot move it.
///
/// Rows: every query of [`queries`] crossed with every authority of [`asked_at`] and both page
/// sizes of [`WALKED_AT`], each walk compared against the one ordering read as a single largest
/// page — read at an authority OTHER than the one the walk is taken at, so a ranking that
/// followed the request would fail here.
#[tokio::test]
async fn page_one_opens_with_the_head_of_the_one_ordering_a_query_has() {
    let router = router_served_at(SERVED_BASE);
    let rows = asked_at();
    let read_at = *rows
        .last()
        .expect("the authority table names the authority the ordering is read at");

    for (query_case, query) in queries(&router).await {
        // The whole of this query's ordering, read in one largest page at ONE authority.
        let whole = page_asked_at(&router, read_at, &query, MAX_PAGE, None).await;
        let ordering = ids(&array(&whole, "listingSummaries"), "listingId");
        assert!(
            ordering.len() > WALKED_AT.iter().copied().max().unwrap_or_default() as usize,
            "case {query_case}: the query must match more listings than a walked page carries, \
             got {ordering:?}"
        );

        for row in &rows {
            for max_results in WALKED_AT {
                let case = format!(
                    "{query_case} dialled {:?} maxResults={max_results}",
                    row.case
                );
                let first = page_asked_at(&router, *row, &query, max_results, None).await;
                let page = ids(&array(&first, "listingSummaries"), "listingId");
                let head: Vec<String> = ordering
                    .iter()
                    .take(max_results as usize)
                    .cloned()
                    .collect();
                assert_eq!(
                    page, head,
                    "case {case}: page 1 must open with the head of this query's one ordering, \
                     expected {head:?}, got {page:?}"
                );

                let Some(token) = continuation(&first) else {
                    panic!(
                        "case {case}: a page smaller than the match set must hand out a \
                         continuation token, got {first}"
                    );
                };
                let next = page_asked_at(&router, *row, &query, max_results, Some(&token)).await;
                let walked: Vec<String> = page
                    .iter()
                    .cloned()
                    .chain(ids(&array(&next, "listingSummaries"), "listingId"))
                    .collect();
                let expected: Vec<String> =
                    ordering.iter().take(walked.len()).cloned().collect();
                assert_eq!(
                    walked, expected,
                    "case {case}: the page a token leads to must continue the ordering from the \
                     boundary the page before stopped at, expected {expected:?}, got {walked:?}"
                );
            }
        }
    }
}
