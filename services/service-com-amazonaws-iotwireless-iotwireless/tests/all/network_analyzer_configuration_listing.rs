// SPDX-License-Identifier: CC0-1.0

//! `ListNetworkAnalyzerConfigurations`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch`
//! with a signed `http::Request` — so what is asserted is what an SDK client sees, not
//! a handler return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * the list reports the configurations the create persisted, each exactly once, in one
//!   stable name order, whatever the page size — and mints a `NextToken` only while a
//!   further page exists;
//! * a list entry projects the same identity members the reader returns for that
//!   configuration, and the list is a read: calling it leaves what the next caller sees
//!   unchanged;
//! * a configuration stays listed until it is deleted, and a delete removes it from the
//!   list while every configuration the delete did not name stays;
//! * a `NextToken` this service did not issue is refused, while an empty one is "no
//!   token".
//!
//! The wire harness is the one the sibling destination/device suite already has:
//! `tests/all/*.rs` are modules of ONE test target, so `router`, `call` and `error_code`
//! are shared from there rather than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// `MaxResults`' published range on `ListNetworkAnalyzerConfigurations`.
/// Source: `smithy_query(query="operation",
/// operation="ListNetworkAnalyzerConfigurations")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// How many configurations the paging cases enumerate.
const STORED: usize = 6;

async fn create_config(router: &MultiServiceRouter, body: Value) -> (StatusCode, Value) {
    call(
        router,
        Method::POST,
        "/network-analyzer-configurations",
        Some(body),
    )
    .await
}

/// Every `Name` the list serves, walked page by page at `max_results` (0 meaning "no
/// caller-supplied page size"), plus the number of pages it took, plus each entry as the
/// list reported it.
async fn walk(router: &MultiServiceRouter, max_results: i64) -> (Vec<String>, usize, Vec<Value>) {
    let mut names = Vec::new();
    let mut entries = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut uri = format!("/network-analyzer-configurations?maxResults={max_results}");
        if let Some(token) = &token {
            uri.push_str(&format!("&nextToken={token}"));
        }
        let (status, body) = call(router, Method::GET, &uri, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case maxResults={max_results}: expected 200, got {status} {body}"
        );
        pages += 1;
        let page = body["NetworkAnalyzerConfigurationList"]
            .as_array()
            .unwrap_or_else(|| panic!("case maxResults={max_results}: no list in {body}"))
            .clone();
        if max_results > 0 {
            assert!(
                page.len() <= max_results as usize,
                "case maxResults={max_results}: a page returned {} entries",
                page.len()
            );
        }
        for entry in page {
            names.push(
                entry["Name"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case maxResults={max_results}: no Name in {entry}")
                    })
                    .to_string(),
            );
            entries.push(entry);
        }
        token = body["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return (names, pages, entries);
        }
        assert!(
            pages <= STORED + 2,
            "case maxResults={max_results}: pagination did not terminate"
        );
    }
}

/// Names that differ along what the rule generalises over — length, letter case, digits
/// and the two punctuation characters `NetworkAnalyzerConfigurationName`'s pattern
/// (`^[a-zA-Z0-9-_]+$`) admits — so the stable order under test is an order over the
/// name space, not over one shape of name.
/// Source: `smithy_query(query="operation",
/// operation="CreateNetworkAnalyzerConfiguration")`.
fn seed_names() -> Vec<String> {
    vec![
        "a".to_string(),
        "Zebra".to_string(),
        "nac-9".to_string(),
        "nac_9".to_string(),
        "NAC0000000000000000000000000001".to_string(),
        "0".to_string(),
    ]
}

/// Create [`seed_names`] and return them in the order the list must serve them.
async fn seed_configurations(router: &MultiServiceRouter) -> Vec<String> {
    let mut created = seed_names();
    assert_eq!(created.len(), STORED, "the seed table must fill the store");
    for (index, name) in created.iter().enumerate() {
        let (status, body) = create_config(router, json!({ "Name": name })).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {index} {name:?}: expected 201, got {status} {body}"
        );
    }
    // The list walks one stable name order, which is the order the store keys them in.
    created.sort();
    created
}

/// Paging serves every stored configuration exactly once, in the same order, at every
/// page size — including the published bounds of `MaxResults`.
#[tokio::test]
async fn paging_serves_every_configuration_exactly_once() {
    let router = router();

    // An empty store answers with an empty list and no token, not a refusal.
    let (names, pages, _) = walk(&router, MAX_RESULTS_MIN).await;
    assert!(
        names.is_empty() && pages == 1,
        "case empty store: expected one empty page, got {names:?} over {pages} page(s)"
    );

    let created = seed_configurations(&router).await;

    for max_results in [
        MAX_RESULTS_MIN,
        1,
        2,
        STORED as i64 - 1,
        STORED as i64,
        STORED as i64 + 1,
        MAX_RESULTS_MAX,
    ] {
        let (names, pages, _) = walk(&router, max_results).await;
        assert_eq!(
            names, created,
            "case maxResults={max_results}: expected every configuration exactly once in \
             name order, got {names:?}"
        );
        let expected_pages = if max_results == 0 {
            1
        } else {
            STORED.div_ceil(max_results as usize)
        };
        assert_eq!(
            pages, expected_pages,
            "case maxResults={max_results}: expected {expected_pages} page(s), took {pages}"
        );
    }
}

/// A list entry carries the same `Arn` and `Name` the reader reports for that
/// configuration, and listing changes nothing a later caller sees.
#[tokio::test]
async fn a_list_entry_projects_the_record_the_reader_returns() {
    let router = router();
    let created = seed_configurations(&router).await;

    let (_, _, entries) = walk(&router, 2).await;
    assert_eq!(
        entries.len(),
        created.len(),
        "expected one entry per configuration, got {entries:?}"
    );
    for entry in &entries {
        let name = entry["Name"].as_str().expect("a Name").to_string();
        let (status, fetched) = call(
            &router,
            Method::GET,
            &format!("/network-analyzer-configurations/{name}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {name:?}: expected 200 from the reader, got {status} {fetched}"
        );
        assert_eq!(
            entry["Arn"], fetched["Arn"],
            "case {name:?}: expected the stored Arn {:?}, got {:?}",
            fetched["Arn"], entry["Arn"]
        );
        assert_eq!(
            entry["Name"], fetched["Name"],
            "case {name:?}: expected the stored Name {:?}, got {:?}",
            fetched["Name"], entry["Name"]
        );
    }

    // The list is a read: a second walk after many calls answers exactly the same.
    let (names, _, repeated) = walk(&router, 1).await;
    assert_eq!(
        names, created,
        "a list must not change what a later caller sees, got {names:?}"
    );
    assert_eq!(
        repeated, entries,
        "a list must report the same entries on every call, got {repeated:?}"
    );
}

/// A configuration is listed until it is deleted: the delete removes it from the list,
/// and every configuration the delete did not name stays.
#[tokio::test]
async fn a_configuration_is_listed_until_it_is_deleted() {
    let router = router();
    let mut remaining = seed_configurations(&router).await;

    // Delete from the middle, the front and the back, so the surviving order is
    // re-checked around each removal point. The position is taken against the list as it
    // stands when that delete runs.
    for where_from in ["middle", "front", "back"] {
        let position = match where_from {
            "middle" => remaining.len() / 2,
            "front" => 0,
            _ => remaining.len() - 1,
        };
        let name = remaining.remove(position);
        let (status, body) = call(
            &router,
            Method::DELETE,
            &format!("/network-analyzer-configurations/{name}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {name:?}: expected 204 from the delete, got {status} {body}"
        );

        for max_results in [MAX_RESULTS_MIN, 1, 2] {
            let (names, _, _) = walk(&router, max_results).await;
            assert_eq!(
                names, remaining,
                "case {where_from} {name:?} maxResults={max_results}: expected the \
                 surviving configurations, got {names:?}"
            );
        }
    }
}

/// A `NextToken` this service did not issue is a 400, whatever it looks like; an empty
/// one is "no token"; and `MaxResults` outside its published range is refused.
#[tokio::test]
async fn a_malformed_page_request_is_refused() {
    let router = router();
    let created = seed_configurations(&router).await;

    for bad in ["deadbeef", "not-hex", &hex::encode(&created[0]), "00"] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/network-analyzer-configurations?nextToken={bad}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case nextToken={bad:?}: expected 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case nextToken={bad:?}: expected ValidationException, got {body}"
        );
    }

    // An EMPTY token is "no token", so the list is served from the start.
    let (status, body) = call(
        &router,
        Method::GET,
        "/network-analyzer-configurations?nextToken=",
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an empty nextToken must be served, got {status} {body}"
    );
    assert_eq!(
        body["NetworkAnalyzerConfigurationList"]
            .as_array()
            .map(|list| list.len())
            .unwrap_or_default(),
        created.len(),
        "an empty nextToken must list from the start, got {body}"
    );

    // Each published bound of `MaxResults` is served, and one past either is refused.
    for good in [MAX_RESULTS_MIN, MAX_RESULTS_MAX] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/network-analyzer-configurations?maxResults={good}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case maxResults={good}: expected 200, got {status} {body}"
        );
    }
    for bad in [MAX_RESULTS_MIN - 1, MAX_RESULTS_MAX + 1, 1_000] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/network-analyzer-configurations?maxResults={bad}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case maxResults={bad}: expected 400, got {status} {body}"
        );
    }
}
