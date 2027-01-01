// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: a hosted zone's TIER is state the create names and the
//! zone holds, and every feature whose availability the tier decides follows from it — the
//! feature can be turned on only while the zone is in a tier that offers it, and the zone
//! cannot leave that tier while such a feature is still on.
//!
//! `HostedZoneConfig$HostedZoneTier`: "The tier of the hosted zone. The tier controls which
//! features you get and which optional features you can turn on … `ADVANCED` is a tier that
//! includes Change History and offers more optional features … If you don't specify a tier
//! when you create a hosted zone, Route 53 uses `STANDARD`. Route 53 always returns this
//! value." So the tier a `CreateHostedZone` names is the tier the zone is created in, a
//! create that names none creates it in the default one, and what the zone then reports for
//! Change History, for each Change Guardrail and for public DNS fallback is derived from the
//! tier it holds rather than from a tier fixed in the code.
//!
//! One zone created at one tier is ONE row of that class, so the table below spans it: both
//! kinds of zone, the three ways a create can name a tier (not at all, the default one, the
//! richer one), and both of the tier-restricted features a create can ask for — a guardrail
//! only the richer tier offers and public DNS fallback. Beside it, the two directions the
//! rule runs in are driven through `UpdateHostedZoneFeatures` and `UpdateHostedZoneTier`.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53
//! client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::change_history::{
    CHANGE_HISTORY_DISABLED, CHANGE_HISTORY_ENABLED,
};
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
    HOSTED_ZONE_TIER_STANDARD, PUBLIC_DNS_FALLBACK_DISABLED, PUBLIC_DNS_FALLBACK_ENABLED,
};

use crate::hosted_zone_change_guardrails::{guardrails_block, reported_set, update_guardrails};
use crate::hosted_zone_change_history::update_tier;
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// The VPC a private row's zone is visible in — one the account HOLDS, because Route 53
/// resolves the VPC a private-zone create names against the account's own inventory.
const PRIVATE_ZONE_VPC: &str = "vpc-1a2b3c4d";

/// A guardrail only the richer tier offers, which a create against a zone in the entry tier
/// may not name.
///
/// Source: `ChangeGuardrail$Name`, whose text for it is that it "rejects deleting a record
/// that an alias record in the same hosted zone points to" — one of the checks that need the
/// per-zone usage knowledge "a tier that includes Change History and offers more optional
/// features" is the tier of.
const ADVANCED_TIER_GUARDRAIL: &str = "ALIAS_TARGET_CHECK";

/// How the service words the refusal of a request asking for a feature the zone's tier does
/// not offer.
///
/// Written out here rather than taken from the service's own helper, so this suite pins the
/// WORDING instead of agreeing with whatever the service formats.
fn unavailable_refusal(feature: &str, tier: &str) -> String {
    format!("{feature} is not available for tier {tier}")
}

/// One zone of the table: how its create names a tier, what it asks for, and what the zone
/// must then report.
struct TierRow {
    case: &'static str,
    name: &'static str,
    /// The tier the create names, or `None` for a create that names none.
    named_tier: Option<&'static str>,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in.
    private: bool,
    /// The tier every projection of the zone must then report — the one the create named, and
    /// the default one for a create that named none.
    reported_tier: &'static str,
}

/// The zones the table spans: both kinds, and the three ways a create can name a tier.
fn tier_rows() -> [TierRow; 6] {
    [
        TierRow {
            case: "a public zone whose create names no tier",
            name: "tier-public-default.example.com",
            named_tier: None,
            private: false,
            reported_tier: HOSTED_ZONE_TIER_STANDARD,
        },
        TierRow {
            case: "a public zone created in the default tier by name",
            name: "tier-public-standard.example.net",
            named_tier: Some(HOSTED_ZONE_TIER_STANDARD),
            private: false,
            reported_tier: HOSTED_ZONE_TIER_STANDARD,
        },
        TierRow {
            case: "a public zone created in the richer tier",
            name: "tier-public-advanced.example.org",
            named_tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            private: false,
            reported_tier: HOSTED_ZONE_TIER_ADVANCED,
        },
        TierRow {
            case: "a private zone whose create names no tier",
            name: "tier-private-default.example.com",
            named_tier: None,
            private: true,
            reported_tier: HOSTED_ZONE_TIER_STANDARD,
        },
        TierRow {
            case: "a private zone created in the default tier by name",
            name: "tier-private-standard.example.net",
            named_tier: Some(HOSTED_ZONE_TIER_STANDARD),
            private: true,
            reported_tier: HOSTED_ZONE_TIER_STANDARD,
        },
        TierRow {
            case: "a private zone created in the richer tier",
            name: "tier-private-advanced.example.org",
            named_tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            private: true,
            reported_tier: HOSTED_ZONE_TIER_ADVANCED,
        },
    ]
}

impl TierRow {
    /// The `HostedZoneConfig`, `VPC` and guardrail elements this row's create carries.
    fn request(&self, guardrails: &[(&str, &str)]) -> String {
        let mut config = String::from("<HostedZoneConfig>");
        if self.private {
            config.push_str("<PrivateZone>true</PrivateZone>");
        }
        if let Some(tier) = self.named_tier {
            config.push_str(&format!("<HostedZoneTier>{tier}</HostedZoneTier>"));
        }
        config.push_str("</HostedZoneConfig>");
        let mut body = config;
        if self.private {
            body.push_str(&vpc_block(Some(PRIVATE_ZONE_VPC), Some(HOME_REGION)));
        }
        if !guardrails.is_empty() {
            body.push_str(&guardrails_block(guardrails));
        }
        body
    }

    /// The Change History status every projection of this zone must report: the feature
    /// belongs to the richer tier, so a zone in it reports the feature on and every zone
    /// outside it reports the feature off, whichever kind of zone it is.
    fn expected_change_history(&self) -> Option<&'static str> {
        if self.reported_tier == HOSTED_ZONE_TIER_ADVANCED {
            Some(CHANGE_HISTORY_ENABLED)
        } else {
            Some(CHANGE_HISTORY_DISABLED)
        }
    }
}

/// `CreateHostedZone` for one row, carrying `guardrails`.
async fn create_row(
    router: &MultiServiceRouter,
    row: &TierRow,
    caller_reference: &str,
    guardrails: &[(&str, &str)],
) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, caller_reference, &row.request(guardrails)),
    )
    .await
}

/// Assert one projection of one row's zone reports the tier it was created in and the state
/// of the feature that tier decides.
fn assert_tier(row: &TierRow, reader: &str, reply: &Reply) {
    let case = format!("{} projected by {reader}", row.case);
    let tier = reply.first("Config/HostedZoneTier");
    assert_eq!(
        tier,
        Some(row.reported_tier),
        "case {case:?}: expected Config/HostedZoneTier {:?}, got {tier:?} with body {}",
        row.reported_tier,
        reply.body
    );
    let history = reply.first("ChangeHistory/Status");
    assert_eq!(
        history,
        row.expected_change_history(),
        "case {case:?}: expected the Change History status {:?}, got {history:?} with body {}",
        row.expected_change_history(),
        reply.body
    );
    let retention = reply.first("ChangeHistory/RetentionStartsAt");
    assert_eq!(
        retention.is_some(),
        row.expected_change_history() == Some(CHANGE_HISTORY_ENABLED),
        "case {case:?}: the instant the history can be read from is reported exactly where the \
         feature is on, got {retention:?} with body {}",
        reply.body
    );
}

// ---------------------------------------------------------------------------
// The tier a create names is the tier the zone is in
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_zone_is_created_in_the_tier_its_create_names_and_reports_the_features_of_that_tier() {
    // The rule: the tier the create names is the tier the zone is created in, and the state
    // of every feature the tier decides follows from it — read back through the create's own
    // answer and through the zone's own read, because the tier is the zone's state rather
    // than each reader's default.
    let router = router();
    for (index, row) in tier_rows().iter().enumerate() {
        let created = create_row(&router, row, &format!("tier-create-{index}"), &[]).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        assert_tier(row, "CreateHostedZone", &created);

        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_tier(row, "GetHostedZone", &read);

        // A read is a report: reading the zone again reports the same tier, so no reader
        // above moved it on the way past.
        assert_tier(row, "GetHostedZone, read again", &get_zone(&router, &zone_id).await);
    }
}

// ---------------------------------------------------------------------------
// What a create may ask for is decided by the tier it creates the zone in
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_create_may_name_a_richer_tiers_guardrail_exactly_where_it_creates_the_zone_in_it() {
    // The same rule along the axis it generalises over: "the tier of the hosted zone
    // determines which guardrails it includes and which ones you can turn on", and the tier
    // the create NAMES is the tier that decides — so the same guardrail list is served for a
    // create that names the richer tier and refused for one that creates the zone in the
    // entry tier, naming the feature and the tier the zone would be in.
    let router = router();
    for (index, row) in tier_rows().iter().enumerate() {
        let created = create_row(
            &router,
            row,
            &format!("tier-guardrail-{index}"),
            &[(ADVANCED_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
        )
        .await;
        if row.reported_tier == HOSTED_ZONE_TIER_STANDARD {
            assert_eq!(
                created.status, 400,
                "case {:?}: the entry tier does not offer {ADVANCED_TIER_GUARDRAIL}, so expected \
                 400, got {} with body {}",
                row.case, created.status, created.body
            );
            let message = created.first("Error/Message").unwrap_or_default();
            assert_eq!(
                message,
                unavailable_refusal(
                    &format!("Feature {ADVANCED_TIER_GUARDRAIL}"),
                    HOSTED_ZONE_TIER_STANDARD
                ),
                "case {:?}: the refusal names the feature and the tier, got {message:?} with \
                 body {}",
                row.case,
                created.body
            );
            continue;
        }
        assert_eq!(
            created.status, 201,
            "case {:?}: the richer tier offers {ADVANCED_TIER_GUARDRAIL}, so expected 201, got \
             {} with body {}",
            row.case, created.status, created.body
        );
        let reported = reported_set(&created);
        let status = reported
            .iter()
            .find(|(name, _)| *name == ADVANCED_TIER_GUARDRAIL)
            .map(|(_, status)| *status);
        assert_eq!(
            status,
            Some(CHANGE_GUARDRAIL_ENABLED),
            "case {:?}: the create turned {ADVANCED_TIER_GUARDRAIL} on, so the zone must report \
             it {CHANGE_GUARDRAIL_ENABLED}, got {status:?} with body {}",
            row.case,
            created.body
        );
    }
}

// ---------------------------------------------------------------------------
// Public DNS fallback: the same rule, in both directions
// ---------------------------------------------------------------------------

/// `UpdateHostedZoneFeatures` asking for the public-DNS fallback setting `enable`.
async fn update_fallback(router: &MultiServiceRouter, zone_id: &str, enable: bool) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/features"),
        &format!(
            "<UpdateHostedZoneFeaturesRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <EnablePublicDNSFallback>{enable}</EnablePublicDNSFallback>\
             </UpdateHostedZoneFeaturesRequest>"
        ),
    )
    .await
}

/// The public-DNS fallback status a zone's own read reports, and `None` for a zone that
/// reports none — which is a public zone, the feature being a private zone's.
async fn reported_fallback(router: &MultiServiceRouter, zone_id: &str) -> Option<String> {
    let read = get_zone(router, zone_id).await;
    read.first("Features/PublicDNSFallbackStatus")
        .map(str::to_string)
}

/// The feature name a refusal of public DNS fallback carries.
///
/// Written out here rather than taken from the service's own constant, for the same reason
/// [`unavailable_refusal`] is.
const PUBLIC_DNS_FALLBACK: &str = "Public DNS Fallback";

#[tokio::test]
async fn public_dns_fallback_can_be_turned_on_only_in_a_tier_that_offers_it() {
    // The rule in both directions, over the OTHER tier-restricted feature: a feature only the
    // richer tier offers can be turned on only while the zone is in a tier that offers it, and
    // the zone cannot leave that tier while the feature is still on. The create is held to the
    // same rule as the update, because the tier it names is the tier the zone is created in.
    let router = router();
    let standard = &tier_rows()[3];
    let advanced = &tier_rows()[5];

    // The create asking for it in the entry tier is refused, and creates no zone.
    let refused_create = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(
            standard.name,
            "tier-fallback-standard",
            &format!(
                "{}<EnablePublicDNSFallback>true</EnablePublicDNSFallback>",
                standard.request(&[])
            ),
        ),
    )
    .await;
    assert_eq!(
        refused_create.status, 400,
        "the entry tier does not offer public DNS fallback, so expected 400, got {} with body {}",
        refused_create.status, refused_create.body
    );
    let message = refused_create.first("Error/Message").unwrap_or_default();
    assert_eq!(
        message,
        unavailable_refusal(PUBLIC_DNS_FALLBACK, HOSTED_ZONE_TIER_STANDARD),
        "the refusal names the feature and the tier, got {message:?} with body {}",
        refused_create.body
    );

    // The same create in the richer tier is served and the zone reports the feature on.
    let created = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(
            advanced.name,
            "tier-fallback-advanced",
            &format!(
                "{}<EnablePublicDNSFallback>true</EnablePublicDNSFallback>",
                advanced.request(&[])
            ),
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "the richer tier offers public DNS fallback, so expected 201, got {} with body {}",
        created.status, created.body
    );
    let on_at_create = bare_zone_id(&created);
    assert_eq!(
        reported_fallback(&router, &on_at_create).await.as_deref(),
        Some(PUBLIC_DNS_FALLBACK_ENABLED),
        "a zone created in the richer tier with the feature on reports it on"
    );

    // And the UPDATE path, on a zone created in the entry tier: refused while the zone is
    // there, served once it has moved, and the move back refused while the feature is on.
    let zone = {
        let created = create_row(&router, standard, "tier-fallback-moved", &[]).await;
        assert_eq!(
            created.status, 201,
            "expected 201 from CreateHostedZone, got {} with body {}",
            created.status, created.body
        );
        bare_zone_id(&created)
    };
    assert_eq!(
        reported_fallback(&router, &zone).await.as_deref(),
        Some(PUBLIC_DNS_FALLBACK_DISABLED),
        "a zone nothing turned the feature on for reports it off"
    );
    let refused = update_fallback(&router, &zone, true).await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, "InvalidInput"),
        "the enable is refused while the zone is in the entry tier; body {}",
        refused.body
    );
    assert_eq!(
        refused.first("Error/Message").unwrap_or_default(),
        unavailable_refusal(PUBLIC_DNS_FALLBACK, HOSTED_ZONE_TIER_STANDARD),
        "the refusal names the feature and the tier; body {}",
        refused.body
    );
    assert_eq!(
        reported_fallback(&router, &zone).await.as_deref(),
        Some(PUBLIC_DNS_FALLBACK_DISABLED),
        "a refused enable leaves the feature as it was"
    );

    let moved = update_tier(&router, &zone, HOSTED_ZONE_TIER_ADVANCED, false).await;
    assert_eq!(
        moved.status, 200,
        "expected 200 from UpdateHostedZoneTier, got {} with body {}",
        moved.status, moved.body
    );
    let enabled = update_fallback(&router, &zone, true).await;
    assert_eq!(
        enabled.status, 200,
        "the richer tier offers the feature, so the enable is served, got {} with body {}",
        enabled.status, enabled.body
    );
    assert_eq!(
        reported_fallback(&router, &zone).await.as_deref(),
        Some(PUBLIC_DNS_FALLBACK_ENABLED),
        "the zone reports the setting the accepted update left"
    );

    // The zone cannot go back to a tier that does not offer a feature it still has on.
    let blocked = update_tier(&router, &zone, HOSTED_ZONE_TIER_STANDARD, false).await;
    assert_eq!(
        (blocked.status, blocked.error_code()),
        (400, "InvalidInput"),
        "the move back is refused while the feature is on; body {}",
        blocked.body
    );
    let blocking = blocked.first("Error/Message").unwrap_or_default();
    assert!(
        blocking.contains(PUBLIC_DNS_FALLBACK) && blocking.contains(&zone),
        "the refusal names the zone and the feature that stands in the way, got {blocking:?}"
    );
    assert_eq!(
        get_zone(&router, &zone).await.first("Config/HostedZoneTier"),
        Some(HOSTED_ZONE_TIER_ADVANCED),
        "a refused move leaves the zone in the tier it was in"
    );

    // Turning the feature off is available in every tier, and clears the way for the move.
    let disabled = update_fallback(&router, &zone, false).await;
    assert_eq!(
        disabled.status, 200,
        "turning the feature off is served, got {} with body {}",
        disabled.status, disabled.body
    );
    assert_eq!(
        reported_fallback(&router, &zone).await.as_deref(),
        Some(PUBLIC_DNS_FALLBACK_DISABLED),
        "the zone reports the setting the accepted update left"
    );
    let back = update_tier(&router, &zone, HOSTED_ZONE_TIER_STANDARD, false).await;
    assert_eq!(
        back.status, 200,
        "with the feature off the move back is served, got {} with body {}",
        back.status, back.body
    );
}

// ---------------------------------------------------------------------------
// A guardrail the new tier does not offer blocks the move the same way
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_zone_cannot_leave_the_tier_that_offers_a_guardrail_it_still_has_on() {
    // The same gate, over a GUARDRAIL rather than over public DNS fallback, so the rule is
    // pinned over both kinds of tier-restricted feature: the move is refused naming the zone
    // and the guardrail that stands in the way, the zone is left in the tier it was in, and
    // the move is served once the guardrail is off.
    let router = router();
    let row = &tier_rows()[2];
    let created = create_row(
        &router,
        row,
        "tier-guardrail-gate",
        &[(ADVANCED_TIER_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone = bare_zone_id(&created);

    let blocked = update_tier(&router, &zone, HOSTED_ZONE_TIER_STANDARD, false).await;
    assert_eq!(
        (blocked.status, blocked.error_code()),
        (400, "InvalidInput"),
        "the move is refused while the guardrail is on; body {}",
        blocked.body
    );
    let blocking = blocked.first("Error/Message").unwrap_or_default();
    assert!(
        blocking.contains(ADVANCED_TIER_GUARDRAIL) && blocking.contains(&zone),
        "the refusal names the zone and the guardrail that stands in the way, got {blocking:?}"
    );
    assert_eq!(
        get_zone(&router, &zone).await.first("Config/HostedZoneTier"),
        Some(HOSTED_ZONE_TIER_ADVANCED),
        "a refused move leaves the zone in the tier it was in"
    );

    let off = update_guardrails(
        &router,
        &zone,
        &[(ADVANCED_TIER_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)],
    )
    .await;
    assert_eq!(
        off.status, 200,
        "expected 200 turning the guardrail off, got {} with body {}",
        off.status, off.body
    );
    let back = update_tier(&router, &zone, HOSTED_ZONE_TIER_STANDARD, false).await;
    assert_eq!(
        back.status, 200,
        "with the guardrail off the move is served, got {} with body {}",
        back.status, back.body
    );
    assert_eq!(
        get_zone(&router, &zone).await.first("ChangeHistory/Status"),
        Some(CHANGE_HISTORY_DISABLED),
        "a zone moved out of the tier reports the feature that tier included off again"
    );
}
