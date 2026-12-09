// SPDX-License-Identifier: CC0-1.0

//! EVERY mutator of a stored subscription reads the clock inside the guard it works under.
//!
//! RULE: a call brings the store up to the clock, weighs the record and dates the write it
//! makes by ONE instant, and that instant is read inside the guard the write lands in — so
//! what the call weighs is the state the clock had already reached by the time the call held
//! the store, and what it stamps on the record is an instant that guard had not left behind.
//! Taking the store is what can suspend a call, so an instant read before it is held is
//! worth nothing: a change the clock made due while the call waited would be left
//! unmaterialised, and a record would be dated by an instant from before the guard.
//!
//! `a_write_is_dated_inside_its_own_guard` pins the rule for the two writers that give the
//! guard up mid-call. This suite pins it for every OTHER mutator of a subscription — the
//! cancel, the tier change in both directions, the approval, the resource removal and the
//! cancel of a pending change — and it pins the consequence that makes the rule more than
//! bookkeeping: a refusal weighed against a pending change is weighed against the change as
//! the CLOCK had already left it, not as the caller's own earlier clock read saw it.
//!
//! Observable without a wall-clock assertion: a mutator cannot reach the store until it
//! holds the guard, so a caller that holds that guard while the call runs — and lets the
//! clock move on, and writes the store, before releasing it — fixes both an instant every
//! legitimate write must be at or after and a state every weighing must be made against.
//!
//! The rows differ along what the rule generalises over: which mutator runs, which write it
//! makes (a change attached, a tier replaced, a status moved, a resource set shrunk, a
//! change dropped), the plan family, the plan tier, the approval mode and the number of
//! resources covered.

use std::sync::Arc;

use aws_smithy_types::DateTime;
use serde_json::{json, Value};

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::ops::cancel_subscription_change::CHANGE_PROCESSING_WINDOW_SECONDS;
use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::{
    format_date_time, now as state_now,
    ComAmazonawsPricingplanmanagerAwspricingplanmanagerState as ServiceState,
    ScheduledChangeRecord,
};

// The contention driver is `a_write_is_dated_inside_its_own_guard`'s, the HTTP harness and
// the body builder are `subscription_wire_form`'s, and the writers that place a pending
// change's instants are the lifecycle and confirmation suites' — the ONE harness of this
// crate's integration tests — so this suite adds no second copy of any of them.
use super::a_write_is_dated_inside_its_own_guard::{
    write_while_the_store_is_held, write_while_the_store_is_held_and_then,
};
use super::scheduled_change_confirmation::{hold_confirmation_off, pending_change};
use super::subscription_lifecycle::move_change_instants;
use super::subscription_wire_form::{
    call, create, create_body, date_time_millis, router_on, Answer,
};

/// How far past the end of a row an instant that row must not have reached is placed.
const WELL_PAST_THE_ROW_SECONDS: i64 = 365 * 24 * 60 * 60;

/// The change pending on `arn`, as stored, for a row that places its instants by hand.
///
/// A row writes an instant rather than waiting for it, so no row costs wall-clock time or
/// depends on how fast the host runs. What the service does with the instant stays the
/// service's: the confirmation itself is materialised by the handler.
fn change_pending_on<'store>(
    store: &'store mut ServiceState,
    arn: &str,
    case: &str,
) -> &'store mut ScheduledChangeRecord {
    store
        .subscriptions
        .get_mut(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the subscription is stored"))
        .scheduled_change
        .as_mut()
        .unwrap_or_else(|| panic!("case {case:?}: the pending change is stored"))
}

/// Which mutator of a stored subscription a row drives.
enum Mutator {
    /// `CancelSubscription` on a subscription in service: a pending cancellation is
    /// attached.
    Cancel,
    /// `UpdateSubscription` to a LOWER tier: the change is scheduled.
    Downgrade(&'static str),
    /// `UpdateSubscription` to a HIGHER tier: the change is applied at once.
    Upgrade(&'static str),
    /// `ApprovePaidSubscription` on a subscription held for approval.
    Approve,
    /// `DisassociateResourcesFromSubscription`, taking the last resource off the set.
    Disassociate,
    /// `CancelSubscriptionChange`, on a change scheduled to the named tier and placed well
    /// clear of the processing window so the cancel is admitted.
    CancelChange(&'static str),
}

/// One row: the mutator, the plan the subject is on and how it was created.
struct Row {
    case: &'static str,
    family: &'static str,
    tier: &'static str,
    resources: usize,
    approval: Option<&'static str>,
    mutator: Mutator,
}

/// The rows: every mutator of a subscription that takes the guard and writes under it,
/// across plan families, tiers, approval modes and resource counts.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a cancellation scheduled on an active CloudFront subscription",
            family: "CloudFront",
            tier: "PRO",
            resources: 2,
            approval: Some("IMMEDIATE"),
            mutator: Mutator::Cancel,
        },
        Row {
            case: "a downgrade scheduled on a premium CloudFront subscription",
            family: "CloudFront",
            tier: "PREMIUM",
            resources: 2,
            approval: Some("IMMEDIATE"),
            mutator: Mutator::Downgrade("FREE"),
        },
        Row {
            // No `approvalMode` at all: a free-tier subscription is in service at once.
            case: "an upgrade applied to a free Route53 subscription",
            family: "Route53",
            tier: "FREE",
            resources: 2,
            approval: None,
            mutator: Mutator::Upgrade("PRO"),
        },
        Row {
            case: "the approval of a paid CloudFront subscription",
            family: "CloudFront",
            tier: "BUSINESS",
            resources: 2,
            approval: Some("MANUAL"),
            mutator: Mutator::Approve,
        },
        Row {
            case: "a resource taken off a CloudFront subscription",
            family: "CloudFront",
            tier: "PREMIUM",
            resources: 3,
            approval: Some("IMMEDIATE"),
            mutator: Mutator::Disassociate,
        },
        Row {
            case: "a pending change dropped from a Route53 subscription",
            family: "Route53",
            tier: "BUSINESS",
            resources: 2,
            approval: Some("IMMEDIATE"),
            mutator: Mutator::CancelChange("PRO"),
        },
    ]
}

/// The `resourceArns` a published subscription reports.
fn covered(answer: &Answer, case: &str) -> Vec<String> {
    answer.body["resourceArns"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no resourceArns in {:?}", answer.body))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a resource ARN is a string"))
                .to_string()
        })
        .collect()
}

/// Whichever mutator runs, the record it leaves behind is dated at or after the last instant
/// observed while the store was still held by somebody else — so by a clock read taken in
/// the guard the write landed in, and not by one taken before the guard was asked for.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_mutator_dates_its_write_from_the_guard_it_writes_under() {
    for row in rows() {
        let case = row.case;
        // An account of its own per row: a resource is covered by at most one subscription.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = Arc::new(router_on(Arc::clone(&engine)));
        let created = create(
            &router,
            create_body(row.family, row.tier, row.resources, None, row.approval),
        )
        .await;
        let arn = created.string("arn");
        let held = covered(&created, case);
        let mut etag = created.require_etag(case);
        let created_at = date_time_millis(case, "createdAt", &created.body["createdAt"]);

        // The request the row's mutator makes, with the subject brought into the state that
        // mutator acts on.
        let (operation, request) = match &row.mutator {
            Mutator::Cancel => ("CancelSubscription", json!({"arn": arn.clone()})),
            Mutator::Downgrade(target) | Mutator::Upgrade(target) => (
                "UpdateSubscription",
                json!({"arn": arn.clone(), "planTier": target}),
            ),
            Mutator::Approve => ("ApprovePaidSubscription", json!({"arn": arn.clone()})),
            Mutator::Disassociate => (
                "DisassociateResourcesFromSubscription",
                json!({
                    "arn": arn.clone(),
                    "resourceArns": [held.last().expect("the subject covers a resource")],
                }),
            ),
            Mutator::CancelChange(target) => {
                let scheduled = call(
                    &router,
                    "UpdateSubscription",
                    json!({"arn": arn.clone(), "planTier": target}),
                    Some(&etag),
                )
                .await;
                assert_eq!(
                    scheduled.status, 200,
                    "case {case:?}: the downgrade to {target} must be scheduled, got {} {:?}",
                    scheduled.status, scheduled.body
                );
                // Well clear of the processing window, so the cancel under test is admitted.
                move_change_instants(
                    &engine,
                    &arn,
                    DateTime::from_secs(
                        state_now().secs() + 10 * CHANGE_PROCESSING_WINDOW_SECONDS,
                    ),
                    case,
                );
                etag = scheduled.require_etag(case);
                ("CancelSubscriptionChange", json!({"arn": arn.clone()}))
            }
        };

        let (answer, released_at) = write_while_the_store_is_held(
            &engine,
            &router,
            operation,
            request,
            Some(etag),
            case,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: {operation} must succeed, got {} {:?}",
            answer.status, answer.body
        );

        let updated_at = date_time_millis(case, "updatedAt", &answer.body["updatedAt"]);
        assert!(
            updated_at >= released_at,
            "case {case:?}: expected {operation} to be dated at or after {released_at} ms — \
             the last instant observed while the store was still held — got updatedAt \
             {updated_at} ms"
        );
        assert_eq!(
            date_time_millis(case, "createdAt", &answer.body["createdAt"]),
            created_at,
            "case {case:?}: a later write moves updatedAt only, so createdAt must keep \
             naming the mint's instant {created_at} ms"
        );
        assert!(
            created_at < released_at,
            "case {case:?}: the mint ran before the store was held, so its instant \
             {created_at} ms must precede {released_at} ms"
        );

        // The write the mutator was asked for actually happened: the instant above dates a
        // change to the record, not an untouched one.
        match &row.mutator {
            Mutator::Cancel => {
                let change = pending_change(&answer.body).unwrap_or_else(|| {
                    panic!("case {case:?}: no scheduledChange in {:?}", answer.body)
                });
                assert_eq!(
                    change["changeType"],
                    json!("CANCELLATION"),
                    "case {case:?}: the cancel attaches a pending cancellation, got {change:?}"
                );
            }
            Mutator::Downgrade(target) => {
                let change = pending_change(&answer.body).unwrap_or_else(|| {
                    panic!("case {case:?}: no scheduledChange in {:?}", answer.body)
                });
                assert_eq!(
                    (&change["changeType"], &change["planTier"]),
                    (&json!("DOWNGRADE"), &json!(target)),
                    "case {case:?}: the update schedules the downgrade, got {change:?}"
                );
            }
            Mutator::Upgrade(target) => assert_eq!(
                answer.body["planTier"],
                json!(target),
                "case {case:?}: an upgrade takes effect at once, got {:?}",
                answer.body
            ),
            Mutator::Approve => assert_eq!(
                answer.body["status"],
                json!("ACTIVE"),
                "case {case:?}: the approval activates the subscription, got {:?}",
                answer.body
            ),
            Mutator::Disassociate => {
                let left = covered(&answer, case);
                let expected = held[..held.len() - 1].to_vec();
                assert_eq!(
                    left, expected,
                    "case {case:?}: the named resource must be off the set, got {left:?}"
                );
            }
            Mutator::CancelChange(_) => assert!(
                pending_change(&answer.body).is_none(),
                "case {case:?}: the cancelled change must be gone, got {:?}",
                answer.body
            ),
        }

        // A change still pending at the end of the row is held undated and unapplied, so the
        // read below reports the record this write left rather than one the clock has moved
        // on since.
        if pending_change(&answer.body).is_some() {
            hold_confirmation_off(&engine, &arn, case);
        }

        // The ROUND TRIP: a read reports the instants the write stored. A change this write
        // started is applied when the clock reaches its completion, and that transition is a
        // write of its own, so the read's `updatedAt` is at or after the one the write
        // published rather than equal to it.
        let read = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetSubscription must answer the stored subscription, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            date_time_millis(case, "createdAt", &read.body["createdAt"]),
            created_at,
            "case {case:?}: the stored createdAt must be the one the mint published"
        );
        let read_updated = date_time_millis(case, "updatedAt", &read.body["updatedAt"]);
        assert!(
            read_updated >= updated_at,
            "case {case:?}: the stored updatedAt must be at or after the one the write \
             published ({updated_at} ms), got {read_updated} ms"
        );
    }
}

/// One row of the refusal test: the change pending on the subject, and how it got there.
struct WindowRow {
    case: &'static str,
    family: &'static str,
    tier: &'static str,
    resources: usize,
    /// The lower tier a scheduled DOWNGRADE moves to, or `None` for a pending CANCELLATION.
    downgrade_to: Option<&'static str>,
}

/// The rows: both modelled change types, both operations that attach one, over both plan
/// families, several tiers and several resource counts.
const WINDOW_ROWS: &[WindowRow] = &[
    WindowRow {
        case: "a cancellation confirmed while the cancel waited for the store",
        family: "CloudFront",
        tier: "PRO",
        resources: 2,
        downgrade_to: None,
    },
    WindowRow {
        case: "a Route53 cancellation confirmed while the cancel waited",
        family: "Route53",
        tier: "FREE",
        resources: 1,
        downgrade_to: None,
    },
    WindowRow {
        case: "a downgrade confirmed while the cancel waited for the store",
        family: "CloudFront",
        tier: "PREMIUM",
        resources: 3,
        downgrade_to: Some("FREE"),
    },
    WindowRow {
        case: "a Route53 downgrade confirmed while the cancel waited",
        family: "Route53",
        tier: "BUSINESS",
        resources: 2,
        downgrade_to: Some("PRO"),
    },
];

/// A refusal is weighed against the store as the CLOCK had already left it by the time the
/// call held the guard.
///
/// The documented refusal — "You cannot cancel a scheduled change close to its effective
/// date. If the change is within the processing window, this operation returns an error" —
/// is weighed against a change's effective date, and a change carries one once the billing
/// system has confirmed it. So a confirmation the clock owed while the call waited for the
/// store is materialised before the record is weighed, and the cancel of a change the
/// service had already dated inside the processing window is refused, not performed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refusal_is_weighed_against_the_store_the_guard_hands_over() {
    for row in WINDOW_ROWS {
        let case = row.case;
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = Arc::new(router_on(Arc::clone(&engine)));
        let created = create(
            &router,
            create_body(row.family, row.tier, row.resources, None, Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");

        // The change the cancel is addressed at, attached the ordinary way and so UNDATED:
        // its confirmation is still owed.
        let (operation, body) = match row.downgrade_to {
            Some(target) => (
                "UpdateSubscription",
                json!({"arn": arn.clone(), "planTier": target}),
            ),
            None => ("CancelSubscription", json!({"arn": arn.clone()})),
        };
        let scheduled = call(&router, operation, body, Some(&created.require_etag(case))).await;
        assert_eq!(
            scheduled.status, 200,
            "case {case:?}: {operation} must schedule the change, got {} {:?}",
            scheduled.status, scheduled.body
        );
        let etag = scheduled.require_etag(case);
        assert!(
            pending_change(&scheduled.body)
                .and_then(|change| change.get("effectiveDate"))
                .is_none_or(Value::is_null),
            "case {case:?}: the change is attached undated, got {:?}",
            scheduled.body
        );

        // The change takes effect INSIDE the processing window once it is dated, and this
        // row's clock never reaches the instant the store would apply it at.
        let effective =
            DateTime::from_secs(state_now().secs() + CHANGE_PROCESSING_WINDOW_SECONDS / 2);
        let unreachable = DateTime::from_secs(state_now().secs() + WELL_PAST_THE_ROW_SECONDS);
        let state = engine.state::<ServiceState>();
        {
            let mut store = state.lock();
            let change = change_pending_on(&mut store, &arn, case);
            change.confirmed = false;
            change.confirm_at = unreachable;
            change.takes_effect_at = effective;
            change.due_at = unreachable;
        }
        let effective_on_the_wire = format_date_time(effective)
            .unwrap_or_else(|| panic!("case {case:?}: the effective instant renders on the wire"));

        // The confirmation falls due while the cancel is already under way and waiting for
        // the store: it is written under the guard the call has not had yet, at an instant
        // the call cannot have read before it asked for that guard.
        let (refused, _) = write_while_the_store_is_held_and_then(
            &engine,
            &router,
            "CancelSubscriptionChange",
            json!({"arn": arn.clone()}),
            Some(etag.clone()),
            case,
            |store| change_pending_on(store, &arn, case).confirm_at = state_now(),
        )
        .await;

        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: a change already dated inside the processing window can no \
             longer be cancelled, got {} {:?}",
            refused.status,
            refused.body
        );
        let message = refused.message(case);
        assert!(
            message.contains(effective_on_the_wire.as_str()),
            "case {case:?}: expected the refusal to name the effective instant \
             {effective_on_the_wire}, got {message:?}"
        );
        assert_eq!(
            refused.opt_string("resourceId").as_deref(),
            Some(arn.as_str()),
            "case {case:?}: the refusal must name the subscription, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.etag, None,
            "case {case:?}: a refused cancel publishes no token, got {:?}",
            refused.etag
        );

        // INERT, and the change is still there: the refusal dropped nothing, and what it
        // was weighed against is what a read now reports — the change, dated by the
        // confirmation the clock owed.
        let read = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        let change = pending_change(&read.body).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the refused cancel must leave the change pending, got {:?}",
                read.body
            )
        });
        assert_eq!(
            change["effectiveDate"],
            json!(effective_on_the_wire),
            "case {case:?}: the change the refusal weighed is dated {effective_on_the_wire}, \
             got {change:?}"
        );
        assert_eq!(
            read.string("planTier"),
            row.tier,
            "case {case:?}: a refused cancel leaves the subscription on its tier, got {:?}",
            read.body
        );
        assert_eq!(
            read.require_etag(case),
            etag,
            "case {case:?}: a refused cancel must not move the ETag"
        );
    }
}
