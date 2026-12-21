// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a DataZone subscription-request decision asked for AGAIN.
//!
//! The rule under test: `AcceptSubscriptionRequest` and `RejectSubscriptionRequest` are both
//! `@idempotent` (smithy_query
//! operation="AcceptSubscriptionRequest,RejectSubscriptionRequest"), so asking one of them
//! for the decision a request ALREADY carries is a repeat of the decision that was taken, not
//! a second decision: the call answers 200 with the stored record and writes NOTHING — no
//! further reviewer, no comment, no later `updatedAt` and no second access. Only the OPPOSITE
//! decision has none left to take on such a request, and that one is refused 400
//! `ValidationException` in its own wording.
//!
//! The rows differ along what the rule generalises over: which decision is repeated, HOW the
//! request reached the status it carries (a decision call took it, or the ask itself resolved
//! it because the asker owns the producing project), and whether the first call and the
//! repeat carry a `decisionComment` — including a repeat whose comment differs from the one
//! the record holds, which the repeat must not record.
//!
//! Every assertion is made on the HTTP answer only — a handler that answered from a
//! hardcoded value instead of from the store fails here. One FIXTURE seam reaches into the
//! store, the DataZone user a producing project belongs to
//! ([`crate::harness::attribute_project_to`]): a project is attributed to the user that
//! created it and this emulator authenticates every caller as one user, so no wire call
//! records a project somebody else owns. Nothing is ASSERTED from a store. The stored record
//! is read back through the reader every subscription suite shares
//! ([`crate::subscription_request_decisions::read_back`]), and the access it granted through
//! theirs ([`crate::subscription_request_served_answers::accesses_of`]).

use crate::harness::{attribute_project_to, Emulator};
// The listing fixture and the two readers the subscription suites share, so nothing here
// carries a second copy of any of them: the stored record as
// `GetSubscriptionRequestDetails` reports it, and the accesses `ListSubscriptions` reports
// for one request.
use crate::subscription_request_decisions::{publish_asset_listing, read_back as record};
use crate::subscription_request_served_answers::accesses_of as accesses;
use serde_json::{json, Value};
// The messages and enum members as the service states them, so a drift between these and what
// goes on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    cannot_reject_message, SUBSCRIPTION_ALREADY_DECIDED_MESSAGE,
    SUBSCRIPTION_REQUEST_STATUS_ACCEPTED, SUBSCRIPTION_REQUEST_STATUS_REJECTED,
};

/// A `UserProfileId`-shaped id (hex groups 8-4-4-4-12, smithy_query shape="UserProfileId") of
/// some OTHER DataZone user: who a producing project the caller does not own belongs to, so
/// an ask against its listing awaits a decision.
const ANOTHER_OWNER: &str = "c21d4b73-9e8f-4a05-b6c7-1d2e3f4a5b6c";

/// One row: a request driven to the status it carries, then the decision it already carries
/// asked for again and the opposite one asked for after it.
struct Repeat {
    label: &'static str,
    /// Whether the ask is made against the listing of a project the CALLER owns, which is
    /// what resolves the ask when it is made (so no decision call takes it).
    resolved_by_the_ask: bool,
    /// `accept` or `reject`: the decision the request carries, and the one asked for again.
    decision: &'static str,
    /// The comment the first decision call carried, when a call took the decision at all.
    first_comment: Option<&'static str>,
    /// The comment the REPEAT carries, which the record must not gain.
    repeat_comment: Option<&'static str>,
    /// The `SubscriptionRequestStatus` the record carries throughout.
    status: &'static str,
    /// How many accesses the request holds: an accepted ask granted one, a rejected ask none.
    accesses: usize,
}

/// The decision the request does NOT carry, which is the one with none left to take.
fn opposite(decision: &str) -> &'static str {
    if decision == "accept" {
        "reject"
    } else {
        "accept"
    }
}

/// A `decisionComment` body, or no body at all when the call carries no comment.
fn comment_body(comment: Option<&str>) -> Option<Value> {
    comment.map(|comment| json!({ "decisionComment": comment }))
}

#[tokio::test]
async fn a_decision_asked_for_again_answers_the_one_already_taken_and_writes_nothing() {
    let rows = [
        Repeat {
            label: "an accept a decision call took, repeated with another comment",
            resolved_by_the_ask: false,
            decision: "accept",
            first_comment: Some("the access is granted"),
            repeat_comment: Some("a second opinion"),
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            accesses: 1,
        },
        Repeat {
            label: "an accept taken with no comment, repeated with none either",
            resolved_by_the_ask: false,
            decision: "accept",
            first_comment: None,
            repeat_comment: None,
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            accesses: 1,
        },
        Repeat {
            label: "the accept the ask itself resolved, asked for with a comment",
            resolved_by_the_ask: true,
            decision: "accept",
            first_comment: None,
            repeat_comment: Some("the owner asks again"),
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            accesses: 1,
        },
        Repeat {
            label: "a reject a decision call took, repeated with no comment",
            resolved_by_the_ask: false,
            decision: "reject",
            first_comment: Some("the access is refused"),
            repeat_comment: None,
            status: SUBSCRIPTION_REQUEST_STATUS_REJECTED,
            accesses: 0,
        },
    ];

    // One emulator and one settled domain for every row: each row publishes its own asset
    // type, asset and listing, and makes its own ask, so no row is answered out of what
    // another left behind.
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("decision-repeats").await;
    let consumer = dz.project(&domain, "consumer").await;
    // Two producing projects: one the caller does NOT own, whose listings are asked for with
    // an ask that awaits a decision, and one it does, whose listings the ask itself resolves.
    let other_producer = dz.project(&domain, "producer of another owner").await;
    let own_producer = dz.project(&domain, "producer of the caller").await;

    for (index, row) in rows.iter().enumerate() {
        let producer = if row.resolved_by_the_ask {
            &own_producer
        } else {
            &other_producer
        };
        let (_asset, listing) =
            publish_asset_listing(&dz, &domain, producer, &format!("RepeatType{index}")).await;
        // The ask awaits a decision only while the asker does not own the producing project,
        // so that project is handed over after its listing is published and before any ask is
        // made against it.
        if !row.resolved_by_the_ask {
            attribute_project_to(&engine, &domain, producer, ANOTHER_OWNER);
        }

        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/subscription-requests"),
                Some(json!({
                    "subscribedPrincipals": [{ "project": { "identifier": consumer } }],
                    "subscribedListings": [{ "identifier": listing }],
                    "requestReason": row.label,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the fixture's ask: expected 201, got {} {:?}",
            row.label, created.status, created.body
        );
        let id = created.s("id");

        // The answer the repeat has to reproduce: the one the decision was taken with — the
        // decision call's, or the create's for an ask the asker's own ownership resolved.
        let taken = if row.resolved_by_the_ask {
            created.body.clone()
        } else {
            let decided = dz
                .call(
                    "PUT",
                    &format!(
                        "/v2/domains/{domain}/subscription-requests/{id}/{}",
                        row.decision
                    ),
                    comment_body(row.first_comment),
                )
                .await;
            assert_eq!(
                decided.status, 200,
                "case {:?}: the first {}: expected 200, got {} {:?}",
                row.label, row.decision, decided.status, decided.body
            );
            decided.body
        };
        assert_eq!(
            taken.get("status").and_then(Value::as_str),
            Some(row.status),
            "case {:?}: the fixture's request must carry {}, got {taken:?}",
            row.label,
            row.status
        );
        let stored = record(&dz, &domain, &id).await;
        let granted = accesses(&dz, &domain, &id).await;
        assert_eq!(
            granted.len(),
            row.accesses,
            "case {:?}: what the decision granted, got {granted:?}",
            row.label
        );

        // The decision ASKED FOR AGAIN: the same effect, so the same answer, and nothing is
        // written — whatever comment this repeat carries.
        let repeated = dz
            .call(
                "PUT",
                &format!(
                    "/v2/domains/{domain}/subscription-requests/{id}/{}",
                    row.decision
                ),
                comment_body(row.repeat_comment),
            )
            .await;
        assert_eq!(
            (repeated.status, &repeated.body),
            (200, &taken),
            "case {:?}: a repeated {} answers the record the decision left, got {} {:?}",
            row.label,
            row.decision,
            repeated.status,
            repeated.body
        );
        assert_eq!(
            record(&dz, &domain, &id).await,
            stored,
            "case {:?}: the repeated {} wrote nothing",
            row.label,
            row.decision
        );
        assert_eq!(
            accesses(&dz, &domain, &id).await,
            granted,
            "case {:?}: the repeated {} granted nothing further",
            row.label,
            row.decision
        );

        // The OPPOSITE decision has none left to take on this request: it is refused in its
        // own wording, and writes nothing either.
        let other = opposite(row.decision);
        let refusal = if other == "accept" {
            SUBSCRIPTION_ALREADY_DECIDED_MESSAGE.to_string()
        } else {
            cannot_reject_message(row.status)
        };
        let refused = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscription-requests/{id}/{other}"),
                comment_body(Some("the opposite decision")),
            )
            .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code.as_str(),
                refused.body.get("message").and_then(Value::as_str)
            ),
            (400, "ValidationException", Some(refusal.as_str())),
            "case {:?}: the {other} after the {}: expected 400 ValidationException \
             {refusal:?}, got {} {:?}",
            row.label,
            row.decision,
            refused.status,
            refused.body
        );
        assert_eq!(
            record(&dz, &domain, &id).await,
            stored,
            "case {:?}: the refused {other} wrote nothing",
            row.label
        );
        assert_eq!(
            accesses(&dz, &domain, &id).await,
            granted,
            "case {:?}: the refused {other} granted nothing further",
            row.label
        );
    }
}
