// SPDX-License-Identifier: CC0-1.0

//! `ListAPIKeys`' `ApplicationIntegrationURL`, end to end over the wire.
//!
//! "The CAPTCHA application integration URL, for use in your JavaScript
//! implementation" (`ListAPIKeysResponse$ApplicationIntegrationURL`) is where a
//! client loads the CAPTCHA script from. The RULE asserted here: WAF hosts that
//! integration per ACCOUNT, so the listing reports its URL on every call — whatever
//! keys the scope holds, and whatever page of them the call asked for. A client reads
//! the URL from this listing BEFORE it has a key to use with it, so an empty listing
//! carries it too.
//!
//! WHERE that URL is answered, and that the integration is served at the path it
//! names, is the sibling suite `crate::captcha_integration_endpoint`'s subject; this
//! one asserts the published FORM through that suite's own reading of it, so the two
//! cannot disagree: WAF's integration host grammar — the account's TWELVE-character lowercase
//! hex integration id, the Region of the namespace the call addressed and the CAPTCHA
//! integration's own label — over the address this emulator announced for the call, with that
//! same id as its single path segment and a trailing slash.
//!
//! Each suite asserts that over a TABLE spanning the class: both scopes (and so both
//! endpoint regions), a scope with no keys, with one and with several, and every way
//! a call can ask for a page — no `Limit`, a `Limit` at each published bound, a
//! marker from a previous page, and a marker past the end.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{SCOPE_CLOUDFRONT, SCOPE_REGIONAL};

use crate::captcha_integration_endpoint::{asserted_published_form, captcha_form};
use crate::web_acl_lifecycle::{endpoint_region, Waf};

/// How many lowercase hex characters the integration id WAF publishes the CAPTCHA
/// integration under carries: the recorded `ApplicationIntegrationURL` carries a
/// six-byte id rendered as hex. `OutputUrl` is an unconstrained string
/// (`smithy_query(query="shape",shape="OutputUrl")`), so this width is the recorded
/// one and is spelled out here independently of the service's own constant.
const INTEGRATION_ID_LENGTH: usize = 12;

/// The address the emulator of every row here is served at, which is the address the
/// published integration URL is written over: the member names an integration this emulator
/// SERVES, so it is published over the address the call was answered at.
const SERVED_BASE: &str = "https://127.0.0.1:38103";

/// The `host[:port]` of this emulator's own the published labels stand in front of for a call
/// answered at [`SERVED_BASE`]: the zone a resolver answers with the interface this emulator's
/// listeners are bound on — an address literal names no zone of its own — and the port it is
/// served on.
const SERVED_DOMAIN: &str = "localhost:38103";

/// The bounds `PaginationLimit` allows
/// (`smithy_query(query="shape",shape="PaginationLimit")` → `range 1..100`).
const MIN_PAGE_LIMIT: i64 = 1;
/// See [`MIN_PAGE_LIMIT`].
const MAX_PAGE_LIMIT: i64 = 100;

/// One `ListAPIKeys` call, as a 200.
async fn list(waf: &Waf, scope: &str, limit: Option<i64>, marker: Option<&str>) -> Value {
    let mut request = json!({ "Scope": scope });
    if let Some(limit) = limit {
        request["Limit"] = json!(limit);
    }
    if let Some(marker) = marker {
        request["NextMarker"] = json!(marker);
    }
    waf.ok("ListAPIKeys", request).await
}

/// The `ApplicationIntegrationURL` a listing reported; it must be there.
fn integration_url(page: &Value, case: &str) -> String {
    page["ApplicationIntegrationURL"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing must report an ApplicationIntegrationURL, got {page}")
        })
        .to_string()
}

/// The integration id a URL of the published form carries, asserting that form through
/// the sibling suite's reading of it: WAF's integration host grammar for `scope`'s own endpoint
/// Region over the address this emulator announced for the call, and the account's integration
/// id as the single path segment.
fn asserted_integration_id(url: &str, scope: &str, case: &str) -> String {
    let id = asserted_published_form(
        url,
        &captcha_form(endpoint_region(scope), SERVED_DOMAIN),
        case,
    );
    assert_eq!(
        id.chars().count(),
        INTEGRATION_ID_LENGTH,
        "case {case:?}: the integration id must be {INTEGRATION_ID_LENGTH} characters \
         wide, got {id:?} in {url:?}"
    );
    id
}

/// Mint `count` keys in `scope`, each over its own domain.
async fn mint_keys(waf: &Waf, scope: &str, count: usize) {
    for index in 0..count {
        waf.ok(
            "CreateAPIKey",
            json!({ "Scope": scope, "TokenDomains": [format!("host{index}.example.com")] }),
        )
        .await;
    }
}

/// Every listing carries the integration URL, published for the Region the call was answered
/// in, for every scope and whatever the scope holds: no keys, one, or several.
#[tokio::test]
async fn every_listing_reports_the_integration_url() {
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        for keys in [0_usize, 1, 4] {
            let case = format!("{scope} with {keys} key(s)");
            // A fresh service per row, so the row's key count is the scope's.
            let waf = Waf::served_at(SERVED_BASE);
            mint_keys(&waf, scope, keys).await;

            let page = list(&waf, scope, None, None).await;
            assert_eq!(
                page["APIKeySummaries"].as_array().map(Vec::len),
                Some(keys),
                "case {case:?}: the listing must report the scope's keys, got {page}"
            );
            let url = integration_url(&page, &case);
            let id = asserted_integration_id(&url, scope, &case);

            // The URL is the account's, not the listing's: the same value on every
            // call, and the same integration id on the listing of the other scope,
            // whose calls reach the same emulator.
            let again = integration_url(&list(&waf, scope, None, None).await, &case);
            assert_eq!(
                again, url,
                "case {case:?}: the integration URL must be the same on every call, \
                 got {again:?} after {url:?}"
            );
            let other = if scope == SCOPE_REGIONAL {
                SCOPE_CLOUDFRONT
            } else {
                SCOPE_REGIONAL
            };
            let other_url = integration_url(&list(&waf, other, None, None).await, &case);
            let other_id = asserted_integration_id(&other_url, other, &case);
            assert_eq!(
                other_id, id,
                "case {case:?}: the integration id is the account's, so both scopes \
                 report it, got {other_id:?} against {id:?}"
            );
        }
    }
}

/// Paging does not take the integration URL away: every page of a listing carries
/// it, at each published `Limit` bound, after a marker, and on the empty page past
/// the end.
#[tokio::test]
async fn every_page_of_a_listing_reports_the_integration_url() {
    let waf = Waf::served_at(SERVED_BASE);
    let scope = SCOPE_REGIONAL;
    mint_keys(&waf, scope, 3).await;
    let expected = integration_url(&list(&waf, scope, None, None).await, "the whole listing");

    // Walked to exhaustion one key at a time, then at the other published bound, so
    // a first page, a middle page and the terminal page are all rows.
    for limit in [MIN_PAGE_LIMIT, 2, MAX_PAGE_LIMIT] {
        let mut marker: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let case = format!("Limit {limit}, page {pages}");
            let page = list(&waf, scope, Some(limit), marker.as_deref()).await;
            assert_eq!(
                integration_url(&page, &case),
                expected,
                "case {case:?}: every page must carry the account's integration URL"
            );
            asserted_integration_id(&expected, scope, &case);
            pages += 1;
            assert!(
                pages <= 5,
                "case {case:?}: the walk must terminate, got {page}"
            );
            match page["NextMarker"].as_str() {
                Some(next) if !next.is_empty() => marker = Some(next.to_string()),
                _ => break,
            }
        }
    }

    // The marker of the whole listing's last summary names a position nothing
    // follows: the empty page that ends a paginator's loop, which still reports where
    // the integration lives. (A marker this service never issued is no position at
    // all and is refused, which `crate::api_key_listing_marker` spans.)
    let case = "the marker that ends the walk";
    let whole = list(&waf, scope, None, None).await;
    let last = whole["NextMarker"]
        .as_str()
        .expect("a non-empty listing carries a marker")
        .to_string();
    let past = list(&waf, scope, None, Some(&last)).await;
    assert_eq!(
        past["APIKeySummaries"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: the marker of the last summary must answer an empty page, got {past}"
    );
    assert_eq!(
        integration_url(&past, case),
        expected,
        "case {case:?}: an empty page must carry the account's integration URL"
    );
}
