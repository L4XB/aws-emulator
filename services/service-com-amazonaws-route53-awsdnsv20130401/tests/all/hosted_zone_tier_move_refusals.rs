// SPDX-License-Identifier: CC0-1.0

//! RULE: `UpdateHostedZoneTier` MOVES a hosted zone from one tier to another, so a request
//! naming the tier the zone already holds asks for no move at all and is refused
//! (`InvalidInput`, HTTP 400), naming the zone and the tier it is on — which is what lets a
//! caller tell "moved" from "already there" rather than reading one 200 for both.
//!
//! The refusal is answered for a `DryRun` too: "Specifies whether to validate the request
//! without changing the tier. Route 53 returns the same errors as for a real request, but
//! doesn't change the hosted zone" (`UpdateHostedZoneTier$DryRun`).
//!
//! The rows span what the rule generalises over: both tiers of `HostedZoneTier`
//! (`smithy_query(query="shape",shape="HostedZoneTier")`: `STANDARD`, `ADVANCED`), the tier
//! the zone reached by being created in it and the tier it reached by being moved there, and
//! the request with and without `DryRun` — plus the control, the move to the OTHER tier,
//! which is served.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53
//! client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::tier_features::already_on_tier_message;
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    HOSTED_ZONE_TIER_ADVANCED, HOSTED_ZONE_TIER_STANDARD,
};

use crate::hosted_zone_change_history::update_tier;
use crate::hosted_zone_records::{call, create_zone_ok, router};

/// The one input error this service's model declares for an input it cannot use.
const INVALID_INPUT: &str = "InvalidInput";

/// The tier the zone `zone` reports, read back through `GetHostedZone`.
async fn reported_tier(router: &MultiServiceRouter, zone: &str) -> String {
    let read = call(router, "GET", &format!("/2013-04-01/hostedzone/{zone}"), "").await;
    read.first("Config/HostedZoneTier")
        .unwrap_or_else(|| panic!("the zone must report a tier; body {}", read.body))
        .to_string()
}

#[tokio::test]
async fn a_move_to_the_tier_the_zone_already_holds_is_refused() {
    let router = router();

    // (case, the zone's tier, whether it got there by a move)
    let rows: &[(&str, &str, bool)] = &[
        ("the tier a zone is created in", HOSTED_ZONE_TIER_STANDARD, false),
        ("the tier a zone was moved to", HOSTED_ZONE_TIER_ADVANCED, true),
    ];

    for (case, tier, moved_there) in rows {
        let zone = create_zone_ok(
            &router,
            &format!("tier-{}.example.com", tier.to_lowercase()),
            &format!("tier-refusal-{tier}"),
        )
        .await;
        if *moved_there {
            let moved = update_tier(&router, &zone, tier, false).await;
            assert_eq!(
                moved.status, 200,
                "case {case:?}: the move to {tier} must be served, got {} with body {}",
                moved.status, moved.body
            );
        }
        assert_eq!(
            reported_tier(&router, &zone).await,
            *tier,
            "case {case:?}: the zone must be on the tier this row is about"
        );

        // Both spellings of the request: the real one and the dry run, which "returns the
        // same errors as for a real request".
        for dry_run in [false, true] {
            let refused = update_tier(&router, &zone, tier, dry_run).await;
            assert_eq!(
                (refused.status, refused.error_code()),
                (400, INVALID_INPUT),
                "case {case:?} (dry_run={dry_run}): expected 400 {INVALID_INPUT}, got {} with \
                 body {}",
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.first("Error/Message").unwrap_or_default(),
                already_on_tier_message(&zone, tier),
                "case {case:?} (dry_run={dry_run}): expected the refusal naming the zone and \
                 the tier it is on; body {}",
                refused.body
            );
        }

        // The refusals changed nothing: the zone is still on the tier it was on, and the
        // move to the OTHER tier is still served.
        assert_eq!(
            reported_tier(&router, &zone).await,
            *tier,
            "case {case:?}: a refused move must leave the zone on its tier"
        );
        let other = if *tier == HOSTED_ZONE_TIER_STANDARD {
            HOSTED_ZONE_TIER_ADVANCED
        } else {
            HOSTED_ZONE_TIER_STANDARD
        };
        let served = update_tier(&router, &zone, other, false).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the move to {other} must be served, got {} with body {}",
            served.status, served.body
        );
        assert_eq!(
            reported_tier(&router, &zone).await,
            other,
            "case {case:?}: the served move must leave the zone on {other}"
        );
    }
}
