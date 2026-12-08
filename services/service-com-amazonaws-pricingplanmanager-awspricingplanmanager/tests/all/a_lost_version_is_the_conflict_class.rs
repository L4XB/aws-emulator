// SPDX-License-Identifier: CC0-1.0

//! The PARTITION the model draws between the two client errors a mutating subscription
//! request can be refused with.
//!
//! RULE: which modelled client error refuses a mutating request is decided by WHAT the
//! request lost to, not by which operation asked. A request weighed against a version of
//! the record that is no longer the current one — an `If-Match` that is not the record's
//! current entity tag — is the conflict with the resource's current state, HTTP 409
//! `ConflictException` naming the subscription in its `@required` `resourceId`, which is
//! the case the model attaches to that error ("The request conflicts with the current state
//! of the resource. This typically occurs when the `ETag` value in the `If-Match` header
//! does not match the current version of the subscription. Retrieve the latest version and
//! retry.", `smithy_query(query="shape", shape="ConflictException")`); a request the record's
//! own state refuses while carrying the CURRENT version is the business-rule failure, HTTP
//! 400 `ValidationException` ("The request failed a business rule validation … or the
//! subscription might not be in the required state for this operation",
//! `smithy_query(query="shape", shape="ValidationException")`). So a client branching on the
//! class is told to re-read the record and retry exactly when a fresh tag can make the call
//! succeed, and not otherwise.
//!
//! Each row drives both sides through ONE operation on ONE record, so the two refusals are
//! told apart at the same instant and in the same state. The rows differ along the operation
//! and along the rule of the record's own state that refuses it. Which class a lost version
//! earns, across every mutator and every form of rejected tag, is the table in
//! `precondition_failure_is_one_mapping`, and the inertness of the refusal is
//! `subscription_refusal_surface`'s rule 3, so neither is repeated here.
//!
//! The HTTP harness is `subscription_wire_form`'s, so this file adds no second copy of it.

use serde_json::{json, Value};

use super::approve_status_admission::expected_approval_refusal;
use super::subscription_wire_form::{call, create, create_body, router};

/// The sentence a request that lost to the record's current version is refused with: the
/// model's own wording for that error class, with the rejected tag taken from the request.
fn lost_version_message(tag: &str) -> String {
    format!(
        "The ETag value '{tag}' in the If-Match header does not match the current version \
         of the subscription. Retrieve the latest version and retry."
    )
}

/// The rule: on one and the same record, a lost version is the conflict class and a rule
/// about the record's own state is the business-rule class.
#[tokio::test]
async fn a_lost_version_and_a_business_rule_are_different_classes() {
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
            expected: |_| "No scheduled updates found for this subscription.".to_string(),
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
        // refuse this very call, and the lost version is still what it is answered with.
        let conflicted = call(&router, operation, body.clone(), Some(rejected)).await;
        assert_eq!(
            (conflicted.status, conflicted.error_code.as_deref()),
            (409, Some("ConflictException")),
            "case {case:?}: a lost version is 409 ConflictException, got {} {:?}",
            conflicted.status,
            conflicted.body
        );
        assert_eq!(
            conflicted.message(case),
            lost_version_message(rejected),
            "case {case:?}: unexpected message for {:?}",
            conflicted.body
        );
        assert_eq!(
            conflicted.opt_string("resourceId").as_deref(),
            Some(arn.as_str()),
            "case {case:?}: resourceId must name the subscription whose version the request \
             lost to, got {:?}",
            conflicted.body
        );
        assert_eq!(
            conflicted.etag, None,
            "case {case:?}: a refused mutation publishes no entity tag, got {:?}",
            conflicted.etag
        );

        // The same request under the version the create published: the record's own state
        // rule answers it, in the other class and in its own sentence.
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
            lost_version_message(&current),
            "case {case:?}: a request carrying the current version is not a lost version"
        );
    }
}
