// SPDX-License-Identifier: CC0-1.0

//! Which use cases a record reports, and what a record that states NONE reports.
//!
//! The rule under test: `useCases` is "[u]se cases associated with the listing, describing
//! scenarios where the product can be applied", required and `@length(..100)`, and `UseCase`
//! requires a `value`, a `displayName` and a `description`
//! (`smithy_query(query="operation",operation="GetListing")`,
//! `smithy_query(query="shape",shape="UseCase")`). A use case is therefore content the
//! RECORD states: a detail read carries exactly the use cases the catalog holds for the
//! record the requested id names, each as stated — and the EMPTY list for a record whose
//! seller stated none, rather than a scenario the seller never advertised.
//!
//! What follows from it, and is asserted here over the whole catalog:
//!
//! * every record reports the member, so a client always reads a list;
//! * the catalog holds records of both forms — records that state use cases and records that
//!   state none — so the empty form a client branches on is reachable through the API;
//! * the summary a search result carries names the same use cases as the detail view of the
//!   same record, for both forms;
//! * what is DERIVED from a record's use cases follows the record: the case studies
//!   `ListListingAttributes` pages over are one per use case stated, and a record that states
//!   none reports no case study and no case-study summary;
//! * reading a record again reports the same list, because the list is held rather than
//!   composed per call.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table
//! and the handlers are all exercised end to end.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_drilldown::{array, ok, router, text};
use crate::detail_view_own_record::whole_catalog_paged;

/// The page size a read that is not testing pagination asks for: `MaxResults` is
/// `@range(1..100)`, so one page carries every attribute of a listing.
const WHOLE_PAGE: i64 = 100;

/// The `value` of each use case a detail view reports, in the order it reports them.
fn stated_values(listing: &Value) -> Vec<String> {
    array(listing, "useCases")
        .iter()
        .filter_map(|entry| entry.get("useCase").map(|use_case| text(use_case, "value")))
        .collect()
}

/// The `value` of each use case a listing SUMMARY names, in the order it names them.
fn summarised_values(summary: &Value) -> Vec<String> {
    summary
        .get("useCaseSummary")
        .map(|use_cases| array(use_cases, "useCases"))
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.get("useCase").map(|use_case| text(use_case, "value")))
        .collect()
}

/// Every case study one listing reports, read in one page.
async fn case_studies(router: &MultiServiceRouter, listing_id: &str) -> Vec<Value> {
    let body = ok(
        router,
        "listListingAttributes",
        &json!({
            "listingId": listing_id,
            "attributeTypes": ["CASE_STUDY"],
            "maxResults": WHOLE_PAGE,
        }),
    )
    .await;
    array(&body, "listingAttributes")
}

/// RULE: a detail read reports exactly the use cases the record it names states — each with
/// its three required members and stated once — and the empty list for a record that states
/// none; the summary a search result carries names the same ones, and a second read reports
/// the same list.
///
/// Rows: every listing the catalog holds, across all its seeding tiers; they differ along
/// what the rule generalises over — whether the record states use cases at all, how many it
/// states, and which tier wrote it.
#[tokio::test]
async fn a_record_reports_only_the_use_cases_it_states() {
    let router = router();
    let summaries = whole_catalog_paged(&router).await;

    let mut stating: Vec<String> = Vec::new();
    let mut silent: Vec<String> = Vec::new();
    for summary in &summaries {
        let listing_id = text(summary, "listingId");
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        assert!(
            listing.get("useCases").and_then(Value::as_array).is_some(),
            "case {listing_id}: the required member must be reported as a list, got {listing}"
        );

        let mut values: BTreeSet<String> = BTreeSet::new();
        for entry in array(&listing, "useCases") {
            let use_case = entry
                .get("useCase")
                .unwrap_or_else(|| panic!("case {listing_id}: an entry carries its use case"));
            for member in ["value", "displayName", "description"] {
                assert!(
                    !text(use_case, member).trim().is_empty(),
                    "case {listing_id}: {member} is required of a use case, got {use_case}"
                );
            }
            assert!(
                values.insert(text(use_case, "value")),
                "case {listing_id}: a record states each use case once, got {use_case}"
            );
        }

        assert_eq!(
            summarised_values(summary),
            stated_values(&listing),
            "case {listing_id}: the summary must name the use cases the record states, got \
             {summary}"
        );

        match stated_values(&listing).is_empty() {
            true => silent.push(listing_id),
            false => stating.push(listing_id),
        }
    }

    assert!(
        !stating.is_empty() && !silent.is_empty(),
        "case setup: the catalog must hold records that state use cases and records that \
         state none, so both forms of the required list are served, got {} and {}",
        stating.len(),
        silent.len()
    );

    // One record of each form, read again: the list is held, so the second read restates it.
    for listing_id in [&stating[0], &silent[0]] {
        let first = ok(
            &router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        let again = ok(
            &router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        assert_eq!(
            stated_values(&again),
            stated_values(&first),
            "case {listing_id}: a second read must report the same use cases"
        );
    }
}

/// RULE: what is derived from a record's use cases follows the record — one case study per
/// use case the record states — so a record that states none reports no case study and no
/// case-study summary rather than one composed for it.
///
/// Rows: every listing the catalog holds, covering records that state use cases and records
/// that state none.
#[tokio::test]
async fn the_case_studies_of_a_record_follow_the_use_cases_it_states() {
    let router = router();
    let summaries = whole_catalog_paged(&router).await;

    let mut with_studies = 0_usize;
    let mut without = 0_usize;
    for summary in &summaries {
        let listing_id = text(summary, "listingId");
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        let stated = stated_values(&listing).len();
        let studies = case_studies(&router, &listing_id).await;
        assert_eq!(
            studies.len(),
            stated,
            "case {listing_id}: a case study restates one use case the record states, got \
             {} studies for {stated} use cases",
            studies.len()
        );
        match stated {
            0 => {
                assert!(
                    summary.get("caseStudiesSummary").is_none(),
                    "case {listing_id}: a record with no case study announces no summary of \
                     them, got {summary}"
                );
                without += 1;
            }
            _ => with_studies += 1,
        }
    }

    assert!(
        with_studies > 0 && without > 0,
        "case setup: the catalog must hold records with case studies and records with none, \
         got {with_studies} and {without}"
    );
}
