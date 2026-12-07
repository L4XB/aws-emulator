// SPDX-License-Identifier: CC0-1.0

//! The PAGE-SIZE FLOOR an IPAM resource-discovery read serves, driven over the wire the
//! service actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! RULE under test: a member's `@range` is the ENVELOPE a request has to stay inside, and the
//! operation behind it may serve no page smaller than the floor IT publishes — so a
//! `MaxResults` below that floor is REFUSED, in that operation's own page-size code and
//! sentence, before any state is read, while every page size from the floor to the ceiling is
//! served. `GetIpamDiscoveredAccounts` is the read of this service that publishes such a floor
//! (`crate::state::ENFORCED_PAGE_SIZE_MINIMUMS` is the one place those floors live, keyed to
//! the input shape the way the page-size codes and sentences already are): its `MaxResults`
//! targets `IpamMaxResults`, whose range is 1..1000
//! (`smithy_query(query="operation",operation="GetIpamDiscoveredAccounts")`), while the service
//! states — and enforces — 100..1000.
//!
//! The rows span what that generalises over: the page size asked for, at each published bound,
//! one inside the range, one past each end, and sizes between the modelled minimum and the
//! enforced floor that no row of the suite beside this one asks for. Nothing of the store
//! changes with the page size, so each row is the same request with one member varied.

use service_com_amazonaws_ec2_amazonec2::state::INVALID_MAX_RESULTS;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query;
use super::wire::{param, Param};

/// The Region every call here is signed for, and the home Region of the IPAM it creates.
const REGION: &str = "us-west-2";

/// The action under test.
const ACTION: &str = "GetIpamDiscoveredAccounts";

/// The sentence this surface words a page size outside its stated range with — fixed text and
/// the two bounds the operation states, neither of them taken from the request.
const OUTSIDE_THE_STATED_RANGE: &str =
    "The number of requested max results must be between 100 and 1000.";

fn emulator() -> MultiServiceRouter {
    ec2_query::emulator().0
}

/// The default resource discovery of a fresh IPAM operating in [`REGION`]: "the default
/// resource discovery is the resource discovery automatically created when you create an IPAM"
/// (`IpamResourceDiscovery$IsDefault`).
async fn default_discovery(router: &MultiServiceRouter) -> String {
    let (status, body) = ec2_query::call(
        router,
        REGION,
        "CreateIpam",
        &[param("OperatingRegion.1.RegionName", REGION)],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateIpam must be served, got {status} with body {body}"
    );
    ec2_query::element(&body, "defaultResourceDiscoveryId")
        .unwrap_or_else(|| panic!("setup: CreateIpam must report a default discovery: {body}"))
}

/// The form fields of one report request, with `max_results` asked for when a row names one.
fn report_params(discovery: &str, max_results: Option<&str>) -> Vec<Param> {
    let mut params = vec![
        param("IpamResourceDiscoveryId", discovery),
        param("DiscoveryRegion", REGION),
    ];
    if let Some(max_results) = max_results {
        params.push(param("MaxResults", max_results));
    }
    params
}

/// RULE: every page size inside the range this read SERVES is served, and one below its floor
/// or above its ceiling is refused with the operation's own code and sentence.
#[tokio::test]
async fn a_page_size_below_the_served_floor_is_refused_and_one_inside_it_is_served() {
    let router = emulator();
    let discovery = default_discovery(&router).await;

    // The rows: the page size asked for and whether the read serves it. The bounds are the
    // ones the operation states (100 and 1000); the modelled envelope starts at 1, so every
    // size between 1 and 99 is inside the model and outside what this read pages with.
    let rows: [(&str, Option<&str>, bool); 9] = [
        ("no page size at all", None, true),
        ("the smallest page the model admits", Some("1"), false),
        ("a page size the other paged reads serve", Some("5"), false),
        ("one below the stated floor", Some("99"), false),
        ("the stated floor itself", Some("100"), true),
        ("one above the stated floor", Some("101"), true),
        ("a page size inside the range", Some("500"), true),
        ("the stated ceiling itself", Some("1000"), true),
        ("one above the stated ceiling", Some("1001"), false),
    ];

    for (case, max_results, served) in rows {
        let (status, body) = ec2_query::call(
            &router,
            REGION,
            ACTION,
            &report_params(&discovery, max_results),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the page size to be served, got {status} with body \
                 {body}"
            );
            assert!(
                body.contains("ipamDiscoveredAccountSet"),
                "case {case:?}: expected the report itself, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = ec2_query::error_code(&body);
        assert_eq!(
            code, INVALID_MAX_RESULTS,
            "case {case:?}: expected {INVALID_MAX_RESULTS}, got {code:?} in {body}"
        );
        let message = ec2_query::error_message(&body);
        assert_eq!(
            message, OUTSIDE_THE_STATED_RANGE,
            "case {case:?}: expected the sentence {OUTSIDE_THE_STATED_RANGE:?}, got {message:?}"
        );
    }
}

/// RULE: the floor is judged off the REQUEST, before any state is read — so a request whose
/// page size is below it is refused for that even when the rest of the request names nothing
/// the account holds, and the refusal is the same one whatever else the request carries.
#[tokio::test]
async fn the_floor_is_judged_before_the_store_is_read() {
    let router = emulator();
    let discovery = default_discovery(&router).await;

    // The rows: what ELSE the request gets wrong beside the page size. Each is a fact the
    // service could only answer by reading the store, so the page-size refusal coming back
    // instead is what shows the order.
    let rows: [(&str, Vec<Param>); 3] = [
        (
            "a discovery this account does not hold",
            vec![
                param("IpamResourceDiscoveryId", "ipam-res-disco-0123456789abcdef0"),
                param("DiscoveryRegion", REGION),
                param("MaxResults", "1"),
            ],
        ),
        (
            "a Region the discovery does not operate in",
            vec![
                param("IpamResourceDiscoveryId", &discovery),
                param("DiscoveryRegion", "ap-southeast-1"),
                param("MaxResults", "50"),
            ],
        ),
        (
            "a dry run of a request that would otherwise have succeeded",
            vec![
                param("IpamResourceDiscoveryId", &discovery),
                param("DiscoveryRegion", REGION),
                param("MaxResults", "99"),
                param("DryRun", "true"),
            ],
        ),
    ];

    for (case, params) in rows {
        let (status, body) = ec2_query::call(&router, REGION, ACTION, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = ec2_query::error_code(&body);
        assert_eq!(
            code, INVALID_MAX_RESULTS,
            "case {case:?}: expected the page size to be refused first with \
             {INVALID_MAX_RESULTS}, got {code:?} in {body}"
        );
        let message = ec2_query::error_message(&body);
        assert_eq!(
            message, OUTSIDE_THE_STATED_RANGE,
            "case {case:?}: expected the sentence {OUTSIDE_THE_STATED_RANGE:?}, got {message:?}"
        );
    }
}
