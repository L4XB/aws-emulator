// SPDX-License-Identifier: CC0-1.0

//! Every operation that changes a subscription asks ONE status-admission gate, so each of
//! them refuses a record whose status admits no change of its kind by that single rule.
//!
//! RULE: a request that changes a stored subscription is weighed against the record's own
//! STATUS before anything is written, and the statuses it is admitted in are the ones the
//! model documents a branch for that kind of change — "For active subscriptions, the
//! cancellation is scheduled …  For subscriptions in `PENDING_APPROVAL` status, the
//! subscription is deleted immediately" (`smithy_query(query="doc",
//! shape="CancelSubscription")`), "Approves a subscription that is in `PENDING_APPROVAL`
//! status" (`smithy_query(query="doc", shape="ApprovePaidSubscription")`), "Upgrades take
//! effect immediately. Downgrades are scheduled …" (`smithy_query(query="doc",
//! shape="UpdateSubscription")`), "The subscription returns to its state before the change
//! was scheduled" (`smithy_query(query="doc", shape="CancelSubscriptionChange")`) and "The
//! subscription must be in an active state that is not pending other changes"
//! (`smithy_query(query="doc", shape="AssociateResourcesToSubscription")`) — so a record in
//! any other status answers the modelled business-rule refusal (`ValidationException`, HTTP
//! 400) naming the status it stands in and the statuses the change asked for is admitted in,
//! and writes nothing.
//!
//! The sibling suites pin that answer per operation. This one pins that there is a SINGLE
//! gate behind them, asked by each operation about its OWN kind of change and the record's
//! OWN status: it drives the rule through one operation of every kind that asks it — the
//! approval, the plan-tier change, the cancellation, the drop of a pending change and both
//! directions of a resource change — so none of them can come to weigh one kind of change
//! and be handed the refusal of another, or weigh one status and quote a different one.
//!
//! The rows differ along what the rule generalises over: which operation asks, which status
//! the record stands in (the active status, the status a subscription held for approval
//! stands in, and the error status), how many statuses the change asked for is admitted in
//! (one or two, so the sentence is pinned on both forms of its list), the plan family, the
//! tier and how many resources the subscription covers. Each row also pins that the refusal
//! is inert, and that the identical request is admitted once the record stands in a status
//! that admits its change — so nothing but the status accounted for the refusal.
//!
//! Nothing here waits on wall-clock time: no status a row writes is one a record carries a
//! clock-owed instant in, and the one row that needs a pending change holds that change's
//! confirmation off, so what every asserted call finds is the same however long the host
//! takes between two of them.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::{
    ComAmazonawsPricingplanmanagerAwspricingplanmanagerState as ServiceState, Status,
};

// The HTTP harness and the `CreateSubscription` body builder are `subscription_wire_form`'s
// — the ONE harness of this crate's integration tests — holding a pending change's
// confirmation off belongs to the suite that owns that rule, and the resource ARN forms are
// the lifecycle suite's. This suite adds no second copy of any of them.
use super::scheduled_change_confirmation::hold_confirmation_off;
use super::subscription_lifecycle::hosted_zone;
use super::subscription_wire_form::{call, create, create_body, router_on, Answer};

/// The status in which "the subscription is active and resources are covered by flat-rate
/// pricing" (`smithy_query(query="doc", shape="Status")`).
const ACTIVE: &str = "ACTIVE";

/// The status a paid subscription created with the manual approval mode stands in.
const PENDING_APPROVAL: &str = "PENDING_APPROVAL";

/// The tier an `UpdateSubscription` row moves its subscription to, a move down the published
/// ladder — "`FREE`, `PRO`, `BUSINESS`, or `PREMIUM`"
/// (`smithy_query(query="doc", shape="Subscription", member="planTier")`).
const UPDATE_TARGET_TIER: &str = "PRO";

/// One operation that changes a subscription — one from each kind that asks the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutator {
    /// `ApprovePaidSubscription`, putting a subscription held for approval into service.
    Approve,
    /// `UpdateSubscription`, moving the subscription to another tier of its plan.
    ChangeTier,
    /// `CancelSubscription`, ending the subscription.
    Cancel,
    /// `CancelSubscriptionChange`, dropping the change the subscription has pending.
    DropPendingChange,
    /// `AssociateResourcesToSubscription`, growing the covered set.
    AddResource,
    /// `DisassociateResourcesFromSubscription`, shrinking it.
    RemoveResource,
}

impl Mutator {
    /// The operation's name on the wire.
    fn operation(self) -> &'static str {
        match self {
            Self::Approve => "ApprovePaidSubscription",
            Self::ChangeTier => "UpdateSubscription",
            Self::Cancel => "CancelSubscription",
            Self::DropPendingChange => "CancelSubscriptionChange",
            Self::AddResource => "AssociateResourcesToSubscription",
            Self::RemoveResource => "DisassociateResourcesFromSubscription",
        }
    }

    /// How the refusal names what this operation asked for, as the clause after "Cannot".
    fn asked_for(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::ChangeTier => "change the plan tier of",
            Self::Cancel => "cancel",
            Self::DropPendingChange => "cancel the pending change on",
            Self::AddResource | Self::RemoveResource => "change the resources of",
        }
    }

    /// How the refusal names what the admitting statuses allow, before "only while it is".
    fn allowed(self) -> &'static str {
        match self {
            Self::Approve => "it can be approved",
            Self::ChangeTier => "its plan tier can be changed",
            Self::Cancel => "it can be cancelled",
            Self::DropPendingChange => "its pending change can be cancelled",
            Self::AddResource | Self::RemoveResource => "its resources can be changed",
        }
    }

    /// The statuses this operation's change is admitted in, as the refusal lists them: the
    /// ones the model documents a branch of this operation for.
    fn admitting(self) -> String {
        match self {
            Self::Approve => PENDING_APPROVAL.to_string(),
            Self::ChangeTier | Self::AddResource | Self::RemoveResource => ACTIVE.to_string(),
            Self::Cancel | Self::DropPendingChange => {
                format!("{ACTIVE} or {PENDING_APPROVAL}")
            }
        }
    }

    /// The status this operation is admitted in, which the row's positive control stands its
    /// subject in.
    fn admitted_status(self) -> Status {
        match self {
            Self::Approve => Status::PendingApproval,
            _ => Status::Active,
        }
    }

    /// The refusal this operation answers a subscription standing in `status` with.
    fn expected_refusal(self, arn: &str, status: &str) -> String {
        format!(
            "Cannot {} subscription {arn}: the subscription is {status}; {} only while it is \
             {}.",
            self.asked_for(),
            self.allowed(),
            self.admitting(),
        )
    }

    /// Whether this operation is asked of a subscription that already carries a pending
    /// change: the drop is the one that acts on the change itself, so its subject must be
    /// carrying one for the status to be what the call is weighed against at all.
    fn needs_a_pending_change(self) -> bool {
        self == Self::DropPendingChange
    }

    /// The request this operation is asked with, admitted by every rule of the operation
    /// apart from the record's status. `held` is what the subscription covers and `joining` a
    /// resource no subscription covers.
    fn request(self, arn: &str, held: &[String], joining: &str) -> Value {
        match self {
            Self::Approve | Self::Cancel | Self::DropPendingChange => json!({ "arn": arn }),
            Self::ChangeTier => json!({"arn": arn, "planTier": UPDATE_TARGET_TIER}),
            Self::AddResource => json!({"arn": arn, "resourceArns": [joining]}),
            Self::RemoveResource => {
                let leaving = held
                    .last()
                    .unwrap_or_else(|| panic!("{arn}: the subscription covers a resource"));
                json!({"arn": arn, "resourceArns": [leaving]})
            }
        }
    }
}

/// One operation asked of one subscription standing in a status that admits no change of its
/// kind.
struct Case {
    mutator: Mutator,
    family: &'static str,
    tier: &'static str,
    resources: usize,
    /// The status the record stands in when the asserted call is made.
    standing: Status,
}

/// The rows: one operation of every kind that asks the gate, across the statuses a record
/// stands in while it admits no change of that kind, both plan families, tiers on the
/// published ladder and resource counts within the modelled bound. Every row held for
/// approval buys a PAID tier, because "Free-tier subscriptions are always activated
/// immediately regardless of approval mode".
const CASES: &[Case] = &[
    Case {
        mutator: Mutator::Approve,
        family: "CloudFront",
        tier: "PRO",
        resources: 2,
        standing: Status::Active,
    },
    Case {
        mutator: Mutator::ChangeTier,
        family: "Route53",
        tier: "BUSINESS",
        resources: 1,
        standing: Status::PendingApproval,
    },
    Case {
        mutator: Mutator::Cancel,
        family: "Route53",
        tier: "FREE",
        resources: 2,
        standing: Status::Failed,
    },
    Case {
        mutator: Mutator::DropPendingChange,
        family: "CloudFront",
        tier: "PREMIUM",
        resources: 3,
        standing: Status::Failed,
    },
    Case {
        mutator: Mutator::AddResource,
        family: "CloudFront",
        tier: "BUSINESS",
        resources: 2,
        standing: Status::PendingApproval,
    },
    Case {
        mutator: Mutator::RemoveResource,
        family: "Route53",
        tier: "PREMIUM",
        resources: 3,
        standing: Status::Failed,
    },
];

/// Stand the stored subscription `arn` in `status`.
///
/// No caller path leaves a record in every status a row is about, so the row's status is
/// WRITTEN into the store the handlers read — as the sibling suites write a pending change's
/// own instants — rather than manoeuvred for. Only a status a record carries no clock-owed
/// instant in is written here, so the status a row places its subject in is the one every
/// call of that row finds, however long the host takes between two of them.
fn stand_in(engine: &Arc<engine::InMemoryEngine>, arn: &str, status: Status, case: &str) {
    assert_ne!(
        status,
        Status::SyncInProgress,
        "case {case}: a record applying a change carries the instant that application is owed \
         at, which this suite writes no status for"
    );
    let state = engine.state::<ServiceState>();
    let mut store = state.lock();
    let record = store
        .subscriptions
        .get_mut(arn)
        .unwrap_or_else(|| panic!("case {case}: the subscription is stored"));
    record.status = status;
}

/// `GetSubscription` for `arn`, asserting only that it answered.
async fn read(router: &MultiServiceRouter, arn: &str, case: &str) -> Answer {
    let fetched = call(router, "GetSubscription", json!({"arn": arn}), None).await;
    assert_eq!(
        fetched.status, 200,
        "case {case}: the subscription must stay readable, got {} {:?}",
        fetched.status, fetched.body
    );
    fetched
}

/// The resources `published` names, in the order it names them.
fn named_resources(published: &Value, case: &str) -> Vec<String> {
    published["resourceArns"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: the subscription names its resources"))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: {value:?} is a resource ARN"))
                .to_string()
        })
        .collect()
}

/// Every operation that changes a subscription refuses a record whose status admits no change
/// of its kind with the refusal worded for THAT kind of change and THAT status, writes
/// nothing, and admits the identical request once the record stands in a status that admits
/// it.
#[tokio::test]
async fn every_mutator_asks_one_status_admission_gate() {
    for case in CASES {
        let operation = case.mutator.operation();
        let standing = case.standing.wire();
        let label = format!("{operation} on a {standing} {}/{}", case.family, case.tier);
        let case_label = label.as_str();
        // A router of its own per row: a resource is covered by at most one subscription, so
        // two rows over the same resources would be one account rather than two.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(Arc::clone(&engine));

        // A row whose subject is held for approval is created in the manual approval mode;
        // every other row's subject is created active, and stood in the status the row is
        // about from there.
        let approval_mode = if case.standing == Status::PendingApproval {
            "MANUAL"
        } else {
            "IMMEDIATE"
        };
        let created = create(
            &router,
            create_body(
                case.family,
                case.tier,
                case.resources,
                None,
                Some(approval_mode),
            ),
        )
        .await;
        let arn = created.string("arn");

        // The change the drop acts on, attached the way a caller attaches one — and held
        // exactly as it was attached for the length of the row, so neither the clock
        // confirming it nor the change falling due can account for what the asserted calls
        // find.
        if case.mutator.needs_a_pending_change() {
            let scheduled = call(
                &router,
                "CancelSubscription",
                json!({"arn": arn.clone()}),
                Some(&created.require_etag(case_label)),
            )
            .await;
            assert_eq!(
                scheduled.status, 200,
                "case {case_label}: the pending change must be attachable, got {} {:?}",
                scheduled.status, scheduled.body
            );
            hold_confirmation_off(&engine, &arn, case_label);
        }

        if case.standing != Status::PendingApproval {
            stand_in(&engine, &arn, case.standing, case_label);
        }

        let before = read(&router, &arn, case_label).await;
        assert_eq!(
            before.string("status"),
            standing,
            "case {case_label}: the subject must stand in the status the row is about, got {:?}",
            before.body
        );
        assert_eq!(
            before.body.get("scheduledChange").is_some(),
            case.mutator.needs_a_pending_change(),
            "case {case_label}: the subject must carry a pending change exactly when the row's \
             operation acts on one, got {:?}",
            before.body
        );
        let before_etag = before.require_etag(case_label);

        // A Route 53 hosted zone is required by no plan family's composition and is covered by
        // no subscription of this row's own router, so it is a resource an addition could name
        // were the record's status not what refuses it.
        let joining = hosted_zone("ZJOINING");
        let held = named_resources(&before.body, case_label);
        let request = case.mutator.request(&arn, &held, &joining);

        // THE ASSERTED CALL.
        let refused = call(&router, operation, request.clone(), Some(&before_etag)).await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {case_label}: expected 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        let expected = case.mutator.expected_refusal(&arn, standing);
        let message = refused.message(case_label);
        assert_eq!(
            message, expected,
            "case {case_label}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            refused.opt_string("resourceId").as_deref(),
            Some(arn.as_str()),
            "case {case_label}: the refusal is about the subscription's own state, so it \
             identifies the subscription, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.etag, None,
            "case {case_label}: a refused change publishes no token, got {:?}",
            refused.etag
        );

        // INERT: the refusal wrote nothing — not the record, and not even a new token.
        let after = read(&router, &arn, case_label).await;
        assert_eq!(
            after.body, before.body,
            "case {case_label}: a refused change must leave the record alone, got {:?}",
            after.body
        );
        assert_eq!(
            after.require_etag(case_label),
            before_etag,
            "case {case_label}: a refused change must not mint a new token"
        );

        // The positive control: the identical request, under the same token, once the record
        // stands in a status that admits its change — so nothing but the status accounted for
        // the refusal.
        stand_in(&engine, &arn, case.mutator.admitted_status(), case_label);
        let admitted = call(&router, operation, request, Some(&before_etag)).await;
        assert_eq!(
            admitted.status, 200,
            "case {case_label}: the identical request must be admitted once the record admits \
             its change, got {} {:?}",
            admitted.status,
            admitted.body
        );
        assert_eq!(
            admitted.string("arn"),
            arn,
            "case {case_label}: the admitted call answers for the subscription it named, got \
             {:?}",
            admitted.body
        );
    }
}
