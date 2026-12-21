// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the refusal of a `nextToken` this service never issued.
//!
//! The rule under test: every paginated read of this service pages with a token IT handed
//! back, so a token it never issued is refused with the modeled `ValidationException` (HTTP
//! 400) whose message is the fixed sentence "The provided next token is not valid." — no
//! variable part, and the rejected token is not echoed back. A token the service DID hand
//! back still pages, so the refusal is about the token's provenance and not about paging.
//!
//! The harness (`Emulator`) is the one every other suite in this target drives the service
//! with, so these tests go through routing, deserialization, constraint validation, the
//! handler and serialization, exactly as the router does in production.

use serde_json::json;

use crate::farm_queue_job::{error_code, string_at, Emulator};
use crate::fleet::create_fleet;

/// The sentence this service refuses a token it never issued with.
const INVALID_NEXT_TOKEN: &str = "The provided next token is not valid.";

/// Create a budget of `farm_id` tracking the usage of `queue_id`, so `ListBudgets` has
/// something to page over.
async fn budget(emulator: &Emulator, farm_id: &str, queue_id: &str, display_name: &str) {
    let (status, body) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/budgets"),
            json!({
                "displayName": display_name,
                "description": "a budget",
                "usageTrackingResource": {"queueId": queue_id},
                "approximateDollarLimit": 100.0,
                "actions": [{
                    "type": "STOP_SCHEDULING_AND_COMPLETE_TASKS",
                    "thresholdPercentage": 80.0,
                }],
                "schedule": {"fixed": {
                    "startTime": "2023-10-12T00:00:00Z",
                    "endTime": "2033-10-12T00:00:00Z",
                }},
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateBudget {display_name}: expected 200, got {status} with {body}"
    );
}

/// Create a limit of `farm_id`, so `ListLimits` has something to page over.
async fn limit(emulator: &Emulator, farm_id: &str, display_name: &str) {
    let (status, body) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/limits"),
            json!({
                "displayName": display_name,
                "amountRequirementName": "amount.worker_vcpu",
                "maxCount": 4,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateLimit {display_name}: expected 200, got {status} with {body}"
    );
}

#[tokio::test]
async fn an_unissued_next_token_is_refused_with_the_services_own_sentence() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Token farm").await;
    let queue_id = emulator.queue(&farm_id, "the first queue").await;
    emulator.queue(&farm_id, "the second queue").await;
    create_fleet(&emulator, &farm_id, "the first fleet").await;
    create_fleet(&emulator, &farm_id, "the second fleet").await;
    budget(&emulator, &farm_id, &queue_id, "the first budget").await;
    budget(&emulator, &farm_id, &queue_id, "the second budget").await;
    limit(&emulator, &farm_id, "the first limit").await;

    // The rows are the collections this slice of the API pages over, each read through the
    // path the model lays out for it.
    let collections: Vec<(&str, String)> = vec![
        ("ListFarms", "/2023-10-12/farms".to_string()),
        ("ListQueues", format!("/2023-10-12/farms/{farm_id}/queues")),
        ("ListFleets", format!("/2023-10-12/farms/{farm_id}/fleets")),
        ("ListBudgets", format!("/2023-10-12/farms/{farm_id}/budgets")),
        ("ListLimits", format!("/2023-10-12/farms/{farm_id}/limits")),
    ];
    // The token forms differ along what a client could present — one fabricated by hand, and
    // two shaped like ids of this API that name no resource this emulator holds (a minted id
    // is a hash digest, so an all-zero one is issued by nothing).
    let zeroes = "0".repeat(32);
    let shaped_like_a_queue = format!("queue-{zeroes}");
    let shaped_like_a_farm = format!("farm-{zeroes}");
    let tokens: [&str; 3] = [
        "never-issued-by-this-service",
        &shaped_like_a_queue,
        &shaped_like_a_farm,
    ];

    for (operation, path) in &collections {
        for token in tokens {
            let (status, body) = emulator.get(&format!("{path}?nextToken={token}")).await;
            assert_eq!(
                (status, error_code(&body), string_at(&body, "message")),
                (
                    400,
                    "ValidationException".to_string(),
                    INVALID_NEXT_TOKEN.to_string()
                ),
                "case {operation:?} with {token:?}: expected a 400 ValidationException saying \
                 {INVALID_NEXT_TOKEN:?}, got {status} with {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_token_the_service_issued_still_pages() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Issued token farm").await;
    let first = emulator.queue(&farm_id, "the first queue").await;
    let second = emulator.queue(&farm_id, "the second queue").await;

    // One page of one queue hands back the token the next page starts at, and that token is
    // served: the refusal above is about a token this service never issued, so it cannot
    // reject the ones it did.
    let path = format!("/2023-10-12/farms/{farm_id}/queues");
    let (status, body) = emulator.get(&format!("{path}?maxResults=1")).await;
    assert_eq!(
        status, 200,
        "the first page: expected 200, got {status} with {body}"
    );
    let token = string_at(&body, "nextToken");
    let (status, next) = emulator
        .get(&format!("{path}?maxResults=1&nextToken={token}"))
        .await;
    assert_eq!(
        status, 200,
        "the second page under an issued token: expected 200, got {status} with {next}"
    );
    let paged: Vec<String> = [&body, &next]
        .iter()
        .flat_map(|page| {
            page["queues"]
                .as_array()
                .unwrap_or_else(|| panic!("expected a queues list in {page}"))
                .iter()
                .map(|summary| string_at(summary, "queueId"))
                .collect::<Vec<String>>()
        })
        .collect();
    let mut expected = vec![first, second];
    expected.sort();
    let mut paged_sorted = paged.clone();
    paged_sorted.sort();
    assert_eq!(
        paged_sorted, expected,
        "expected the pages of one to concatenate to every queue, got {paged:?}"
    );
    assert!(
        next.get("nextToken").is_none(),
        "expected no token once the list is exhausted, got {next}"
    );
}
