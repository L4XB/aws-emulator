// SPDX-License-Identifier: CC0-1.0

//! Every operation that resolves a subscription for a MUTATION answers a precondition
//! failure out of one mapping.
//!
//! One rule is pinned here, over a TABLE whose rows differ along the operation, the
//! members it carries beside the ARN, the approval mode its subject needs and whether a
//! fresh subject's own state admits its change: resolving the subscription a mutating
//! request names under the caller's `If-Match` has exactly two refusals, and which
//! modelled class each is answered with does not depend on which operation asked —
//! an ARN the store does not hold is HTTP 404 `ResourceNotFoundException` with
//! `Subscription not found: <arn>. Verify the ARN is correct and the subscription exists
//! in your account.`, and a tag that is not the record's current version is HTTP 409
//! `ConflictException` with `The ETag value '<tag>' in the If-Match header does not match
//! the current version of the subscription. Retrieve the latest version and retry.`
//!
//! The rows are the six mutating operations that resolve an ARN under `If-Match`, so the
//! single mapping is driven through each of them, on both of its arms, and past it: a
//! request holding the record's current tag is answered by the operation itself rather
//! than by either refusal.
//!
//! The HTTP harness is `subscription_wire_form`'s, so this file adds no second copy of it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::subscription_lifecycle::hosted_zone;
use super::subscription_wire_form::{call, create, create_body, router, Answer};

/// The canonical account id every emulated ARN carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// One operation that resolves a subscription ARN under `If-Match` before it writes.
struct MutatingOperation {
    name: &'static str,
    /// Body members beyond `arn` the model marks `@required`.
    extra: fn() -> Value,
    /// The `approvalMode` its subject has to be created with for the operation's own
    /// success path to apply.
    approval: &'static str,
    /// Whether a freshly created subject is in the state this operation's change requires:
    /// the one operation that acts on something a fresh subscription does not have (a
    /// pending change to cancel) is answered by its own state rule once the precondition
    /// has admitted it.
    admitted_by_a_fresh_subject: bool,
}

/// A resource of no plan family's required kind, so adding it to a CloudFront subject is a
/// change that family's composition allows, and removing it from a subject that does not
/// cover it is a request only that subject's own resource rule can refuse.
fn spare_resource() -> String {
    hosted_zone("Z9PRECONDITION9EXAMPLE")
}

/// Every operation whose mutating resolve of a subscription reaches that two-arm refusal.
const MUTATING_OPERATIONS: &[MutatingOperation] = &[
    MutatingOperation {
        name: "ApprovePaidSubscription",
        extra: || json!({}),
        approval: "MANUAL",
        admitted_by_a_fresh_subject: true,
    },
    MutatingOperation {
        name: "CancelSubscription",
        extra: || json!({}),
        approval: "IMMEDIATE",
        admitted_by_a_fresh_subject: true,
    },
    MutatingOperation {
        name: "UpdateSubscription",
        extra: || json!({"planTier": "PRO"}),
        approval: "IMMEDIATE",
        admitted_by_a_fresh_subject: true,
    },
    MutatingOperation {
        name: "AssociateResourcesToSubscription",
        extra: || json!({"resourceArns": [spare_resource()]}),
        approval: "IMMEDIATE",
        admitted_by_a_fresh_subject: true,
    },
    MutatingOperation {
        name: "CancelSubscriptionChange",
        extra: || json!({}),
        approval: "IMMEDIATE",
        admitted_by_a_fresh_subject: false,
    },
    MutatingOperation {
        name: "DisassociateResourcesFromSubscription",
        extra: || json!({"resourceArns": [spare_resource()]}),
        approval: "IMMEDIATE",
        // Taking a resource the subscription does not cover off it removes nothing, which
        // is a report of the record as it stands rather than a refusal.
        admitted_by_a_fresh_subject: true,
    },
];

/// The not-found sentence the mapping states for an ARN the store does not hold.
fn not_found_message(arn: &str) -> String {
    format!(
        "Subscription not found: {arn}. Verify the ARN is correct and the subscription \
         exists in your account."
    )
}

/// The sentence the mapping states for a tag that is not the record's current version.
fn stale_tag_message(tag: &str) -> String {
    format!(
        "The ETag value '{tag}' in the If-Match header does not match the current version \
         of the subscription. Retrieve the latest version and retry."
    )
}

/// Call `operation` against `arn` under `if_match`, with whatever else it requires.
async fn call_against(
    router: &MultiServiceRouter,
    operation: &MutatingOperation,
    arn: &str,
    if_match: &str,
) -> Answer {
    let mut body = (operation.extra)();
    body["arn"] = json!(arn);
    call(router, operation.name, body, Some(if_match)).await
}

/// Create one subject for `operation`, returning its ARN and its current entity tag.
async fn subject(router: &MultiServiceRouter, operation: &MutatingOperation) -> (String, String) {
    let created = create(
        router,
        create_body("CloudFront", "BUSINESS", 2, None, Some(operation.approval)),
    )
    .await;
    let etag = created.require_etag(operation.name);
    (created.string("arn"), etag)
}

/// Arm one, through every operation: a well-formed ARN the store does not hold is the
/// not-found class, whatever the entity tag the request carried.
#[tokio::test]
async fn an_absent_subscription_is_the_not_found_class_for_every_mutator() {
    // Well-formed subscription ARNs this service never minted, differing in the segments
    // one may vary in: the region, the resource separator and the id's charset.
    let absent = [
        (
            "the published region-less form",
            format!("arn:aws:pricingplanmanager::{ACCOUNT}:subscription:sub_absentmapping01"),
        ),
        (
            "a populated region segment",
            format!("arn:aws:pricingplanmanager:eu-west-1:{ACCOUNT}:subscription:sub_absent_map2"),
        ),
        (
            "the '/' separator",
            format!("arn:aws:pricingplanmanager::{ACCOUNT}:subscription/sub_absent-map3"),
        ),
    ];
    // Both the tag a live record would answer to and one it never would: the arm is
    // decided by the ARN alone.
    let tags = ["1", "stale-etag"];

    for operation in MUTATING_OPERATIONS {
        for (label, arn) in &absent {
            for tag in &tags {
                let router = router();
                let case = format!("{}/{label}/{tag:?}", operation.name);
                // A live subscription of its own, so the store is not empty and the ARN is
                // the only thing that cannot be resolved.
                let (other, _) = subject(&router, operation).await;
                assert_ne!(
                    other, *arn,
                    "case {case}: the absent ARN must differ from the stored one"
                );

                let refused = call_against(&router, operation, arn, tag).await;
                assert_eq!(
                    refused.status, 404,
                    "case {case}: an absent subscription must be refused 404, got {} {:?}",
                    refused.status, refused.body
                );
                assert_eq!(
                    refused.error_code.as_deref(),
                    Some("ResourceNotFoundException"),
                    "case {case}: unexpected error code for {:?}",
                    refused.body
                );
                assert_eq!(
                    refused.message(&case),
                    not_found_message(arn),
                    "case {case}: unexpected message for {:?}",
                    refused.body
                );
                assert_eq!(
                    refused.body.get("resourceId").and_then(Value::as_str),
                    Some(arn.as_str()),
                    "case {case}: resourceId must name the ARN, got {:?}",
                    refused.body
                );
            }
        }
    }
}

/// Arm two, through every operation: a tag that is not the record's current version is
/// the conflict class, echoing the rejected tag and naming the subscription.
#[tokio::test]
async fn a_tag_the_service_did_not_issue_is_the_conflict_class_for_every_mutator() {
    // Values this service never issued for a record whose tag is a small decimal revision.
    let long_tag = "f".repeat(64);
    let stale_tags = ["", "0", "9999", "not-a-revision", long_tag.as_str()];

    for operation in MUTATING_OPERATIONS {
        for stale in &stale_tags {
            let router = router();
            let case = format!("{}/{stale:?}", operation.name);
            let (arn, current) = subject(&router, operation).await;
            assert_ne!(
                current, *stale,
                "case {case}: the rejected tag must differ from the current one"
            );

            let refused = call_against(&router, operation, &arn, stale).await;
            assert_eq!(
                refused.status, 409,
                "case {case}: a tag that is not the current version must be refused 409, got \
                 {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code.as_deref(),
                Some("ConflictException"),
                "case {case}: unexpected error code for {:?}",
                refused.body
            );
            assert_eq!(
                refused.message(&case),
                stale_tag_message(stale),
                "case {case}: unexpected message for {:?}",
                refused.body
            );
            assert_eq!(
                refused.body.get("resourceId").and_then(Value::as_str),
                Some(arn.as_str()),
                "case {case}: resourceId must name the subscription, got {:?}",
                refused.body
            );
        }
    }
}

/// Past the mapping, through every operation: a request holding the record's current tag
/// is answered by the operation itself — a success where a fresh subject's state admits the
/// change, and that operation's own state refusal where it does not, never either of the
/// two precondition sentences.
#[tokio::test]
async fn the_current_tag_is_answered_by_the_operation_not_by_the_mapping() {
    for operation in MUTATING_OPERATIONS {
        let router = router();
        let case = operation.name;
        let (arn, current) = subject(&router, operation).await;

        let answer = call_against(&router, operation, &arn, &current).await;
        if operation.admitted_by_a_fresh_subject {
            assert_eq!(
                answer.status, 200,
                "case {case}: the current tag must be admitted, got {} {:?}",
                answer.status, answer.body
            );
        } else {
            assert_eq!(
                answer.status, 400,
                "case {case}: the operation's own state rule must answer, got {} {:?}",
                answer.status, answer.body
            );
            let message = answer.message(case);
            assert_ne!(
                message,
                not_found_message(&arn),
                "case {case}: a stored subscription must not be reported absent"
            );
            assert_ne!(
                message,
                stale_tag_message(&current),
                "case {case}: the record's current tag must not be reported stale"
            );
        }
    }
}
