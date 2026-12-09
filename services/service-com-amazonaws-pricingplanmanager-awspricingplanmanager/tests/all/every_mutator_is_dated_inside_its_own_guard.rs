// SPDX-License-Identifier: CC0-1.0

//! A write is dated inside its own guard over the resource SETS a mutator acts on.
//!
//! RULE: a handler dates the record it writes, and brings the store up to, an instant read
//! under the store guard that write lands in, so the record is weighed and stamped from the
//! state the write lands in and one call never advances the store to one instant while
//! stamping the record it writes with another.
//!
//! `a_write_is_dated_inside_its_own_guard` states that rule and drives the two writers that
//! give the guard up mid-call; `every_mutator_dates_its_write_inside_its_guard` carries it
//! onto each of the other mutators and owns the refusal half of it. This suite is the same
//! table over the dimension those two hold fixed: the resources a subscription COVERS when
//! the write lands — named exactly rather than generated, several kinds of them, one the
//! free tier does not carry, and a removal that names two of them in the reverse of their
//! stored order — and it asserts that the set the write leaves is the set a later read
//! reports, beside the instant that write was dated by.
//!
//! Observable without a wall-clock assertion: a writer cannot store anything until it holds
//! the store guard, so a caller that HOLDS that guard while the call runs — and lets the
//! clock move on before releasing it — fixes an instant that precedes every instant the
//! write may carry. A record dated before that instant was dated by a clock read the call
//! had already left behind.
//!
//! The rows differ along what the rule generalises over: which mutator runs, whether its
//! write replaces a stored value, attaches a pending change, drops one, moves the status or
//! starts a change to the resource set, the plan family, the plan tier, the approval mode —
//! so the status the write acts on — and the number, kinds and order of resources covered.

use std::sync::Arc;

use serde_json::{json, Value};

// The held-guard harness that fires one write while the store is somebody else's is the
// suite that states this rule, the resource-ARN forms the owning services mint and the
// `CreateSubscription` body naming them exactly are `subscription_lifecycle`'s, and the HTTP
// harness and the reader of a published instant are `subscription_wire_form`'s — the ONE
// harness of this crate's integration tests — so this suite adds no second copy of any of
// them.
use super::a_write_is_dated_inside_its_own_guard::write_while_the_store_is_held;
use super::subscription_lifecycle::{
    create_body_naming, distribution, hosted_zone, key_value_store, web_acl,
};
use super::subscription_wire_form::{call, create, date_time_millis, router_on};

/// The two plan families this service offers plans for.
const CLOUDFRONT: &str = "CloudFront";
const ROUTE_53: &str = "Route53";

/// The write a row fires while the store guard is held: one per operation of this service
/// that writes a subscription and is not already driven by the suite stating the rule.
enum Write {
    /// `UpdateSubscription` to a tier that ranks above the stored one: the write replaces
    /// the stored tier at once.
    UpgradeTo(&'static str),
    /// `UpdateSubscription` to a tier that ranks below the stored one: the write attaches a
    /// pending `DOWNGRADE`, whose own instants are derived from the one the call is dated by.
    DowngradeTo(&'static str),
    /// `CancelSubscription` on an active subscription: the write attaches a pending
    /// `CANCELLATION`.
    Cancel,
    /// `CancelSubscriptionChange`, on a subscription a downgrade to this tier was scheduled
    /// on first: the write drops that pending change.
    CancelTheDowngradeTo(&'static str),
    /// `ApprovePaidSubscription`, on a subscription held for approval: the write moves the
    /// status.
    Approve,
    /// `DisassociateResourcesFromSubscription`: the write takes these resources off the
    /// stored set and starts the change that applies it.
    Remove(Vec<String>),
}

impl Write {
    /// The operation the guarded call drives.
    fn operation(&self) -> &'static str {
        match self {
            Self::UpgradeTo(_) | Self::DowngradeTo(_) => "UpdateSubscription",
            Self::Cancel => "CancelSubscription",
            Self::CancelTheDowngradeTo(_) => "CancelSubscriptionChange",
            Self::Approve => "ApprovePaidSubscription",
            Self::Remove(_) => "DisassociateResourcesFromSubscription",
        }
    }

    /// The body the guarded call sends for the subscription `arn` names.
    fn body(&self, arn: &str) -> Value {
        match self {
            Self::UpgradeTo(tier) | Self::DowngradeTo(tier) => {
                json!({"arn": arn, "planTier": tier})
            }
            Self::Cancel | Self::CancelTheDowngradeTo(_) | Self::Approve => json!({"arn": arn}),
            Self::Remove(resources) => json!({"arn": arn, "resourceArns": resources}),
        }
    }

    /// The tier a downgrade is scheduled to, for the row whose guarded call drops that
    /// pending change rather than creating one.
    fn scheduled_beforehand(&self) -> Option<&'static str> {
        match self {
            Self::CancelTheDowngradeTo(tier) => Some(tier),
            _ => None,
        }
    }
}

/// One row: the subject the write is addressed at, and the write.
struct Row {
    case: &'static str,
    /// The plan family the subject is created in.
    family: &'static str,
    /// The tier the subject is created at, which is the one it still reports unless the
    /// write replaces it.
    tier: &'static str,
    /// The approval mode the subject is created under, and so the status the write acts on.
    approval: Option<&'static str>,
    /// The resources the subject covers when the guarded call runs.
    resources: Vec<String>,
    write: Write,
}

/// The rows: every mutator of a subscription this crate serves beyond the two the sibling
/// suite drives, over both plan families, across tiers, approval modes and resource sets.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an upgrade applied at once",
            family: CLOUDFRONT,
            tier: "PRO",
            approval: Some("IMMEDIATE"),
            resources: vec![distribution("E1INGUARD"), web_acl("acl-in-guard-1")],
            write: Write::UpgradeTo("PREMIUM"),
        },
        Row {
            // Four resources, one of them a store only a paid tier covers, so the tier the
            // downgrade moves to still covers the set.
            case: "a downgrade scheduled over four resources",
            family: CLOUDFRONT,
            tier: "PREMIUM",
            approval: Some("IMMEDIATE"),
            resources: vec![
                distribution("E2INGUARD"),
                web_acl("acl-in-guard-2"),
                hosted_zone("Z2INGUARD"),
                key_value_store("kvs-in-guard-2"),
            ],
            write: Write::DowngradeTo("PRO"),
        },
        Row {
            // No `approvalMode` at all, and the family whose plan documents no composition.
            case: "a cancellation scheduled on a free-tier subscription",
            family: ROUTE_53,
            tier: "FREE",
            approval: None,
            resources: vec![hosted_zone("Z3INGUARD")],
            write: Write::Cancel,
        },
        Row {
            case: "a cancellation scheduled on a paid subscription",
            family: CLOUDFRONT,
            tier: "BUSINESS",
            approval: Some("IMMEDIATE"),
            resources: vec![distribution("E4INGUARD"), web_acl("acl-in-guard-4")],
            write: Write::Cancel,
        },
        Row {
            case: "a pending downgrade dropped",
            family: CLOUDFRONT,
            tier: "PREMIUM",
            approval: Some("IMMEDIATE"),
            resources: vec![distribution("E5INGUARD"), web_acl("acl-in-guard-5")],
            write: Write::CancelTheDowngradeTo("FREE"),
        },
        Row {
            // Held for approval, so the write the row is about is the activation.
            case: "the approval of a subscription held for it",
            family: CLOUDFRONT,
            tier: "PRO",
            approval: Some("MANUAL"),
            resources: vec![
                distribution("E6INGUARD"),
                web_acl("acl-in-guard-6"),
                key_value_store("kvs-in-guard-6"),
            ],
            write: Write::Approve,
        },
        Row {
            case: "one resource taken off the covered set",
            family: CLOUDFRONT,
            tier: "PREMIUM",
            approval: Some("IMMEDIATE"),
            resources: vec![
                distribution("E7INGUARD"),
                web_acl("acl-in-guard-7"),
                hosted_zone("Z7INGUARD"),
            ],
            write: Write::Remove(vec![hosted_zone("Z7INGUARD")]),
        },
        Row {
            case: "two resources taken off at once, named in reverse order",
            family: ROUTE_53,
            tier: "FREE",
            approval: None,
            resources: vec![
                hosted_zone("Z8INGUARD"),
                hosted_zone("Z9INGUARD"),
                hosted_zone("Z10INGUARD"),
            ],
            write: Write::Remove(vec![hosted_zone("Z10INGUARD"), hosted_zone("Z8INGUARD")]),
        },
    ]
}

/// The resources the subject covers once the row's write has been applied, in stored order.
fn covered_after(row: &Row) -> Vec<String> {
    match &row.write {
        Write::Remove(removed) => row
            .resources
            .iter()
            .filter(|held| !removed.contains(held))
            .cloned()
            .collect(),
        _ => row.resources.clone(),
    }
}

/// The resources `body` reports as covered.
fn covered_in(case: &str, body: &Value) -> Vec<String> {
    body["resourceArns"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: resourceArns is a required list, got {body:?}"))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a resource ARN is a string, got {value}"))
                .to_string()
        })
        .collect()
}

/// What the row's write CHANGED, so the instant under test dates a write that really
/// happened rather than a call that left the record as it stood.
fn check_the_write_landed(row: &Row, body: &Value) {
    let case = row.case;
    match &row.write {
        Write::UpgradeTo(tier) => {
            assert_eq!(
                body["planTier"],
                json!(tier),
                "case {case:?}: expected the tier to be replaced with {tier}, got {body:?}"
            );
            assert!(
                body.get("scheduledChange").is_none_or(Value::is_null),
                "case {case:?}: expected no pending change, got {body:?}"
            );
        }
        Write::DowngradeTo(tier) => {
            assert_eq!(
                body["planTier"],
                json!(row.tier),
                "case {case:?}: expected the stored tier {} to stay in place, got {body:?}",
                row.tier
            );
            assert_eq!(
                body["scheduledChange"]["changeType"],
                json!("DOWNGRADE"),
                "case {case:?}: expected a pending DOWNGRADE, got {body:?}"
            );
            assert_eq!(
                body["scheduledChange"]["planTier"],
                json!(tier),
                "case {case:?}: expected the pending change to carry {tier}, got {body:?}"
            );
        }
        Write::Cancel => {
            assert_eq!(
                body["scheduledChange"]["changeType"],
                json!("CANCELLATION"),
                "case {case:?}: expected a pending CANCELLATION, got {body:?}"
            );
        }
        Write::CancelTheDowngradeTo(_) => {
            assert!(
                body.get("scheduledChange").is_none_or(Value::is_null),
                "case {case:?}: expected the pending change to be dropped, got {body:?}"
            );
            assert_eq!(
                body["planTier"],
                json!(row.tier),
                "case {case:?}: expected the subscription to keep the tier it had before the \
                 change was scheduled, got {body:?}"
            );
        }
        Write::Approve => {
            assert_eq!(
                body["status"],
                json!("ACTIVE"),
                "case {case:?}: expected the approval to activate the subscription, got {body:?}"
            );
        }
        Write::Remove(removed) => {
            assert_eq!(
                body["status"],
                json!("SYNC_IN_PROGRESS"),
                "case {case:?}: expected the removal to report the change being applied, got \
                 {body:?}"
            );
            let covered = covered_in(case, body);
            for resource in removed {
                assert!(
                    !covered.contains(resource),
                    "case {case:?}: expected {resource} to be off the covered set, got \
                     {covered:?}"
                );
            }
        }
    }
}

/// Whichever mutator runs, the record it leaves behind is dated at or after the last instant
/// observed while the store was still held — so by a clock read taken in the guard the write
/// landed in, not by one taken before the call started waiting for that guard.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_mutator_names_an_instant_from_the_guard_it_lands_in() {
    for row in rows() {
        let case = row.case;
        // An account of its own per row: a resource is covered by at most one subscription.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = Arc::new(router_on(Arc::clone(&engine)));

        // The subscription the write is addressed at, created the ordinary way: what this
        // row is about is the instant the WRITE below is dated by.
        let created = create(
            &router,
            create_body_naming(row.family, row.tier, &row.resources, row.approval),
        )
        .await;
        let arn = created.string("arn");
        let minted_at = date_time_millis(case, "createdAt", &created.body["createdAt"]);
        let mut if_match = created.require_etag(case);

        if let Some(tier) = row.write.scheduled_beforehand() {
            // The pending change the guarded call drops is scheduled the ordinary way too.
            let scheduled = call(
                &router,
                "UpdateSubscription",
                json!({"arn": arn.clone(), "planTier": tier}),
                Some(&if_match),
            )
            .await;
            assert_eq!(
                scheduled.status, 200,
                "case {case:?}: scheduling the change to drop must succeed, got {} {:?}",
                scheduled.status, scheduled.body
            );
            if_match = scheduled.require_etag(case);
        }

        let (answer, released_at) = write_while_the_store_is_held(
            &engine,
            &router,
            row.write.operation(),
            row.write.body(&arn),
            Some(if_match),
            case,
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: {} must succeed, got {} {:?}",
            row.write.operation(),
            answer.status,
            answer.body
        );

        let updated_at = date_time_millis(case, "updatedAt", &answer.body["updatedAt"]);
        assert!(
            updated_at >= released_at,
            "case {case:?}: expected the write to be dated at or after {released_at} ms — the \
             last instant observed while the store was still held — got updatedAt {updated_at} ms"
        );
        // A later write moves `updatedAt` only: `createdAt` keeps naming the instant the
        // mint was dated by, which is before this write's own guard.
        assert_eq!(
            date_time_millis(case, "createdAt", &answer.body["createdAt"]),
            minted_at,
            "case {case:?}: createdAt must keep naming the mint's instant {minted_at} ms"
        );
        assert!(
            minted_at < released_at,
            "case {case:?}: the mint ran before the store was held, so its instant \
             {minted_at} ms must precede {released_at} ms"
        );
        check_the_write_landed(&row, &answer.body);
        let expected_resources = covered_after(&row);
        assert_eq!(
            covered_in(case, &answer.body),
            expected_resources,
            "case {case:?}: expected the subscription to cover {expected_resources:?}"
        );

        // The ROUND TRIP: a read reports the instants and the set the write stored. A change
        // this writer started is applied when the clock reaches its completion, and that
        // transition is a write of its own, so the read's `updatedAt` is at or after the one
        // the write published rather than equal to it.
        let read = call(&router, "GetSubscription", json!({"arn": arn}), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetSubscription must answer the stored subscription, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            date_time_millis(case, "createdAt", &read.body["createdAt"]),
            minted_at,
            "case {case:?}: the stored createdAt must be the one the write published"
        );
        let read_updated = date_time_millis(case, "updatedAt", &read.body["updatedAt"]);
        assert!(
            read_updated >= updated_at,
            "case {case:?}: the stored updatedAt must be at or after the one the write \
             published ({updated_at} ms), got {read_updated} ms"
        );
        assert_eq!(
            covered_in(case, &read.body),
            expected_resources,
            "case {case:?}: expected the stored subscription to cover {expected_resources:?}"
        );
    }
}
