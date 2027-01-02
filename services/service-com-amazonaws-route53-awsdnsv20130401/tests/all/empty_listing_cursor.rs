// SPDX-License-Identifier: CC0-1.0

//! What a listing paged by `Marker`/`NextMarker` answers a cursor with when it holds NO RECORD
//! AT ALL.
//!
//! RULE: a marker names a RECORD of a listing's own order, so a listing that holds no record has
//! none for a marker to name and no order to judge one against: such a request is served the
//! empty final page — HTTP 200, the request's `Marker` echoed verbatim, the request's `maxitems`
//! echoed, no record and `IsTruncated` false — exactly as a request carrying no cursor is. A
//! listing that DOES hold records judges the marker against them, and refuses one it never issued
//! ([`super::listing_cursor_rules`] holds that half of the rule).
//!
//! The rows span what the rule generalises over rather than one operation: every listing of this
//! API that pages on `Marker` (the account's hosted zones, its health checks and its reusable
//! delegation sets), HOW the cursor departs from an id of that listing (a value no id resembles,
//! an id-shaped value, a value sorting below and above every id such a listing issues, and a
//! value at `PageMarker`'s own length maximum), and the page size asked for beside it.
//!
//! Every test drives the service through the real router over restXml, using the harness
//! `tests/all/hosted_zone_records.rs` owns.

use crate::hosted_zone_records::{call, router, Reply};

/// The longest marker the request boundary admits: `PageMarker` is `@length 0..64`
/// (`smithy_query(query="shape",shape="PageMarker",
/// model_path="services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json")`),
/// so a 64-character cursor is inside the member's own bound and reaches the listing.
const MARKER_MAX_LEN: usize = 64;

/// The listings of this API that page on `Marker`, each read here over an account holding none of
/// the resource it lists.
const EMPTY_LISTINGS: [(&str, &str); 3] = [
    ("the hosted zones of the account", "/2013-04-01/hostedzone"),
    ("the health checks of the account", "/2013-04-01/healthcheck"),
    (
        "the reusable delegation sets of the account",
        "/2013-04-01/delegationset",
    ),
];

/// The cursors a row sends: each is a value the listing never issued, differing in where it would
/// sort among the ids such a listing issues and in how it is spelled.
fn unissued_markers() -> Vec<(&'static str, String)> {
    vec![
        (
            "a marker no id of this listing resembles",
            "not-a-marker".to_string(),
        ),
        (
            "an id-shaped value nothing in the account holds",
            "11111111-2222-3333-4444-555555555555".to_string(),
        ),
        (
            "a value below every id such a listing issues",
            "0000000000000000".to_string(),
        ),
        (
            "a value above every id such a listing issues",
            "zzzzzzzzzzzzzzzz".to_string(),
        ),
        (
            "a marker at the member's own length maximum",
            format!(
                "probe-marker-{}",
                "a".repeat(MARKER_MAX_LEN - "probe-marker-".len())
            ),
        ),
    ]
}

/// The records one page of `reply` reports, as the ids the listing spells them with.
fn listed(reply: &Reply, element: &str) -> Vec<String> {
    reply.all(element).iter().map(|id| id.to_string()).collect()
}

#[tokio::test]
async fn an_empty_listing_serves_the_page_a_cursor_resumes_past_its_end() {
    for (case, path) in EMPTY_LISTINGS {
        for (marker_case, marker) in unissued_markers() {
            for max_items in ["1", "10"] {
                // A fresh router per row: the rule is about a listing with nothing in it, so
                // nothing is created before the read.
                let router = router();
                let reply = call(
                    &router,
                    "GET",
                    &format!("{path}?marker={marker}&maxitems={max_items}"),
                    "",
                )
                .await;
                assert_eq!(
                    reply.status, 200,
                    "case {case:?} ({marker_case}, maxitems={max_items}): expected 200, got {} \
                     with body {}",
                    reply.status, reply.body
                );
                assert_eq!(
                    reply.first("Marker"),
                    Some(marker.as_str()),
                    "case {case:?} ({marker_case}, maxitems={max_items}): the response must echo \
                     the marker the request carried, got {:?}; body {}",
                    reply.first("Marker"),
                    reply.body
                );
                assert_eq!(
                    reply.first("MaxItems"),
                    Some(max_items),
                    "case {case:?} ({marker_case}, maxitems={max_items}): the response must echo \
                     the page size asked for, got {:?}; body {}",
                    reply.first("MaxItems"),
                    reply.body
                );
                assert_eq!(
                    reply.first("IsTruncated"),
                    Some("false"),
                    "case {case:?} ({marker_case}, maxitems={max_items}): an empty final page is \
                     not truncated, got {:?}; body {}",
                    reply.first("IsTruncated"),
                    reply.body
                );
                assert_eq!(
                    reply.first("NextMarker"),
                    None,
                    "case {case:?} ({marker_case}, maxitems={max_items}): a final page issues no \
                     marker, got {:?}; body {}",
                    reply.first("NextMarker"),
                    reply.body
                );
                for element in ["HostedZone/Id", "HealthCheck/Id", "DelegationSet/Id"] {
                    let records = listed(&reply, element);
                    assert!(
                        records.is_empty(),
                        "case {case:?} ({marker_case}, maxitems={max_items}): the page must hold \
                         no record, got {records:?}; body {}",
                        reply.body
                    );
                }
            }
        }
    }
}
