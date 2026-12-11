// SPDX-License-Identifier: CC0-1.0

//! The PARTITION this service draws between the two client errors a mutating subscription
//! request can be refused with.
//!
//! RULE: which modelled client error refuses a mutating request is decided by WHAT the
//! request lost to, not by which operation asked. An `If-Match` value that is not the
//! subscription's current entity tag is a value the caller must correct — HTTP 400
//! `ValidationException` with `Invalid or outdated ETag '<tag>': retrieve current ETag and
//! retry.`, quoting the rejected tag and naming no resource — and so is a request that
//! carries the current tag and is refused by a rule about the record's own state ("The
//! request failed a business rule validation … or the subscription might not be in the
//! required state for this operation",
//! `smithy_query(query="shape", shape="ValidationException")`), each in its own sentence.
//! HTTP 409 `ConflictException` is left for the one refusal a fresh tag cannot clear: a
//! request carrying the record's CURRENT version that the record's own pending state
//! refuses, naming the subscription in its `@required` `resourceId`. So a client branching
//! on the class is sent to drop the pending change exactly when that is what stands in its
//! way, and is told to correct its own input otherwise.
//!
//! The rows of the first test drive both validation refusals through ONE operation on ONE
//! record, so the two are told apart at the same instant and in the same state; they differ
//! along the operation and along the rule of the record's own state that refuses it. The
//! second test walks one record through both CLASSES, so neither can be this service's
//! answer to everything. Which class a lost version earns across every mutator and every
//! form of rejected tag is the table in `precondition_failure_is_one_mapping`, and the
//! inertness of the refusal is `subscription_refusal_surface`'s rule 3, so neither is
//! repeated here.
//!
//! The HTTP harness is `subscription_wire_form`'s and the writer that places a pending
//! change's instants is `subscription_lifecycle`'s, so this file adds no second copy of
//! either, and no row waits on wall-clock time: an instant a row needs is WRITTEN into the
//! store the handlers read.

use std::sync::Arc;

use aws_smithy_types::DateTime;
use serde_json::{json, Value};

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::ops::cancel_subscription_change::CHANGE_PROCESSING_WINDOW_SECONDS;
use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::now as state_now;

use super::approve_status_admission::expected_approval_refusal;
use super::precondition_failure_is_one_mapping::stale_tag_message;
use super::subscription_lifecycle::{move_change_instants, NO_CANCELLABLE_CHANGE};
use super::subscription_wire_form::{call, create, create_body, router, router_on};

/// The conflict every mutator of this service answers a change already scheduled with.
const PENDING_CHANGE_MESSAGE: &str = "the subscription has a scheduled change pending; \
                                      cancel it with CancelSubscriptionChange before making \
                                      another change";

/// The rule: on one and the same record, a lost version and a rule about the record's own
/// state are both the business-rule class, each stating its own sentence.
#[tokio::test]
async fn a_lost_version_and_a_business_rule_state_different_sentences() {
    /// One request a rule about the record's own state refuses, under the record's current
    /// entity tag.
    struct Row {
        case: &'static str,
        operation: &'static str,
        /// Body members beyond `arn`.
        extra: fn() -> Value,
        /// The `approvalMode` its subject is created with, which is what puts the record in
        /// the state its own rule refuses the request from.
        approval: &'static str,
        /// The sentence that state rule refuses it with.
        expected: fn(&str) -> String,
    }

    let rows = [
        Row {
            case: "an approval of a subscription that is already active",
            operation: "ApprovePaidSubscription",
            extra: || json!({}),
            approval: "IMMEDIATE",
            expected: |arn| expected_approval_refusal(arn, "ACTIVE"),
        },
        Row {
            case: "a cancellation of a change there is none of",
            operation: "CancelSubscriptionChange",
            extra: || json!({}),
            approval: "IMMEDIATE",
            expected: |_| NO_CANCELLABLE_CHANGE.to_string(),
        },
    ];

    // A tag this service issues for no record, whose own tag is a small decimal revision.
    let rejected = "0";

    for Row {
        case,
        operation,
        extra,
        approval,
        expected,
    } in &rows
    {
        let router = router();
        let created = create(
            &router,
            create_body("CloudFront", "BUSINESS", 2, None, Some(approval)),
        )
        .await;
        let arn = created.string("arn");
        let current = created.require_etag(case);
        assert_ne!(
            current, rejected,
            "case {case:?}: the rejected tag must differ from the record's current one"
        );

        let mut body = extra();
        body["arn"] = json!(arn.clone());

        // The version the request was weighed against, first: the record's own state would
        // refuse this very call, and the tag it carries is still what answers it.
        let lost = call(&router, operation, body.clone(), Some(rejected)).await;
        assert_eq!(
            (lost.status, lost.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: a lost version is 400 ValidationException, got {} {:?}",
            lost.status,
            lost.body
        );
        assert_eq!(
            lost.message(case),
            stale_tag_message(rejected),
            "case {case:?}: unexpected message for {:?}",
            lost.body
        );
        assert_eq!(
            lost.opt_string("resourceId"),
            None,
            "case {case:?}: the value that failed validation is a request header, which \
             names no resource, got {:?}",
            lost.body
        );
        assert_eq!(
            lost.etag, None,
            "case {case:?}: a refused mutation publishes no entity tag, got {:?}",
            lost.etag
        );

        // The same request under the version the create published: the record's own state
        // rule answers it, in the same class and in its own sentence.
        let refused = call(&router, operation, body, Some(&current)).await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: a business-rule failure is 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        let message = refused.message(case);
        assert_eq!(
            message,
            expected(&arn),
            "case {case:?}: unexpected message for {:?}",
            refused.body
        );
        assert_ne!(
            message,
            stale_tag_message(&current),
            "case {case:?}: a request carrying the current version is not a lost version"
        );
        assert_ne!(
            message,
            lost.message(case),
            "case {case:?}: the two refusals must state different sentences"
        );
    }
}

/// The other side of the partition, on one record: the conflict class answers only a
/// request that carries the record's CURRENT version and loses to the change pending on it,
/// while the very same request under a tag the service did not issue is the business-rule
/// class quoting that tag.
///
/// The rows differ along the operation asked of the record carrying the pending change, so
/// the partition is not one operation's own.
#[tokio::test]
async fn the_conflict_class_answers_a_state_conflict_carried_under_the_current_version() {
    /// One operation asked of the record carrying the pending change, and the request it
    /// is asked with.
    struct Row {
        operation: &'static str,
        /// The body members beyond `arn`, given a resource the subscription covers.
        request: fn(&str, &str) -> Value,
    }

    // Requests the record admits apart from the change pending on it: a tier on the plan's
    // own ladder, a cancellation, and a resource the subscription already covers leaving it.
    let rows = [
        Row {
            operation: "UpdateSubscription",
            request: |arn, _| json!({"arn": arn, "planTier": "BUSINESS"}),
        },
        Row {
            operation: "CancelSubscription",
            request: |arn, _| json!({"arn": arn}),
        },
        Row {
            operation: "DisassociateResourcesFromSubscription",
            request: |arn, resource| json!({"arn": arn, "resourceArns": [resource]}),
        },
    ];

    // A tag this service issues for no record, whose own tag is a small decimal revision.
    let rejected = "not-a-revision";

    for Row { operation, request } in rows {
        // A router of its own per row: a resource is covered by at most one subscription.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(Arc::clone(&engine));
        let body = create_body("CloudFront", "PREMIUM", 3, None, Some("IMMEDIATE"));
        let covered = body["resourceArns"]
            .as_array()
            .and_then(|arns| arns.last())
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {operation}: the body names resources"))
            .to_string();
        let created = create(&router, body).await;
        let arn = created.string("arn");

        // A pending DOWNGRADE, placed well outside the window in which it can no longer be
        // cancelled, so it stays the record's pending change however long the host takes.
        let scheduled = call(
            &router,
            "UpdateSubscription",
            json!({"arn": arn.clone(), "planTier": "PRO"}),
            Some(&created.require_etag(operation)),
        )
        .await;
        assert_eq!(
            scheduled.status, 200,
            "case {operation}: the downgrade must be scheduled, got {} {:?}",
            scheduled.status, scheduled.body
        );
        move_change_instants(
            &engine,
            &arn,
            DateTime::from_secs(state_now().secs() + 10 * CHANGE_PROCESSING_WINDOW_SECONDS),
            operation,
        );
        let pending = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        let current = pending.require_etag(operation);
        assert!(
            pending.body.get("scheduledChange").is_some(),
            "case {operation}: the record must still carry the pending change, got {:?}",
            pending.body
        );

        // Under the record's current version: the conflict, naming the subscription.
        let conflict = call(&router, operation, request(&arn, &covered), Some(&current)).await;
        assert_eq!(
            (conflict.status, conflict.error_code.as_deref()),
            (409, Some("ConflictException")),
            "case {operation}: a change pending under the current version is 409 \
             ConflictException, got {} {:?}",
            conflict.status,
            conflict.body
        );
        assert_eq!(
            conflict.message(operation),
            PENDING_CHANGE_MESSAGE,
            "case {operation}: unexpected message for {:?}",
            conflict.body
        );
        assert_eq!(
            conflict.opt_string("resourceId").as_deref(),
            Some(arn.as_str()),
            "case {operation}: the conflict must name the subscription, got {:?}",
            conflict.body
        );

        // The identical request under a tag the service did not issue: the other class,
        // quoting the tag rather than the record's state.
        let lost = call(&router, operation, request(&arn, &covered), Some(rejected)).await;
        assert_eq!(
            (lost.status, lost.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {operation}: a lost version is 400 ValidationException, got {} {:?}",
            lost.status,
            lost.body
        );
        assert_eq!(
            lost.message(operation),
            stale_tag_message(rejected),
            "case {operation}: unexpected message for {:?}",
            lost.body
        );

        // Neither refusal wrote: the record still carries the change and the same tag.
        let unchanged = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        assert_eq!(
            unchanged.body, pending.body,
            "case {operation}: a refused mutation must not change the subscription"
        );
        assert_eq!(
            unchanged.require_etag(operation),
            current,
            "case {operation}: a refused mutation must not mint a new tag"
        );
    }
}
