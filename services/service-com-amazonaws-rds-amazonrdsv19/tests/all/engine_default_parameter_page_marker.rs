// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PAGES a filtered `DescribeEngineDefaultParameters` report is
//! served in.
//!
//! RULE: the report is `@paginated` with `EngineDefaults.Marker` as its output token, and a
//! `Marker` is "an optional pagination token provided by a previous request. If this parameter
//! is specified, the response includes only records beyond the marker, up to the value
//! specified by MaxRecords" — so the report hands one back exactly while rows remain BEYOND
//! the page it served, after the request's `Filters` have been applied and the page has been
//! cut to `MaxRecords`, and the page it resumes starts at the first row past the last row
//! served. A client looping on the token therefore reads every selected row exactly once, and
//! a page that exhausts its selection carries no token at all — even when it is exactly
//! `MaxRecords` long.
//!
//! The sibling suites own the neighbouring halves: `engine_default_parameters` pins which
//! parameters a family publishes, which filter names it supports and which `MaxRecords` values
//! it serves, and `engine_collation_parameters` the collation half of the published
//! character-set pairs. What is pinned HERE is where a page ends and whether it owes a token.
//!
//! The table spans what the rule generalises over: a selection longer than the page, one
//! exactly as long as the page, one shorter than it, one naming parameters spread across the
//! whole published list rather than a prefix of it, and the whole unfiltered list — which is
//! many pages long.

use service_com_amazonaws_rds_amazonrdsv19::state::MAX_RECORDS_RANGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text};
use crate::engine_default_parameters::{reported, walk_parameter_report};

/// The operation under test.
const ACTION: &str = "DescribeEngineDefaultParameters";

/// The member the report's subject is named by.
const FAMILY_MEMBER: &str = "DBParameterGroupFamily";

/// The family whose published list the pages below are cut from: one release line of the
/// MySQL-compatible engines, whose list is several pages long at the smallest page the model
/// admits.
const FAMILY: &str = "mysql8.0";

/// More pages than this report can answer at the smallest page the model admits, so a token
/// that never clears fails a case rather than hanging it.
const MOST_PAGES: usize = 64;

/// One request: the family, the page size, the `parameter-name` filter where the case carries
/// one, and the token where the walk is resuming.
fn request(
    names: &[String],
    page: usize,
    marker: Option<&str>,
) -> Vec<(String, String)> {
    let mut params = vec![
        (FAMILY_MEMBER.to_string(), FAMILY.to_string()),
        ("MaxRecords".to_string(), page.to_string()),
    ];
    if !names.is_empty() {
        params.push((
            "Filters.Filter.1.Name".to_string(),
            "parameter-name".to_string(),
        ));
        for (position, name) in names.iter().enumerate() {
            params.push((
                format!("Filters.Filter.1.Values.Value.{}", position + 1),
                name.clone(),
            ));
        }
    }
    if let Some(marker) = marker {
        params.push(("Marker".to_string(), marker.to_string()));
    }
    params
}

/// Walk the report for `names` a page of `page` rows at a time: the names it reported in
/// order, and how many pages the walk took.
///
/// The two paging invariants are asserted on every page as it arrives: no page is longer than
/// the page asked for, and a page that still owes a token is a FULL page — a short page that
/// owed one would be a page cut before its selection ran out.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    names: &[String],
    page: usize,
) -> (Vec<String>, usize) {
    let mut collected: Vec<String> = Vec::new();
    let mut marker: Option<String> = None;
    let mut pages = 0usize;
    for _ in 0..MOST_PAGES {
        let body = expect_ok(
            case,
            call(router, ACTION, &request(names, page, marker.as_deref())).await,
        );
        let rows = reported(&body);
        pages += 1;
        marker = optional_text(&body, "Marker");
        assert!(
            rows.len() <= page,
            "case {case:?}: page {pages} carries {} rows, past the {page} asked for",
            rows.len()
        );
        if marker.is_some() {
            assert_eq!(
                rows.len(),
                page,
                "case {case:?}: page {pages} carries {} rows and still owes a Marker",
                rows.len()
            );
        }
        collected.extend(rows.into_iter().map(|row| row.name));
        if marker.is_none() {
            return (collected, pages);
        }
    }
    panic!("case {case:?}: the report never finished paging");
}

/// A filtered report hands back a `Marker` exactly while rows remain after its `Filters` and
/// its `MaxRecords` have been applied, and the page that token resumes carries the rest of the
/// selection, in the report's own order and with nothing repeated.
#[tokio::test]
async fn a_filtered_page_owes_a_marker_exactly_while_rows_remain() {
    let router = emulator();
    let page = usize::try_from(*MAX_RECORDS_RANGE.start()).expect("the page floor is positive");
    let whole_page =
        usize::try_from(*MAX_RECORDS_RANGE.end()).expect("the page ceiling is positive");

    // The published list itself, read whole, is what every selection below is drawn from: the
    // rule is about the rows the report serves, so the cases name rows it really publishes.
    let (published, _) = walk_parameter_report(
        &router,
        "the whole published list",
        ACTION,
        FAMILY_MEMBER,
        FAMILY,
        whole_page,
    )
    .await;
    let names: Vec<String> = published.into_iter().map(|row| row.name).collect();
    assert!(
        names.len() > page * 2,
        "the family must publish more rows than two pages hold, got {}",
        names.len()
    );

    // Selections drawn from every OTHER row of the published list, so a selection is spread
    // across the list rather than being a prefix of it — a page boundary inside it therefore
    // falls between two rows the list does not report next to each other.
    let spread = |count: usize| -> Vec<String> {
        names.iter().step_by(2).take(count).cloned().collect()
    };

    let cases: [(&str, Vec<String>, usize); 4] = [
        ("a selection longer than the page", spread(page + 5), 2),
        ("a selection exactly as long as the page", spread(page), 1),
        ("a selection shorter than the page", spread(3), 1),
        (
            "a selection naming the collation settings",
            vec![
                "collation_connection".to_string(),
                "collation_database".to_string(),
                "collation_server".to_string(),
            ],
            1,
        ),
    ];

    for (case, selection, expected_pages) in cases {
        let (walked, pages) = walk(&router, case, &selection, page).await;
        assert_eq!(
            walked, selection,
            "case {case:?}: expected the selection in the report's own order, got {walked:?}"
        );
        assert_eq!(
            pages, expected_pages,
            "case {case:?}: expected {expected_pages} page(s) for {} selected rows at a page \
             of {page}, got {pages}",
            selection.len()
        );
    }

    // The unfiltered report is many pages long, so every page but the last owes a token and
    // the walk reads the whole published list exactly once.
    let (walked, pages) = walk(&router, "the whole list, one page at a time", &[], page).await;
    assert_eq!(
        walked, names,
        "case \"the whole list, one page at a time\": expected every published row exactly \
         once, in the report's own order, got {} rows",
        walked.len()
    );
    assert!(
        pages > 2,
        "case \"the whole list, one page at a time\": a list of {} rows is more than two pages \
         of {page}, got {pages}",
        names.len()
    );
}
