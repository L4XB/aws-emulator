// SPDX-License-Identifier: CC0-1.0

//! An `UpdateSubscription` that restates the plan the subscription is already on, and one
//! that resolves to another plan.
//!
//! RULE: `UpdateSubscription` replaces the plan tier and the usage level with the ones the
//! request states, so a request that resolves to the state the record already holds — the
//! same `planTier`, and the same `usageLevel` (or none, where the record holds none) —
//! modifies nothing and is NOT a write: `updatedAt` is "the date and time when the
//! subscription was last modified"
//! (`smithy_query(query="shape", shape="Subscription")`) and the published entity tag
//! counts the writes the record has taken, so neither moves, the status and the resource
//! set stay as they are, and the call is answered as a report of the record as it stands —
//! which is why an idempotent reconcile can repeat it under the one tag it holds. A request
//! that resolves to a DIFFERENT plan is a write like any other: it hands back the next
//! token and the tag the caller held before it is then outdated.
//!
//! This is the rule the sibling mutator of the same record applies to a removal that takes
//! nothing off the stored resource set (`disassociate_no_op_removal`); what this suite adds
//! is the other operation of this crate that can be handed a request resolving to no
//! change.
//!
//! The rows differ along what the rule generalises over: the plan family, the plan tier
//! (every published one), whether the record holds a usage level and which, how many
//! resources it covers across the modelled bound, and — for the writing half — which member
//! the request resolves differently and in which direction.
//!
//! The HTTP harness, the body builder and the token reader are the sibling suites' — the ONE
//! harness of this crate's integration tests — so this suite adds no second copy of any of
//! them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The read-back is the lifecycle suite's, so this suite adds no second copy of it.
use super::subscription_lifecycle::read_back;
use super::subscription_wire_form::{
    call, create, create_body, date_time_millis, revision_of, router, Answer,
};

/// A usage level none of the rows' subscriptions holds, so a request naming it within the
/// tier a record is already on resolves to a different plan and is a real write.
const UNHELD_USAGE_LEVEL: &str = "LEVEL_7";

/// `UpdateSubscription(arn, planTier[, usageLevel])` under `if_match`.
async fn update(
    router: &MultiServiceRouter,
    arn: &str,
    plan_tier: &str,
    usage_level: Option<&str>,
    if_match: &str,
) -> Answer {
    let mut body = json!({"arn": arn, "planTier": plan_tier});
    if let Some(level) = usage_level {
        body["usageLevel"] = json!(level);
    }
    call(router, "UpdateSubscription", body, Some(if_match)).await
}

/// One subscription whose plan an update then restates.
struct Restated {
    label: &'static str,
    family: &'static str,
    tier: &'static str,
    /// The usage level the subscription is created with, which the restating request states
    /// again — absent on both sides where the record holds none.
    usage_level: Option<&'static str>,
    /// How many resources the subscription covers, within the modelled `resourceArns`
    /// 1..10 bound.
    resources: usize,
}

/// Restating the tier and usage level the subscription already holds writes NOTHING: the
/// answer is the record as it stands, the entity tag the caller holds is still the record's,
/// and the identical call can be repeated under it — after which a request that really does
/// change the plan is still admitted by that same unmoved tag.
///
/// The rows cover every published tier "`FREE`, `PRO`, `BUSINESS`, or `PREMIUM`"
/// (`smithy_query(query="doc", shape="Subscription", member="planTier")`), both plan
/// families, a record holding no usage level and records holding different ones, and
/// resource sets from one resource up to the modelled maximum.
#[tokio::test]
async fn restating_the_stored_tier_and_usage_level_writes_nothing() {
    let rows = [
        Restated {
            label: "the free tier, no usage level on either side",
            family: "CloudFront",
            tier: "FREE",
            usage_level: None,
            resources: 2,
        },
        Restated {
            label: "the base usage level restated",
            family: "CloudFront",
            tier: "PRO",
            usage_level: Some("DEFAULT"),
            resources: 3,
        },
        Restated {
            label: "a usage level above the base, over the largest resource set",
            family: "CloudFront",
            tier: "BUSINESS",
            usage_level: Some("LEVEL_2"),
            resources: 10,
        },
        Restated {
            label: "the top tier of another family, over one resource",
            family: "Route53",
            tier: "PREMIUM",
            usage_level: Some("LEVEL_3"),
            resources: 1,
        },
        Restated {
            label: "another family with no usage level",
            family: "Route53",
            tier: "BUSINESS",
            usage_level: None,
            resources: 2,
        },
    ];

    for row in &rows {
        let label = row.label;
        // A store of its own per row, so rows are independent accounts of their own
        // subscriptions.
        let router = router();
        let created = create(
            &router,
            create_body(
                row.family,
                row.tier,
                row.resources,
                row.usage_level,
                Some("IMMEDIATE"),
            ),
        )
        .await;
        let arn = created.string("arn");
        let token = created.require_etag(label);
        let revision = revision_of(label, &token);

        // The control: a read reports the record and writes nothing, so what follows is
        // weighed against the record as the create left it.
        let (before, before_token) = read_back(&router, &arn, label).await;
        assert_eq!(
            before, created.body,
            "case {label:?}: a read must report the record as the create left it, got {before:?}"
        );
        assert_eq!(
            before_token, token,
            "case {label:?}: a read must report the token the create handed out"
        );

        // The rule: the same tier and the same usage level resolve to the state the record
        // stands in, so nothing is written.
        for attempt in ["the first restatement", "the same call again"] {
            let case = format!("{label}/{attempt}");
            let answered = update(&router, &arn, row.tier, row.usage_level, &token).await;
            assert_eq!(
                answered.status, 200,
                "case {case:?}: restating the stored plan must be answered 200, got {} {:?}",
                answered.status, answered.body
            );
            assert_eq!(
                answered.body, created.body,
                "case {case:?}: the answer must be the record as it stands, got {:?}",
                answered.body
            );
            assert_eq!(
                answered.require_etag(&case),
                token,
                "case {case:?}: a call that wrote nothing must answer the tag the caller held"
            );

            // The STORE agrees, down to the modification time: nothing was written.
            let (fetched, fetched_token) = read_back(&router, &arn, &case).await;
            assert_eq!(
                fetched, created.body,
                "case {case:?}: an update that changed nothing must leave the record alone, \
                 got {fetched:?}"
            );
            assert_eq!(
                date_time_millis(&case, "updatedAt", &fetched["updatedAt"]),
                date_time_millis(&case, "updatedAt", &created.body["updatedAt"]),
                "case {case:?}: updatedAt names the last modification, and there was none"
            );
            assert_eq!(
                fetched_token, token,
                "case {case:?}: the reader must still report the token the caller held"
            );
        }

        // ...and that unmoved tag still admits an update that really does change the plan,
        // which is what proves the restatements consumed no concurrency token.
        let changed = update(&router, &arn, row.tier, Some(UNHELD_USAGE_LEVEL), &token).await;
        assert_eq!(
            changed.status, 200,
            "case {label:?}: the unmoved tag must still admit a real change, got {} {:?}",
            changed.status, changed.body
        );
        assert_eq!(
            changed.opt_string("usageLevel").as_deref(),
            Some(UNHELD_USAGE_LEVEL),
            "case {label:?}: the usage level must be replaced, got {:?}",
            changed.body
        );
        let moved = changed.require_etag(label);
        assert_eq!(
            revision_of(label, &moved),
            revision + 1,
            "case {label:?}: that one write advances the revision by one, got {moved:?}"
        );

        // So the tag the restatements left in place is the one that write consumed, and it
        // is outdated only now.
        let stale = update(&router, &arn, row.tier, row.usage_level, &token).await;
        assert_eq!(
            stale.status, 409,
            "case {label:?}: the tag the write consumed must be refused 409, got {} {:?}",
            stale.status, stale.body
        );
        assert_eq!(
            stale.error_code.as_deref(),
            Some("ConflictException"),
            "case {label:?}: an outdated entity tag is a conflict with the record's current \
             version, got {:?}",
            stale.body
        );
    }
}

/// One subscription whose plan an update then resolves differently.
struct Changed {
    label: &'static str,
    tier: &'static str,
    usage_level: Option<&'static str>,
    /// The tier the update states.
    to_tier: &'static str,
    /// The usage level the update states, absent where it omits the member.
    to_usage_level: Option<&'static str>,
    /// The tier the subscription reports afterwards: the one asked for when the move is
    /// applied at once, the stored one while a downgrade is only scheduled.
    reported_tier: &'static str,
    /// The usage level it reports afterwards.
    reported_usage_level: Option<&'static str>,
    /// Whether the change is reported as pending rather than applied.
    scheduled: bool,
}

/// A request that resolves to a plan the record is NOT on is a write: the next token is
/// handed back, `updatedAt` is no earlier than it was, the content the request asked for is
/// what the record reports, and the tag the caller held before it is refused afterwards.
///
/// The rows differ along which member the request resolves differently — the usage level
/// added, replaced or reset by omitting it, the tier moved up, the tier moved down (where
/// the move is scheduled and the current tier stays put) — so the rule is asserted over the
/// class rather than over one member.
#[tokio::test]
async fn a_request_that_resolves_to_another_plan_is_one_write() {
    let rows = [
        Changed {
            label: "a usage level added within the tier",
            tier: "PRO",
            usage_level: None,
            to_tier: "PRO",
            to_usage_level: Some("DEFAULT"),
            reported_tier: "PRO",
            reported_usage_level: Some("DEFAULT"),
            scheduled: false,
        },
        Changed {
            label: "a usage level replaced within the tier",
            tier: "PRO",
            usage_level: Some("DEFAULT"),
            to_tier: "PRO",
            to_usage_level: Some("LEVEL_2"),
            reported_tier: "PRO",
            reported_usage_level: Some("LEVEL_2"),
            scheduled: false,
        },
        Changed {
            // "This operation replaces the plan tier value. If you omit the optional
            // usageLevel field, it is reset to the default."
            label: "the usage level reset by omitting the member",
            tier: "BUSINESS",
            usage_level: Some("LEVEL_2"),
            to_tier: "BUSINESS",
            to_usage_level: None,
            reported_tier: "BUSINESS",
            reported_usage_level: None,
            scheduled: false,
        },
        Changed {
            label: "an upgrade restating the usage level",
            tier: "FREE",
            usage_level: Some("DEFAULT"),
            to_tier: "BUSINESS",
            to_usage_level: Some("DEFAULT"),
            reported_tier: "BUSINESS",
            reported_usage_level: Some("DEFAULT"),
            scheduled: false,
        },
        Changed {
            label: "an upgrade with no usage level on either side",
            tier: "FREE",
            usage_level: None,
            to_tier: "PRO",
            to_usage_level: None,
            reported_tier: "PRO",
            reported_usage_level: None,
            scheduled: false,
        },
        Changed {
            // "Downgrades are scheduled and the current tier remains unchanged until the
            // end of the billing cycle (calendar month)."
            label: "a downgrade, which is scheduled rather than applied",
            tier: "PREMIUM",
            usage_level: None,
            to_tier: "FREE",
            to_usage_level: None,
            reported_tier: "PREMIUM",
            reported_usage_level: None,
            scheduled: true,
        },
    ];

    for row in &rows {
        let label = row.label;
        // A store of its own per row, as in the table above.
        let router = router();
        let created = create(
            &router,
            create_body("CloudFront", row.tier, 2, row.usage_level, Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");
        let token = created.require_etag(label);
        let revision = revision_of(label, &token);

        let answered = update(&router, &arn, row.to_tier, row.to_usage_level, &token).await;
        assert_eq!(
            answered.status, 200,
            "case {label:?}: the update must be served, got {} {:?}",
            answered.status, answered.body
        );
        let moved = answered.require_etag(label);
        assert_eq!(
            revision_of(label, &moved),
            revision + 1,
            "case {label:?}: a write advances the revision by one, got {moved:?}"
        );
        assert_eq!(
            date_time_millis(label, "createdAt", &answered.body["createdAt"]),
            date_time_millis(label, "createdAt", &created.body["createdAt"]),
            "case {label:?}: a write does not move the creation instant"
        );
        assert!(
            date_time_millis(label, "updatedAt", &answered.body["updatedAt"])
                >= date_time_millis(label, "updatedAt", &created.body["updatedAt"]),
            "case {label:?}: updatedAt names the instant of this write, got {:?}",
            answered.body["updatedAt"]
        );

        // The ROUND TRIP: what the write stored is what the reader reports.
        let (fetched, _) = read_back(&router, &arn, label).await;
        assert_eq!(
            fetched, answered.body,
            "case {label:?}: the update must report what it stored, got {fetched:?}"
        );
        assert_eq!(
            fetched["planTier"],
            json!(row.reported_tier),
            "case {label:?}: unexpected tier in {fetched:?}"
        );
        assert_eq!(
            fetched.get("usageLevel").and_then(Value::as_str),
            row.reported_usage_level,
            "case {label:?}: unexpected usage level in {fetched:?}"
        );
        assert_eq!(
            fetched
                .get("scheduledChange")
                .is_some_and(|change: &Value| !change.is_null()),
            row.scheduled,
            "case {label:?}: a move down the ladder is pending and every other is applied, \
             got {fetched:?}"
        );

        // The write consumed the caller's token, so the tag it held is outdated now.
        let stale = update(&router, &arn, row.to_tier, row.to_usage_level, &token).await;
        assert_eq!(
            stale.status, 409,
            "case {label:?}: the consumed tag must be refused 409, got {} {:?}",
            stale.status, stale.body
        );
    }
}
