// SPDX-License-Identifier: CC0-1.0

//! The continuation token `ListWirelessDevices` serves, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded request: the
//! device listing's `NextToken` is the paginated output token, so a further page is named by a
//! non-empty token on every page but the last, which is what lets an SDK paginator terminate.
//! What the TERMINAL page reports in that member follows the filter the request named, which is
//! what this service is recorded to answer: a listing of the devices of one MULTICAST GROUP
//! reports the exhausted cursor of that group's membership as the empty string once the page
//! reached a member of it, and serves no token member at all where it reached none — as serves
//! no other form of the listing. Source for the member's optionality and the pagination binding:
//! `smithy_query(query="operation", operation="ListWirelessDevices")` — output `NextToken`
//! (`@length` 0..4096, neither `@required` nor `@default`), `@paginated` with
//! `outputToken=NextToken` and `pageSize=MaxResults`.
//!
//! The rows differ along the page size the list is walked at (including both published
//! `MaxResults` bounds), the filter the walk is narrowed by (none, the destination, the device
//! type, a FUOTA task, a multicast group, a multicast group no device joined, and a filter
//! nothing matches), and therefore how many devices and how many pages the traversal covers.
//!
//! The wire harness and the resource seeds are the ones the sibling suites already have:
//! `tests/all/*.rs` are modules of ONE test target, so `router`, `call` and the seeds are
//! shared from there rather than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, router};
use super::multicast_group_device_association::{associate, seed_destination, seed_device, seed_group};
use super::multicast_group_device_disassociation::disassociate;

/// `MaxResults`' published range on `ListWirelessDevices`.
/// Source: `smithy_query(query="operation", operation="ListWirelessDevices")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// The destination every seeded device is registered against.
const DESTINATION: &str = "TokenRuleDest";

/// The two required members of the FUOTA task one of the filters selects on.
const IMAGE: &str = "s3://fuota-images/page-token.bin";
const ROLE: &str = "arn:aws:iam::000000000000:role/iotwireless-fuota";

/// One page of a walk: the entries it served and the token it reported, together with
/// whether the answer carried the token member at all — an absent member and an empty one
/// are different answers.
struct Page {
    ids: Vec<String>,
    token: Option<String>,
    token_member_served: bool,
}

/// Read one page of `ListWirelessDevices`.
async fn read_page(router: &MultiServiceRouter, case: &str, uri: &str) -> Page {
    let (status, body) = call(router, Method::GET, uri, None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "case {case:?}: expected 200, got {status} {body}"
    );
    let object = body
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {body}"));
    let ids = match object.get("WirelessDeviceList") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(entries)) => entries
            .iter()
            .map(|entry| {
                entry["Id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: every entry carries an Id, got {entry}"))
                    .to_string()
            })
            .collect(),
        Some(other) => panic!("case {case:?}: expected a list of devices, got {other}"),
    };
    let token = match object.get("NextToken") {
        None | Some(Value::Null) => None,
        Some(Value::String(token)) => Some(token.clone()),
        Some(other) => panic!("case {case:?}: expected a token string, got {other}"),
    };
    Page {
        ids,
        token,
        token_member_served: object.contains_key("NextToken"),
    }
}

/// What the TERMINAL page of one listing reports in the token member.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TerminalToken {
    /// No token member at all — every form of this listing but the multicast-group one, and
    /// that one too where the page reached no member of the group.
    Absent,
    /// The member, carrying the empty string — a multicast-group-filtered page that reached a
    /// member of the group.
    Empty,
}

/// Walk every page of one listing, asserting the token rule on each page, and return the
/// ids served in order together with how many pages it took.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    filters: &str,
    max_results: i64,
    terminal: TerminalToken,
) -> (Vec<String>, usize) {
    walk_from(router, case, filters, max_results, None, terminal).await
}

/// [`walk`], resumed from `start_token` when the traversal begins part way through the list.
async fn walk_from(
    router: &MultiServiceRouter,
    case: &str,
    filters: &str,
    max_results: i64,
    start_token: Option<String>,
    terminal: TerminalToken,
) -> (Vec<String>, usize) {
    let mut ids: Vec<String> = Vec::new();
    let mut pages = 0usize;
    let mut token: Option<String> = start_token;
    loop {
        let mut uri = format!("/wireless-devices?maxResults={max_results}{filters}");
        if let Some(token) = &token {
            uri.push_str(&format!("&nextToken={token}"));
        }
        let page = read_page(router, case, &uri).await;
        pages += 1;
        if max_results > 0 {
            assert!(
                page.ids.len() as i64 <= max_results,
                "case {case:?}: a page served {} entries at maxResults={max_results}",
                page.ids.len()
            );
        }
        ids.extend(page.ids);
        match page.token.as_deref() {
            // A page that continues the traversal names its resume point: the member is
            // served, carrying a non-empty token.
            Some(next) if !next.is_empty() => {
                token = Some(next.to_string());
            }
            // The terminal page, reported the way this listing reports it: the member
            // carrying the empty string, or no member at all — never null.
            Some(_) => {
                assert_eq!(
                    terminal,
                    TerminalToken::Empty,
                    "case {case:?}: the terminal page served an empty NextToken after \
                     {pages} page(s)"
                );
                break;
            }
            None => {
                assert_eq!(
                    terminal,
                    TerminalToken::Absent,
                    "case {case:?}: the terminal page served no NextToken member after \
                     {pages} page(s)"
                );
                assert!(
                    !page.token_member_served,
                    "case {case:?}: a token member reported as null is neither answer, after \
                     {pages} page(s)"
                );
                break;
            }
        }
        assert!(
            pages < 32,
            "case {case:?}: pagination did not terminate after {pages} pages"
        );
    }
    (ids, pages)
}

/// Create one FUOTA task and return its `Id`.
async fn seed_task(router: &MultiServiceRouter) -> String {
    let (status, created) = call(
        router,
        Method::POST,
        "/fuota-tasks",
        Some(json!({
            "FirmwareUpdateImage": IMAGE,
            "FirmwareUpdateRole": ROLE,
            "LoRaWAN": { "RfRegion": "US915" },
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding a FUOTA task: expected 201, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding a FUOTA task: no Id in {created}"))
        .to_string()
}

/// `AssociateWirelessDeviceWithFuotaTask` over the wire.
async fn join_task(router: &MultiServiceRouter, task_id: &str, device_id: &str) {
    let (status, answered) = call(
        router,
        Method::PUT,
        &format!("/fuota-tasks/{task_id}/wireless-device"),
        Some(json!({ "WirelessDeviceId": device_id })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "joining {device_id} to {task_id}: expected 204, got {status} {answered}"
    );
}

/// RULE: the device listing names a further page with a non-empty `NextToken` and ends the
/// traversal the way the request's filter decides — the multicast-group listing serves the
/// member carrying the empty string once the page reached a member of the group, every other
/// page serves no member — whatever the page size, the filter and the number of devices the
/// traversal covers.
#[tokio::test]
async fn the_device_listing_serves_a_token_only_while_a_further_page_exists() {
    let router = router();
    seed_destination(&router, DESTINATION).await;
    let task = seed_task(&router).await;
    let group = seed_group(
        &router,
        json!({ "LoRaWAN": { "RfRegion": "US915", "DlClass": "ClassB" } }),
    )
    .await;

    // Five devices of both modelled types: three joined to the FUOTA task, two to the
    // multicast group, so each filter below selects a different-sized slice of one store.
    let mut lorawan: Vec<String> = Vec::new();
    let mut sidewalk: Vec<String> = Vec::new();
    for index in 0..5usize {
        let device_type = if index % 2 == 0 { "LoRaWAN" } else { "Sidewalk" };
        let mut body = json!({
            "Type": device_type,
            "Name": format!("token-{index}"),
            "DestinationName": DESTINATION,
        });
        if device_type == "LoRaWAN" {
            body["LoRaWAN"] = json!({ "DevEui": format!("700000000000000{index}") });
        }
        let device = seed_device(&router, body).await;
        if device_type == "LoRaWAN" {
            lorawan.push(device);
        } else {
            sidewalk.push(device);
        }
    }
    let mut every_device: Vec<String> = lorawan.iter().chain(sidewalk.iter()).cloned().collect();
    every_device.sort();

    let in_task: Vec<String> = every_device.iter().take(3).cloned().collect();
    for device in &in_task {
        join_task(&router, &task, device).await;
    }
    let in_group: Vec<String> = every_device.iter().rev().take(2).cloned().collect();
    for device in &in_group {
        let (status, answered) = associate(&router, &group, device).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "joining {device} to {group}: expected 204, got {status} {answered}"
        );
    }

    // (case, the filter the walk is narrowed by, the devices it must serve, what its terminal
    // page reports in the token member)
    let filters: Vec<(String, String, Vec<String>, TerminalToken)> = vec![
        (
            "unfiltered".to_string(),
            String::new(),
            every_device.clone(),
            TerminalToken::Absent,
        ),
        (
            "filtered by the destination".to_string(),
            format!("&destinationName={DESTINATION}"),
            every_device.clone(),
            TerminalToken::Absent,
        ),
        (
            "filtered by the LoRaWAN device type".to_string(),
            "&wirelessDeviceType=LoRaWAN".to_string(),
            {
                let mut ids = lorawan.clone();
                ids.sort();
                ids
            },
            TerminalToken::Absent,
        ),
        (
            "filtered by the Sidewalk device type".to_string(),
            "&wirelessDeviceType=Sidewalk".to_string(),
            {
                let mut ids = sidewalk.clone();
                ids.sort();
                ids
            },
            TerminalToken::Absent,
        ),
        (
            "filtered by the FUOTA task".to_string(),
            format!("&fuotaTaskId={task}"),
            {
                let mut ids = in_task.clone();
                ids.sort();
                ids
            },
            TerminalToken::Absent,
        ),
        (
            "filtered by the multicast group".to_string(),
            format!("&multicastGroupId={group}"),
            {
                let mut ids = in_group.clone();
                ids.sort();
                ids
            },
            TerminalToken::Empty,
        ),
        (
            "filtered by a multicast group no device joined".to_string(),
            "&multicastGroupId=mg-00000000-0000-0000-0000-000000000000".to_string(),
            Vec::new(),
            TerminalToken::Absent,
        ),
        (
            "a destination no device uses".to_string(),
            "&destinationName=NoSuchDestination".to_string(),
            Vec::new(),
            TerminalToken::Absent,
        ),
    ];

    // Both published `MaxResults` bounds (0, the modelled default and "no page size", and
    // 250) plus the sizes that split the slices above into several pages.
    for max_results in [MAX_RESULTS_MIN, 1, 2, 3, 5, 6, MAX_RESULTS_MAX] {
        for (filter_case, filters, expected, terminal) in &filters {
            let case = format!("{filter_case} at maxResults={max_results}");
            let (served, pages) = walk(&router, &case, filters, max_results, *terminal).await;
            assert_eq!(
                served, *expected,
                "case {case:?}: expected exactly {expected:?} served in ascending id order, \
                 got {served:?} over {pages} page(s)"
            );
            let expected_pages = if max_results <= 0 || expected.len() <= max_results as usize {
                1
            } else {
                expected.len().div_ceil(max_results as usize)
            };
            assert_eq!(
                pages, expected_pages,
                "case {case:?}: expected {expected_pages} page(s), took {pages}"
            );
        }
    }
}

/// RULE: the multicast-group listing's terminal page reports the empty-string token for as
/// long as the page reached a member of the group, and no token member once it reaches none —
/// so the answer follows the group's CURRENT membership and not the fact that the request
/// named a group. The rows differ along how many devices joined the group and how many of them
/// are released before the listing is read.
#[tokio::test]
async fn the_multicast_listing_stops_serving_the_token_member_once_no_device_is_left() {
    // (case, how many devices join the group, how many of them are released again)
    let rows: &[(&str, usize, usize)] = &[
        ("one device, still joined", 1, 0),
        ("one device, released", 1, 1),
        ("three devices, none released", 3, 0),
        ("three devices, two released", 3, 2),
        ("three devices, every one released", 3, 3),
    ];

    for (case, joined, released) in rows {
        let router = router();
        seed_destination(&router, DESTINATION).await;
        let group = seed_group(
            &router,
            json!({ "LoRaWAN": { "RfRegion": "US915", "DlClass": "ClassB" } }),
        )
        .await;
        let mut devices: Vec<String> = Vec::new();
        for index in 0..*joined {
            let device = seed_device(
                &router,
                json!({
                    "Type": "LoRaWAN",
                    "Name": format!("membership-{index}"),
                    "DestinationName": DESTINATION,
                    "LoRaWAN": { "DevEui": format!("720000000000000{index}") },
                }),
            )
            .await;
            let (status, answered) = associate(&router, &group, &device).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: joining {device} expected 204, got {status} {answered}"
            );
            devices.push(device);
        }
        for device in devices.iter().take(*released) {
            let (status, answered) = disassociate(&router, &group, device).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: releasing {device} expected 204, got {status} {answered}"
            );
        }

        let remaining = joined - released;
        let terminal = if remaining == 0 {
            TerminalToken::Absent
        } else {
            TerminalToken::Empty
        };
        // Both a whole-list page and a page size that splits the membership, so the rule is
        // asserted on a terminal page reached directly and on one reached by resuming.
        for max_results in [MAX_RESULTS_MIN, 1] {
            let case = format!("{case} at maxResults={max_results}");
            let (served, _) = walk(
                &router,
                &case,
                &format!("&multicastGroupId={group}"),
                max_results,
                terminal,
            )
            .await;
            assert_eq!(
                served.len(),
                remaining,
                "case {case:?}: expected {remaining} member(s) served, got {served:?}"
            );
        }
    }
}

/// RULE: a traversal resumed by a token this service minted ends the same way — the page that
/// exhausts the list omits the member, whatever page the walk was resumed from. The rows differ
/// along how far into the list the resume point lies.
#[tokio::test]
async fn a_resumed_traversal_ends_with_no_token_member() {
    let router = router();
    seed_destination(&router, "ResumeTokenDest").await;
    for index in 0..4usize {
        seed_device(
            &router,
            json!({
                "Type": "LoRaWAN",
                "Name": format!("resume-{index}"),
                "DestinationName": "ResumeTokenDest",
                "LoRaWAN": { "DevEui": format!("710000000000000{index}") },
            }),
        )
        .await;
    }

    // (case, the page size, how many pages to follow before asserting the end)
    let rows: &[(&str, i64, usize)] = &[
        ("one per page, resumed once", 1, 1),
        ("one per page, resumed three times", 1, 3),
        ("two per page, resumed once", 2, 1),
        ("three per page, resumed once", 3, 1),
    ];

    for (case, max_results, hops) in rows {
        let mut token: Option<String> = None;
        for hop in 0..*hops {
            let mut uri = format!("/wireless-devices?maxResults={max_results}");
            if let Some(token) = &token {
                uri.push_str(&format!("&nextToken={token}"));
            }
            let page = read_page(&router, case, &uri).await;
            let next = page.token.unwrap_or_else(|| {
                panic!("case {case:?}: hop {hop} must continue, got no token member")
            });
            assert!(
                !next.is_empty(),
                "case {case:?}: hop {hop} must carry a non-empty token"
            );
            token = Some(next);
        }

        // Follow the rest of the traversal: the page that exhausts the list carries no token
        // member at all, this walk being the unfiltered listing.
        let (served, _) = walk_from(
            &router,
            case,
            "",
            *max_results,
            token,
            TerminalToken::Absent,
        )
        .await;
        assert_eq!(
            served.len(),
            4 - (*hops * *max_results as usize).min(4),
            "case {case:?}: expected the remaining devices served, got {served:?}"
        );
    }
}
