// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the request members that SELECT which resources a listing
//! reports — the identifiers a read looks up rather than resolves.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one recorded request:
//!
//! 1. `ListAgentRecommendationItems` reports the items held under the `recommendationArn` it
//!    is given: an ARN of THIS account that names no recommendation reports an empty page
//!    with the required `items` member present, whatever its Region or identifier, while an
//!    ARN attributing the recommendation to another account is the `404
//!    ResourceNotFoundException` the operation models — this endpoint can hold no
//!    recommendation for one.
//! 2. `ListNotifications` reports the notifications outstanding for the resources its
//!    selectors name, and its model declares no not-found error
//!    (`smithy_query(query="operation", operation="ListNotifications")`), so a `ResourceArn`
//!    that names no review template of this account selects nothing and the read answers an
//!    empty page — including one outside the FORM that member's `@pattern` declares, which
//!    is a documentation constraint on a key a caller may hand any ARN in.
//! 3. Every OTHER modelled requirement of that read is still applied: the two selectors stay
//!    mutually exclusive, a `WorkloadId` outside its own form is still refused, and a page
//!    size outside the published range is still refused — so rule 2 relaxed exactly one
//!    member and nothing else.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client is the shared `super::workload_harness`.

use serde_json::{json, Value};

use super::workload_harness::{encode_path_segment, Answer, Client, SIGNED_REGION};

/// `GET /api/v1/agent-recommendations/{recommendationArn}/items`. The ARN is a non-greedy
/// `@httpLabel`, so it travels percent-encoded in ONE path segment, exactly as an SDK sends
/// it.
async fn list_items(client: &Client, recommendation_arn: &str) -> Answer {
    client
        .send(
            "GET",
            &format!(
                "/api/v1/agent-recommendations/{}/items",
                encode_path_segment(recommendation_arn)
            ),
            None,
        )
        .await
}

/// `POST /notifications`, the wire form of `ListNotifications`.
async fn list_notifications(client: &Client, body: Value) -> Answer {
    client.send("POST", "/notifications", Some(body)).await
}

/// A well-formed `AgentRecommendationArn`
/// (`…:<account>:agent-recommendation/<8-4-4-4-12 lowercase hex>`) for `account` in
/// `region`, spelled here rather than minted, because what is under test is what a read
/// answers for an ARN no recommendation carries.
fn recommendation_arn(account: &str, region: &str, identifier: &str) -> String {
    format!("arn:aws:wellarchitected:{region}:{account}:agent-recommendation/{identifier}")
}

/// Rule 1: an ARN of this account naming no recommendation reports an empty page.
#[tokio::test]
async fn items_of_an_unheld_recommendation_of_this_account_are_an_empty_page() {
    let client = Client::new();
    let account = engine::emulator_account_id();
    let rows: Vec<(&str, String)> = vec![
        (
            "the lowest identifier the pattern admits",
            recommendation_arn(account, SIGNED_REGION, "00000000-0000-0000-0000-000000000000"),
        ),
        (
            "the highest identifier the pattern admits",
            recommendation_arn(account, SIGNED_REGION, "ffffffff-ffff-ffff-ffff-ffffffffffff"),
        ),
        (
            "an identifier in the middle of it",
            recommendation_arn(account, SIGNED_REGION, "3f2b91ca-77d0-4e16-9b4a-0c5e81fa2d37"),
        ),
        (
            "another Region of the same account",
            recommendation_arn(account, "eu-west-1", "3f2b91ca-77d0-4e16-9b4a-0c5e81fa2d37"),
        ),
    ];
    for (case, arn) in rows {
        let answer = list_items(&client, &arn).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a recommendation ARN of this account that names nothing must be \
             served, got {answer:?}"
        );
        assert_eq!(
            answer.body.get("items").and_then(Value::as_array),
            Some(&Vec::new()),
            "case {case:?}: the required items member must arrive empty, got {answer:?}"
        );
        assert!(
            answer.body.get("nextToken").is_none_or(Value::is_null),
            "case {case:?}: an empty page cannot be resumed, got {answer:?}"
        );
    }
}

/// Rule 1, the other side: an ARN naming another account's recommendation is the modelled
/// miss.
#[tokio::test]
async fn items_of_another_accounts_recommendation_are_not_found() {
    let client = Client::new();
    // Twelve digits each, as the modelled pattern requires, and neither one this emulator
    // serves ([`engine::emulator_account_id`]).
    for account in ["123456789012", "210987654321"] {
        let arn = recommendation_arn(
            account,
            SIGNED_REGION,
            "3f2b91ca-77d0-4e16-9b4a-0c5e81fa2d37",
        );
        let answer = list_items(&client, &arn).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {account:?}: another account's recommendation must be the modelled miss, \
             got {answer:?}"
        );
        assert_eq!(
            answer.body.get("ResourceId").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {account:?}: the miss names the ARN as sent, got {answer:?}"
        );
    }
}

/// Rule 2: a `ResourceArn` that names no review template selects nothing, whatever form it
/// takes.
#[tokio::test]
async fn notifications_for_a_resource_arn_naming_nothing_are_an_empty_page() {
    let client = Client::new();
    let account = engine::emulator_account_id();
    let rows: Vec<(&str, String)> = vec![
        (
            "a review-template ARN of the declared form that names nothing",
            format!(
                "arn:aws:wellarchitected:{SIGNED_REGION}:{account}:review-template/\
                 0123456789abcdef0123456789abcdef"
            ),
        ),
        (
            "a workload ARN, which the declared form does not admit",
            format!(
                "arn:aws:wellarchitected:{SIGNED_REGION}:{account}:workload/\
                 0123456789abcdef0123456789abcdef"
            ),
        ),
        (
            "a profile ARN, which the declared form does not admit",
            format!("arn:aws:wellarchitected:{SIGNED_REGION}:{account}:profile/abc123"),
        ),
        (
            "a review-template ARN whose identifier is not 32 hex characters",
            format!(
                "arn:aws:wellarchitected:{SIGNED_REGION}:{account}:review-template/\
                 00000000-0000-4000-8000-000000000000"
            ),
        ),
        (
            "a review-template ARN whose identifier is upper case",
            format!(
                "arn:aws:wellarchitected:{SIGNED_REGION}:{account}:review-template/\
                 0123456789ABCDEF0123456789ABCDEF"
            ),
        ),
        (
            "a review-template ARN of another account",
            "arn:aws:wellarchitected:us-west-2:123456789012:review-template/\
             0123456789abcdef0123456789abcdef"
                .to_string(),
        ),
    ];
    for (case, resource_arn) in rows {
        let answer = list_notifications(&client, json!({ "ResourceArn": resource_arn })).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a selector naming no resource must select nothing rather than be \
             refused, got {answer:?}"
        );
        assert_eq!(
            answer
                .body
                .get("NotificationSummaries")
                .and_then(Value::as_array),
            Some(&Vec::new()),
            "case {case:?}: the page must be present and empty, got {answer:?}"
        );
    }
}

/// Rule 3: every other modelled requirement of that read still refuses.
#[tokio::test]
async fn the_other_requirements_of_a_notification_listing_still_refuse() {
    let client = Client::new();
    let account = engine::emulator_account_id();
    let template_arn = format!(
        "arn:aws:wellarchitected:{SIGNED_REGION}:{account}:review-template/\
         0123456789abcdef0123456789abcdef"
    );
    let rows: Vec<(&str, Value)> = vec![
        (
            "both selectors at once",
            json!({
                "WorkloadId": "0123456789abcdef0123456789abcdef",
                "ResourceArn": template_arn,
            }),
        ),
        (
            "a WorkloadId outside its own form",
            json!({ "WorkloadId": "not-a-workload-id" }),
        ),
        (
            "a page size below the published minimum",
            json!({ "MaxResults": 0 }),
        ),
        (
            "a page size above the published maximum",
            json!({ "MaxResults": 51 }),
        ),
        (
            "a NextToken this service did not issue",
            json!({ "NextToken": "not-a-cursor" }),
        ),
    ];
    for (case, body) in rows {
        let answer = list_notifications(&client, body).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: this requirement is still applied, got {answer:?}"
        );
    }
}
