// SPDX-License-Identifier: CC0-1.0

//! Partner availability searches, end to end over the wire.
//!
//! The rule driven here: `StartPartnerAvailabilitySearch` mints a search, stores the
//! standardized address it runs on and reports both; the search then RUNS — the clock
//! carries each queried Last Mile partner's answer, and a read reports the answers
//! received so far and the status that goes with them — until every partner has
//! answered and it is `COMPLETE`. Every answer is computed from that one stored record
//! and the instant the call was made, so the identifier-addressed read and the listing
//! never disagree about a search, a read never changes what the next read sees, and a
//! search is reachable only through the regional endpoint it was started on and only
//! for the 24 hours the model gives it.
//!
//! The clock's own progression — a search running with a prefix of its answers,
//! `updatedAt` naming the instant the last answer arrived, the coverage a partner
//! reports for a country, and the `bandwidth` that narrows the answers — is driven
//! leg by leg against a clock the test supplies, in
//! `src/state/partner_availability.rs`; this suite asserts what a CLIENT sees of it:
//! the modelled shapes, the invariants that hold at every read, and the refusals.
//!
//! The tables' rows differ along what the rules generalise over: how a caller spells an
//! address, the country it names, the bandwidth the search is narrowed by, the Region
//! the request is signed for, the `clientToken` a retry carries, and the page size a
//! listing is walked at.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::cursor_not_issued_message;
use service_com_amazonaws_interconnect_interconnect::state::partner_availability::{
    search_not_retrievable_message, search_token_reused_message, COVERAGE_CLASSES,
    LAST_MILE_PARTNERS, SEARCH_COMPLETE_STATUS, SEARCH_RUNNING_STATUS,
};

use crate::emulator::{code, message, text, Emulator, DEFAULT_SIGNING_REGION};

/// The error this service models for a fault in the request's own input (HTTP 400),
/// which is what a `clientToken` naming another search and a cursor the listing did not
/// issue are both refused with.
const VALIDATION_CODE: &str = "InterconnectValidationException";

/// The modelled shape that says a request named a resource this endpoint does not hold.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The status this service answers a fault in the REQUEST with, the absent-resource
/// shape included (`crate::scaffolded::wire_status`).
const CLIENT_FAULT_STATUS: u16 = 400;

/// A second Region, so a row can address one endpoint's search through another: a
/// search belongs to the Region it was started in.
const OTHER_REGION: &str = "us-west-2";

/// How long a wait for a search to settle runs before the case fails.
///
/// The clock owes a started search one answer per queried partner, so this is far past
/// the whole progression on purpose: what a case waits for is the STATUS, never a fixed
/// span, and a loaded host must not be what decides it.
const SETTLED_BUDGET: Duration = Duration::from_secs(60);

/// How often that wait re-reads.
const SETTLED_INTERVAL: Duration = Duration::from_millis(25);

/// `SearchIdentifier`: `^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`,
/// length exactly 36.
fn is_search_identifier(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    value.chars().count() == 36
        && groups.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&groups)
            .all(|(len, group)| group.len() == *len)
        && groups
            .iter()
            .all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// One `Address`, spelled however a row spells it.
fn address(street: &str, locality: &str, postal_code: &str, country: &str) -> Value {
    json!({
        "street": street,
        "locality": locality,
        "region": "VA",
        "postalCode": postal_code,
        "country": country,
    })
}

/// The address every row that is not about spelling uses.
fn us_address() -> Value {
    address("2121 Cooperative Way", "Ashburn", "20147", "US")
}

/// `StartPartnerAvailabilitySearch` in `region`, required to succeed.
async fn start_in(emulator: &Emulator, region: &str, request: Value) -> Value {
    emulator
        .ic_ok_in(region, "StartPartnerAvailabilitySearch", request)
        .await
}

/// The request a start is made with: the address, and the members a row supplies.
fn start_request(address: Value, bandwidth: Option<&str>, client_token: Option<&str>) -> Value {
    let mut request = Map::new();
    request.insert("address".to_string(), address);
    if let Some(bandwidth) = bandwidth {
        request.insert("bandwidth".to_string(), json!(bandwidth));
    }
    if let Some(token) = client_token {
        request.insert("clientToken".to_string(), json!(token));
    }
    Value::Object(request)
}

/// `GetPartnerAvailabilitySearch` in `region`, as a `(status, body)` pair.
async fn get_in(emulator: &Emulator, region: &str, id: &str) -> (u16, Value) {
    emulator
        .ic_in(
            region,
            "GetPartnerAvailabilitySearch",
            json!({ "searchIdentifier": id }),
        )
        .await
}

/// The results a read reported.
fn results(body: &Value) -> Vec<Value> {
    body["results"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("results is a list in {body:?}"))
}

/// The `partnerId`s of a read's results, in the order they arrived.
fn partner_ids(body: &Value) -> Vec<String> {
    results(body)
        .iter()
        .map(|result| text(result, "partnerId"))
        .collect()
}

/// Read `id` until the search it names reports `COMPLETE`, answering that read — and
/// every read taken on the way, so a case can assert what holds at EVERY read rather
/// than only at the end.
///
/// Waits for the STATUS, never for a span: the loop re-reads until the search has
/// settled or the generous deadline above passes.
async fn settle(emulator: &Emulator, region: &str, id: &str) -> (Value, Vec<Value>) {
    let started = Instant::now();
    let mut seen = Vec::new();
    loop {
        let (status, body) = get_in(emulator, region, id).await;
        assert_eq!(
            status, 200,
            "case {id:?}: expected HTTP 200 from the read, got {status} with {body:?}"
        );
        seen.push(body.clone());
        if text(&body["metadata"], "status") == SEARCH_COMPLETE_STATUS {
            return (body, seen);
        }
        assert!(
            started.elapsed() < SETTLED_BUDGET,
            "case {id:?}: expected the search to settle within {SETTLED_BUDGET:?}, it still reports {:?}",
            text(&body["metadata"], "status")
        );
        tokio::time::sleep(SETTLED_INTERVAL).await;
    }
}

/// One page of the listing in `region`, as a `(status, body)` pair.
async fn list_in(
    emulator: &Emulator,
    region: &str,
    next_token: Option<&str>,
    max_results: Option<i64>,
) -> (u16, Value) {
    let mut request = Map::new();
    if let Some(token) = next_token {
        request.insert("nextToken".to_string(), json!(token));
    }
    if let Some(max) = max_results {
        request.insert("maxResults".to_string(), json!(max));
    }
    emulator
        .ic_in(
            region,
            "ListPartnerAvailabilitySearches",
            Value::Object(request),
        )
        .await
}

/// Every search the endpoint of `region` lists, walked at `max_results` a page.
async fn listed_in(emulator: &Emulator, region: &str, max_results: Option<i64>) -> Vec<Value> {
    let mut items = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let (status, body) = list_in(emulator, region, token.as_deref(), max_results).await;
        assert_eq!(
            status, 200,
            "case {region:?}: expected HTTP 200 from the listing, got {status} with {body:?}"
        );
        items.extend(
            body["items"]
                .as_array()
                .unwrap_or_else(|| panic!("items is a list in {body:?}"))
                .clone(),
        );
        match body["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return items,
        }
    }
}

/// A start reports a server-minted `SearchIdentifier` and the standardized form of the
/// address it will search, and the read of that search reports the same address back.
///
/// The rows differ along how a caller spells one address — padded, internally spaced,
/// lower-case codes, the three-letter country form — because what the member documents
/// is the STANDARDIZED form, not the text sent.
#[tokio::test]
async fn start_reports_a_minted_identifier_and_the_standardized_address() {
    let emulator = Emulator::new();
    let rows: [(&str, Value); 5] = [
        ("already standardized", us_address()),
        (
            // `country` is `@length(min: 2, max: 3)`, so a padded country code is
            // refused at the request boundary before any handler runs: this row pads
            // the members whose bounds a padded value stays inside.
            "padded",
            address("  2121 Cooperative Way ", " Ashburn ", " 20147 ", "us"),
        ),
        (
            "internal runs",
            address("2121   Cooperative\tWay", "Ashburn", "20147", "us"),
        ),
        (
            "three-letter country",
            address("2121 Cooperative Way", "Ashburn", "20147", "usa"),
        ),
        (
            "another country's codes",
            address("10 Downing St", "London", "sw1a 2aa", "gb"),
        ),
    ];
    let mut minted: BTreeSet<String> = BTreeSet::new();
    for (case, sent) in rows {
        let started = start_in(
            &emulator,
            DEFAULT_SIGNING_REGION,
            start_request(sent.clone(), None, None),
        )
        .await;
        let id = text(&started, "id");
        assert!(
            is_search_identifier(&id),
            "case {case:?}: expected a modelled SearchIdentifier, got {id:?}"
        );
        assert!(
            minted.insert(id.clone()),
            "case {case:?}: expected a fresh identifier, got {id:?} again"
        );

        let canonical = started["canonicalAddress"].clone();
        for member in ["street", "locality", "region", "postalCode", "country"] {
            let value = text(&canonical, member);
            assert!(
                !value.is_empty() && value == value.trim() && !value.contains("  "),
                "case {case:?}: expected {member} standardized, got {value:?}"
            );
        }
        for member in ["postalCode", "country"] {
            let value = text(&canonical, member);
            assert_eq!(
                value,
                value.to_uppercase(),
                "case {case:?}: expected {member} folded up, got {value:?}"
            );
        }

        // The address the search RUNS on is the one it was started with: the read
        // reports "the standardized Address that was searched", so a round trip through
        // the store returns the value the start handed back.
        let (status, read) = get_in(&emulator, DEFAULT_SIGNING_REGION, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the read, got {status} with {read:?}"
        );
        assert_eq!(
            read["metadata"]["address"], canonical,
            "case {case:?}: expected the read to report the address the search runs on"
        );
        assert_eq!(
            text(&read["metadata"], "id"),
            id,
            "case {case:?}: expected the read to report the identifier it was asked for"
        );
        assert!(
            [SEARCH_RUNNING_STATUS, SEARCH_COMPLETE_STATUS]
                .contains(&text(&read["metadata"], "status").as_str()),
            "case {case:?}: expected a modelled SearchStatus, got {:?}",
            text(&read["metadata"], "status")
        );
    }
}

/// A started search runs and then settles: every read reports the answers received so
/// far, a prefix of the answers the settled search reports, with the status that goes
/// with how many have arrived — and nothing a read does changes what the next one sees.
#[tokio::test]
async fn a_started_search_runs_and_settles_with_every_partner_answered() {
    let emulator = Emulator::new();
    let started = start_in(
        &emulator,
        DEFAULT_SIGNING_REGION,
        start_request(us_address(), None, None),
    )
    .await;
    let id = text(&started, "id");

    let (settled, seen) = settle(&emulator, DEFAULT_SIGNING_REGION, &id).await;
    let answered = partner_ids(&settled);
    assert!(
        !answered.is_empty(),
        "case \"settled\": expected the queried partners to have answered, got {settled:?}"
    );
    assert_eq!(
        answered.iter().collect::<BTreeSet<_>>().len(),
        answered.len(),
        "case \"settled\": expected one answer per partner, got {answered:?}"
    );

    // What held at EVERY read on the way: the answers so far are a prefix of the
    // settled ones, and the status says "running" exactly while some are missing.
    for (index, body) in seen.iter().enumerate() {
        let so_far = partner_ids(body);
        assert_eq!(
            so_far,
            answered[..so_far.len()].to_vec(),
            "case \"read {index}\": expected the answers so far to be a prefix of the settled ones"
        );
        let status = text(&body["metadata"], "status");
        let expected = if so_far.len() < answered.len() {
            SEARCH_RUNNING_STATUS
        } else {
            SEARCH_COMPLETE_STATUS
        };
        assert_eq!(
            status, expected,
            "case \"read {index}\": expected {expected} with {} of {} answers in",
            so_far.len(),
            answered.len()
        );
    }

    // Every modelled member of an answer, as the model constrains it.
    for result in results(&settled) {
        let coverage = text(&result, "status");
        assert!(
            COVERAGE_CLASSES.contains(&coverage.as_str()),
            "case {:?}: expected one of the documented coverage classes {COVERAGE_CLASSES:?}, got {coverage:?}",
            text(&result, "partnerId")
        );
        assert!(
            !text(&result, "partnerName").is_empty(),
            "case {:?}: expected the partner's name, got {result:?}",
            text(&result, "partnerId")
        );
        assert_eq!(
            result["canonicalAddress"], settled["metadata"]["address"],
            "case {:?}: expected the answer to name the address the search runs on",
            text(&result, "partnerId")
        );
        assert!(
            result["availableBandwidths"].is_array(),
            "case {:?}: expected the bandwidths it offers, got {result:?}",
            text(&result, "partnerId")
        );
        if let Some(sla) = result["sla"].as_f64() {
            assert!(
                (0.0..=100.0).contains(&sla),
                "case {:?}: expected an sla inside the modelled range 0..=100, got {sla}",
                text(&result, "partnerId")
            );
        }
    }

    // `createdAt` never moves, and `updatedAt` names the instant the last answer
    // arrived, so a search that has taken answers reports a later one.
    let created = settled["metadata"]["createdAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("createdAt is a timestamp in {settled:?}"));
    let updated = settled["metadata"]["updatedAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("updatedAt is a timestamp in {settled:?}"));
    assert!(
        updated > created,
        "case \"settled\": expected updatedAt past createdAt once answers arrived, got {created} then {updated}"
    );

    // A read reports; it does not advance anything. Two reads of a settled search are
    // the same answer.
    let (_, again) = get_in(&emulator, DEFAULT_SIGNING_REGION, &id).await;
    assert_eq!(
        again, settled,
        "case \"read twice\": expected a reporting operation to leave the search as it found it"
    );
}

/// `bandwidth` limits the answers to the partners that offer it at the searched
/// address, and changes nothing else about what each of them reports.
///
/// The expectation is computed from the UNNARROWED search's own answers — the rows are
/// every bandwidth the partners offer there, plus one none of them does — so no row
/// restates the published catalog.
#[tokio::test]
async fn the_bandwidth_narrows_the_answers_to_the_partners_that_offer_it() {
    let emulator = Emulator::new();

    // The rows: every bandwidth the published catalog offers, plus one value no
    // partner offers, so the table drives the empty answer too. The catalog is read
    // for the ROWS only — what each row expects is computed from the unnarrowed
    // search's own answers below.
    let offered: BTreeSet<String> = LAST_MILE_PARTNERS
        .iter()
        .flat_map(|partner| partner.bandwidths.iter().map(|bandwidth| (*bandwidth).to_string()))
        .collect();
    assert!(
        !offered.is_empty(),
        "case \"setup\": expected the published catalog to offer bandwidths"
    );
    let rows: Vec<String> = offered
        .iter()
        .cloned()
        .chain(["40Gbps".to_string()])
        .collect();

    // Every search of the table is started BEFORE any of them is waited out, so the
    // whole table waits out one progression rather than one each.
    let unnarrowed = text(
        &start_in(
            &emulator,
            DEFAULT_SIGNING_REGION,
            start_request(us_address(), None, None),
        )
        .await,
        "id",
    );
    let mut started = Vec::new();
    for bandwidth in &rows {
        let search = start_in(
            &emulator,
            DEFAULT_SIGNING_REGION,
            start_request(us_address(), Some(bandwidth), None),
        )
        .await;
        started.push((bandwidth.clone(), text(&search, "id")));
    }

    let (whole, _) = settle(&emulator, DEFAULT_SIGNING_REGION, &unnarrowed).await;
    let answers = results(&whole);
    for (bandwidth, id) in started {
        let (narrowed, _) = settle(&emulator, DEFAULT_SIGNING_REGION, &id).await;
        let expected: Vec<Value> = answers
            .iter()
            .filter(|answer| {
                answer["availableBandwidths"]
                    .as_array()
                    .is_some_and(|offered| offered.iter().any(|value| value == &json!(bandwidth)))
            })
            .cloned()
            .collect();
        let reported = results(&narrowed);
        assert_eq!(
            reported.len(),
            expected.len(),
            "case {bandwidth:?}: expected the partners that offer it, got {reported:?}"
        );
        for (answer, wanted) in reported.iter().zip(&expected) {
            assert_eq!(
                text(answer, "partnerId"),
                text(wanted, "partnerId"),
                "case {bandwidth:?}: expected the narrowed answers in the order they arrive"
            );
            assert_eq!(
                answer["availableBandwidths"], wanted["availableBandwidths"],
                "case {bandwidth:?} / {:?}: expected the narrowing to leave the partner's offering alone",
                text(answer, "partnerId")
            );
        }
        assert_eq!(
            text(&narrowed["metadata"], "status"),
            SEARCH_COMPLETE_STATUS,
            "case {bandwidth:?}: expected the narrowing to leave the search's own progression alone"
        );
    }
}

/// A search is reachable only by the identifier that was minted for it, through the
/// regional endpoint it was started on; every other well-formed identifier names
/// nothing this endpoint holds, and is refused with the modelled absent-resource shape
/// in this service's one wording for a read that could not be served.
#[tokio::test]
async fn a_search_resolves_only_for_the_endpoint_that_started_it() {
    let emulator = Emulator::new();
    let started = start_in(
        &emulator,
        DEFAULT_SIGNING_REGION,
        start_request(us_address(), None, None),
    )
    .await;
    let id = text(&started, "id");

    let rows: [(&str, &str, String); 3] = [
        (
            "never started",
            DEFAULT_SIGNING_REGION,
            "00000000-0000-4000-8000-000000000000".to_string(),
        ),
        ("another endpoint's search", OTHER_REGION, id.clone()),
        (
            "another endpoint, an identifier nobody minted",
            OTHER_REGION,
            "ffffffff-ffff-4fff-bfff-ffffffffffff".to_string(),
        ),
    ];
    for (case, region, identifier) in rows {
        let (status, body) = get_in(&emulator, region, &identifier).await;
        assert_eq!(
            status, CLIENT_FAULT_STATUS,
            "case {case:?}: expected HTTP {CLIENT_FAULT_STATUS}, got {status} with {body:?}"
        );
        assert!(
            code(&body).contains(NOT_FOUND_CODE),
            "case {case:?}: expected {NOT_FOUND_CODE}, got {:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            search_not_retrievable_message(&identifier),
            "case {case:?}: expected this service's one wording for a read it cannot serve"
        );
    }

    // The search the endpoint that started it DOES hold.
    let (status, _) = get_in(&emulator, DEFAULT_SIGNING_REGION, &id).await;
    assert_eq!(
        status, 200,
        "case \"the endpoint that started it\": expected HTTP 200, got {status}"
    );
}

/// The listing reports the searches of the Region it answers in, in identifier order,
/// pages them with a cursor of its own, and reports each one exactly as the
/// identifier-addressed read does.
#[tokio::test]
async fn the_listing_reports_this_endpoint_s_searches_and_pages_them() {
    let emulator = Emulator::new();
    let mut here: BTreeSet<String> = BTreeSet::new();
    for locality in ["Ashburn", "Columbus", "Portland"] {
        let started = start_in(
            &emulator,
            DEFAULT_SIGNING_REGION,
            start_request(
                address("2121 Cooperative Way", locality, "20147", "US"),
                None,
                None,
            ),
        )
        .await;
        here.insert(text(&started, "id"));
    }
    let elsewhere = text(
        &start_in(
            &emulator,
            OTHER_REGION,
            start_request(us_address(), None, None),
        )
        .await,
        "id",
    );

    // Every page size, including one that cuts the sequence into single-item pages:
    // the walk reports each search once and in identifier order, whatever the window.
    for max_results in [None, Some(1), Some(2), Some(100)] {
        let listed = listed_in(&emulator, DEFAULT_SIGNING_REGION, max_results).await;
        let ids: Vec<String> = listed.iter().map(|item| text(item, "id")).collect();
        assert_eq!(
            ids,
            here.iter().cloned().collect::<Vec<_>>(),
            "case maxResults {max_results:?}: expected this endpoint's searches once each, in identifier order"
        );
        assert!(
            !ids.contains(&elsewhere),
            "case maxResults {max_results:?}: expected another endpoint's search to be absent, got {ids:?}"
        );
    }
    let there: Vec<String> = listed_in(&emulator, OTHER_REGION, None)
        .await
        .iter()
        .map(|item| text(item, "id"))
        .collect();
    assert_eq!(
        there,
        vec![elsewhere.clone()],
        "case \"the other endpoint\": expected its own search and no other"
    );

    // A summary is the record the read reports, without the searched address — "each
    // item is a summary that doesn't include the searched address" — so every member it
    // carries matches the read's metadata.
    let summaries: BTreeMap<String, Value> = listed_in(&emulator, DEFAULT_SIGNING_REGION, None)
        .await
        .into_iter()
        .map(|item| (text(&item, "id"), item))
        .collect();
    for (id, summary) in &summaries {
        let (status, read) = get_in(&emulator, DEFAULT_SIGNING_REGION, id).await;
        assert_eq!(
            status, 200,
            "case {id:?}: expected HTTP 200 from the read, got {status} with {read:?}"
        );
        for member in ["id", "status"] {
            assert_eq!(
                text(summary, member),
                text(&read["metadata"], member),
                "case {id:?}: expected the summary's {member} to be the record's"
            );
        }
        for member in ["createdAt", "updatedAt"] {
            assert_eq!(
                summary[member], read["metadata"][member],
                "case {id:?}: expected the summary's {member} to be the record's"
            );
        }
        assert!(
            summary.get("address").is_none(),
            "case {id:?}: expected a summary to carry no searched address, got {summary:?}"
        );
    }

    // A cursor names a position in ONE walked sequence, and each regional endpoint
    // walks its own: one endpoint's cursor offered to another is refused, never served
    // with a page of a sequence it does not name.
    let (status, page) = list_in(&emulator, DEFAULT_SIGNING_REGION, None, Some(1)).await;
    assert_eq!(status, 200, "case \"setup\": expected HTTP 200, got {status}");
    let cursor = page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a page of one of three searches hands back a cursor: {page:?}"))
        .to_string();
    let (status, refused) = list_in(&emulator, OTHER_REGION, Some(&cursor), None).await;
    assert_eq!(
        status, CLIENT_FAULT_STATUS,
        "case \"another endpoint's cursor\": expected HTTP {CLIENT_FAULT_STATUS}, got {status} with {refused:?}"
    );
    assert!(
        code(&refused).contains(VALIDATION_CODE),
        "case \"another endpoint's cursor\": expected {VALIDATION_CODE}, got {:?}",
        code(&refused)
    );
    assert_eq!(
        message(&refused),
        cursor_not_issued_message("ListPartnerAvailabilitySearches"),
        "case \"another endpoint's cursor\": expected this service's one wording for a cursor it did not issue"
    );
}

/// A `clientToken` names the search it started: a repeat carrying it replays that
/// search and starts no second one, while a repeat carrying it with different
/// parameters is refused rather than answered with an unrelated search.
#[tokio::test]
async fn a_repeated_start_under_one_client_token_starts_one_search() {
    let emulator = Emulator::new();
    let token = "ic-partner-search-token";
    let first = start_in(
        &emulator,
        DEFAULT_SIGNING_REGION,
        start_request(us_address(), Some("1Gbps"), Some(token)),
    )
    .await;
    let id = text(&first, "id");

    // The SAME request replays the search the token started — including one whose
    // address is the same place spelled differently, because what the search runs on is
    // the standardized form.
    let rows: [(&str, Value); 2] = [
        ("the same request", us_address()),
        (
            "the same address, spelled differently",
            address("  2121   Cooperative Way ", "Ashburn", "20147", "us"),
        ),
    ];
    for (case, sent) in rows {
        let replayed = start_in(
            &emulator,
            DEFAULT_SIGNING_REGION,
            start_request(sent, Some("1Gbps"), Some(token)),
        )
        .await;
        assert_eq!(
            text(&replayed, "id"),
            id,
            "case {case:?}: expected the search the token started"
        );
        assert_eq!(
            replayed["canonicalAddress"], first["canonicalAddress"],
            "case {case:?}: expected the address that search runs on"
        );
    }

    // A token carrying a DIFFERENT request names a search other than the one this call
    // describes.
    let rows: [(&str, Value, Option<&str>); 3] = [
        ("another bandwidth", us_address(), Some("10Gbps")),
        ("no bandwidth at all", us_address(), None),
        (
            "another address",
            address("10 Downing St", "London", "SW1A 2AA", "GB"),
            Some("1Gbps"),
        ),
    ];
    for (case, sent, bandwidth) in rows {
        let (status, refused) = emulator
            .ic_in(
                DEFAULT_SIGNING_REGION,
                "StartPartnerAvailabilitySearch",
                start_request(sent, bandwidth, Some(token)),
            )
            .await;
        assert_eq!(
            status, CLIENT_FAULT_STATUS,
            "case {case:?}: expected HTTP {CLIENT_FAULT_STATUS}, got {status} with {refused:?}"
        );
        assert!(
            code(&refused).contains(VALIDATION_CODE),
            "case {case:?}: expected {VALIDATION_CODE}, got {:?}",
            code(&refused)
        );
        assert_eq!(
            message(&refused),
            search_token_reused_message(token, &id),
            "case {case:?}: expected this service's one wording for a token already used"
        );
    }

    // A token is scoped to the endpoint that first carried it, and a fresh token is a
    // fresh search: the endpoint's listing holds exactly the searches that were
    // started on it.
    let other_region = start_in(
        &emulator,
        OTHER_REGION,
        start_request(us_address(), Some("1Gbps"), Some(token)),
    )
    .await;
    assert_ne!(
        text(&other_region, "id"),
        id,
        "case \"the same token on another endpoint\": expected a search of its own"
    );
    let fresh = start_in(
        &emulator,
        DEFAULT_SIGNING_REGION,
        start_request(us_address(), Some("1Gbps"), Some("ic-partner-search-token-2")),
    )
    .await;
    assert_ne!(
        text(&fresh, "id"),
        id,
        "case \"a fresh token\": expected a search of its own"
    );
    let listed: BTreeSet<String> = listed_in(&emulator, DEFAULT_SIGNING_REGION, None)
        .await
        .iter()
        .map(|item| text(item, "id"))
        .collect();
    assert_eq!(
        listed,
        [id, text(&fresh, "id")].into_iter().collect::<BTreeSet<_>>(),
        "case \"after the replays\": expected one search per distinct request, got {listed:?}"
    );
}
