// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the DEFAULT state a hosted zone's `Features` container reports for
//! a zone created without a feature configuration — the two halves of one rule: a projection
//! reports, for every feature a zone of its kind HAS, the status the zone is IN, and never
//! omits the member nor answers it from a table the zone had no part in.
//!
//! 1. A Change Guardrail the SERVICE manages is armed for every hosted zone it applies to and
//!    is no request's to configure, so every projection of such a zone reports it `ENABLED` —
//!    from the zone's first moment, whatever its create asked for, and across any tier move,
//!    every tier including it ("the tier of the hosted zone determines which guardrails it
//!    includes and which ones you can turn on", `ChangeGuardrail$Name`).
//!    A request asking to enable or disable one is refused `InvalidInput` naming the zone and
//!    the guardrail, and leaves every guardrail of the zone as it was. The two Route 53
//!    manages are the checks over its OWN name servers: the format check "rejects an NS record
//!    whose value looks like a Route 53 name server but isn't one" and the delegation-
//!    authority check "rejects an NS record that delegates a subdomain to Route 53 name servers
//!    that don't host it", the second applying "only to public hosted zones" (same member).
//! 2. A feature a zone HAS reports "the current status" of that feature
//!    (`HostedZoneFeatures$PublicDNSFallbackStatus`) from the zone's first moment — the off
//!    status until something turns it on, rather than no member at all, which is what says the
//!    zone does not have the feature. Public DNS fallback is "supported only for private
//!    hosted zones" (`CreateHostedZone$EnablePublicDNSFallback`), so every private zone
//!    reports its status and no public one does.
//!
//! One zone read by one operation is ONE row of each class, so the tables below span what the
//! rules generalise over: both kinds of zone, both tiers and a create that names a guardrail
//! list, one that names none and one that asks for the fallback feature — each read back
//! through the create's own answer, the zone's own read and the comment update that echoes the
//! zone, because the rules are about the PROJECTION of the zone rather than about one
//! operation.
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53 client
//! sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
    HOSTED_ZONE_TIER_STANDARD, PUBLIC_DNS_FALLBACK_DISABLED, PUBLIC_DNS_FALLBACK_ENABLED,
};

// The request bodies, the readers and the expected guardrail set all come from the sibling
// hosted-zone suites, so no copy of any of them lives here.
use crate::hosted_zone_change_guardrails::{guardrails_block, reported_set, update_guardrails};
use crate::hosted_zone_change_history::{update_tier, update_tier_ok};
use crate::hosted_zone_features_envelope::{
    expected_guardrail_set, guardrails_on_a_new_zone, update_comment,
};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone, vpc_block, HOME_REGION};

/// A VPC the account HOLDS in [`HOME_REGION`]: Route 53 resolves the VPC a private-zone
/// create names against the account's own inventory before associating it.
const HELD_VPC: &str = "vpc-1a2b3c4d";

/// The guardrails Route 53 MANAGES for every hosted zone they apply to, which no request may
/// turn on or off.
///
/// Written out here rather than taken from the service's own set, so this suite pins the
/// names instead of agreeing with whatever the service holds. Source: `ChangeGuardrail$Name`
/// (`smithy_query(query="doc", shape="ChangeGuardrail", member="Name")`), whose text for each
/// of them is a check over Route 53's own name-server namespace, and the refusal Route 53
/// answers a request naming either with ([`always_on_refusal`]).
const SERVICE_MANAGED: [&str; 2] = ["NS_FORMAT_CHECK", "NS_DELEGATION_AUTHORITY_CHECK"];

/// The guardrail of [`SERVICE_MANAGED`] that "applies only to public hosted zones"
/// (`ChangeGuardrail$Name`), which no projection of a private zone reports an entry for.
const PUBLIC_ZONE_ONLY: &str = "NS_DELEGATION_AUTHORITY_CHECK";

/// A guardrail the entry tier leaves to the CALLER, so a request against a zone in it may
/// turn the guardrail on: the occlusion check, which judges the zone's own name tree.
const CONFIGURABLE_GUARDRAIL: &str = "NS_OCCLUSION_CHECK";

/// A guardrail only the richer tier offers, used to pin that a tier move leaves the managed
/// checks exactly where they were.
const ADVANCED_ONLY_GUARDRAIL: &str = "ALIAS_TARGET_CHECK";

/// How the service words the refusal of a request naming a guardrail Route 53 manages for
/// every hosted zone: fixed text with the hosted zone the request addressed and the guardrail
/// it named.
///
/// Written out here rather than taken from the service's own wording, so the sentence is
/// pinned rather than agreed with.
fn always_on_refusal(zone_id: &str, guardrail: &str) -> String {
    format!(
        "Invalid features for hosted zone {zone_id}: {guardrail} is managed by Route 53 and \
         cannot be enabled or disabled for a hosted zone"
    )
}

/// The whole set a PUBLIC zone reports ON: the guardrails Route 53 turns on for a new zone
/// ([`guardrails_on_a_new_zone`]) with the ones `on` names applied over them.
fn on_over_the_new_zone_set<'a>(on: &[&'a str]) -> Vec<&'a str> {
    let mut held: Vec<&'a str> = guardrails_on_a_new_zone(false).to_vec();
    for guardrail in on {
        if !held.contains(guardrail) {
            held.push(guardrail);
        }
    }
    held
}

/// One zone of the table: how it is created, and which guardrails its create turns on.
struct Row {
    case: &'static str,
    name: &'static str,
    /// Whether the zone is PRIVATE, which also names the VPC it is visible in.
    private: bool,
    /// The tier the create names, or `None` for a create that names none.
    tier: Option<&'static str>,
    /// Whether the create asks for public DNS fallback — which only a tier that offers the
    /// feature may be asked for.
    fallback: bool,
    /// The guardrail statuses the create's own `ChangeGuardrails` list asks for.
    requested: &'static [(&'static str, &'static str)],
    /// The guardrails the zone must then report ON besides the ones Route 53 manages.
    turned_on: &'static [&'static str],
}

impl Row {
    /// The elements this row's create carries beside `Name` and `CallerReference`.
    fn request(&self) -> String {
        let mut config = String::from("<HostedZoneConfig>");
        if self.private {
            config.push_str("<PrivateZone>true</PrivateZone>");
        }
        if let Some(tier) = self.tier {
            config.push_str(&format!("<HostedZoneTier>{tier}</HostedZoneTier>"));
        }
        config.push_str("</HostedZoneConfig>");
        let mut body = config;
        if self.private {
            body.push_str(&vpc_block(Some(HELD_VPC), Some(HOME_REGION)));
        }
        if self.fallback {
            body.push_str("<EnablePublicDNSFallback>true</EnablePublicDNSFallback>");
        }
        if !self.requested.is_empty() {
            body.push_str(&guardrails_block(self.requested));
        }
        body
    }

    /// The public-DNS fallback status every projection of this zone must report: the status a
    /// PRIVATE zone's own feature is in — on where the create asked for it, off where nothing
    /// did — and NOTHING on a public zone, which the feature is not supported for.
    fn expected_fallback(&self) -> Option<&'static str> {
        if !self.private {
            return None;
        }
        Some(if self.fallback {
            PUBLIC_DNS_FALLBACK_ENABLED
        } else {
            PUBLIC_DNS_FALLBACK_DISABLED
        })
    }

    /// The guardrail set every projection of this zone must report: one entry per guardrail a
    /// zone of its kind has, each with the status the zone holds it in — the ones the service
    /// manages on, because every tier includes them, and the create's own list over the rest.
    fn expected_guardrails(&self) -> Vec<(String, String)> {
        let mut on: Vec<&str> = guardrails_on_a_new_zone(self.private).to_vec();
        for guardrail in self.turned_on {
            if !on.contains(guardrail) {
                on.push(guardrail);
            }
        }
        expected_guardrail_set(self.private, &on)
    }
}

/// The zones the table spans: both kinds, both tiers, a create that names a guardrail list and
/// one that names none, and the fallback feature asked for and not.
fn rows() -> [Row; 6] {
    [
        Row {
            case: "a public zone created with no feature configuration at all",
            name: "defaults-public-plain.example.com",
            private: false,
            tier: None,
            fallback: false,
            requested: &[],
            turned_on: &[],
        },
        Row {
            case: "a three-label public zone that turns one guardrail on",
            name: "zone.sub.defaults-public.example.net",
            private: false,
            tier: Some(HOSTED_ZONE_TIER_STANDARD),
            fallback: false,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            turned_on: &[CONFIGURABLE_GUARDRAIL],
        },
        Row {
            case: "a public zone created in the richer tier, one guardrail asked off",
            name: "defaults-public-advanced.example.org.",
            private: false,
            tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            fallback: false,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)],
            turned_on: &[],
        },
        Row {
            case: "a private zone with one VPC and no feature configuration",
            name: "defaults-private-plain.example.com",
            private: true,
            tier: None,
            fallback: false,
            requested: &[],
            turned_on: &[],
        },
        Row {
            case: "a private zone created in the richer tier with public DNS fallback on",
            name: "defaults-private-fallback.example.co.uk",
            private: true,
            tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            fallback: true,
            requested: &[],
            turned_on: &[],
        },
        Row {
            case: "a private zone that turns one guardrail on",
            name: "defaults-private-guardrail.example.net",
            private: true,
            tier: Some(HOSTED_ZONE_TIER_STANDARD),
            fallback: false,
            requested: &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
            turned_on: &[CONFIGURABLE_GUARDRAIL],
        },
    ]
}

/// `CreateHostedZone` for one row.
async fn create_row(router: &MultiServiceRouter, row: &Row, reference: &str) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, reference, &row.request()),
    )
    .await
}

/// The `(Name, Status)` pair of every guardrail entry one reply reports, as owned strings.
fn guardrail_entries(reply: &Reply) -> Vec<(String, String)> {
    reported_set(reply)
        .into_iter()
        .map(|(name, status)| (name.to_string(), status.to_string()))
        .collect()
}

/// Assert one projection of one row's zone reports the fallback status and the guardrail set
/// that zone holds.
fn assert_defaults(row: &Row, reader: &str, reply: &Reply) {
    let case = format!("{} projected by {reader}", row.case);
    let fallback = reply.first("Features/PublicDNSFallbackStatus");
    assert_eq!(
        fallback,
        row.expected_fallback(),
        "case {case:?}: expected the public-DNS fallback status {:?}, got {fallback:?} with \
         body {}",
        row.expected_fallback(),
        reply.body
    );
    let reported = guardrail_entries(reply);
    assert_eq!(
        reported,
        row.expected_guardrails(),
        "case {case:?}: expected one entry per guardrail a zone of this kind has, each at the \
         status the zone holds it in, got {reported:?} with body {}",
        reply.body
    );
    // The two halves of the first rule's own statement, asserted on the entries themselves:
    // a managed guardrail that applies to a zone of this kind is reported ON — every tier
    // includes it and no request may move it — and the one that applies only to public zones
    // is reported for no private one.
    for guardrail in SERVICE_MANAGED {
        let status = reported
            .iter()
            .find(|(name, _)| name == guardrail)
            .map(|(_, status)| status.as_str());
        let expected = (!row.private || guardrail != PUBLIC_ZONE_ONLY)
            .then_some(CHANGE_GUARDRAIL_ENABLED);
        assert_eq!(
            status, expected,
            "case {case:?}: {guardrail} is managed by Route 53, so every zone it applies to \
             reports it {CHANGE_GUARDRAIL_ENABLED} and a zone it does not apply to reports no \
             entry, got {status:?} with body {}",
            reply.body
        );
    }
}

#[tokio::test]
async fn every_projection_reports_the_feature_state_a_new_zone_is_in() {
    // Both rules on the state a zone is created in: the guardrails the service manages are
    // reported on from the zone's first moment, every tier including them, the guardrails the
    // caller configures carry
    // what the create asked for, and the fallback feature of a private zone reports the status
    // it is in rather than being left out. The rows span the zones and what their creates ask
    // for; the readers span every single-zone projection of a `HostedZone`.
    let router = router();
    for (index, row) in rows().iter().enumerate() {
        let created = create_row(&router, row, &format!("feature-defaults-{index}")).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
            row.case, created.status, created.body
        );
        assert_defaults(row, "CreateHostedZone", &created);

        let zone_id = bare_zone_id(&created);
        let read = get_zone(&router, &zone_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetHostedZone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_defaults(row, "GetHostedZone", &read);

        let updated = update_comment(&router, &zone_id, "a later comment").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneComment, got {} with body {}",
            row.case, updated.status, updated.body
        );
        assert_defaults(row, "UpdateHostedZoneComment", &updated);

        // A read is a report: reading the zone again reports the same state, so nothing above
        // moved what a later caller sees.
        assert_defaults(
            row,
            "GetHostedZone, read again",
            &get_zone(&router, &zone_id).await,
        );
    }
}

#[tokio::test]
async fn a_managed_guardrail_cannot_be_configured_and_stays_on_whatever_a_request_asks() {
    // The first rule's boundary, over every status a request can ask for and both requests
    // that carry a guardrail list: a guardrail Route 53 manages is refused InvalidInput naming
    // the zone and the guardrail, whichever status is asked for, even in a batch that also
    // names a guardrail the zone DOES configure — and the whole set the zone held is left as
    // it was, the managed one still on.
    let router = router();
    for (index, guardrail) in SERVICE_MANAGED.into_iter().enumerate() {
        for status in [CHANGE_GUARDRAIL_ENABLED, CHANGE_GUARDRAIL_DISABLED] {
            let created = create_row(
                &router,
                &Row {
                    case: "a public zone the managed guardrail is asked for",
                    name: "defaults-managed.example.com",
                    private: false,
                    tier: None,
                    fallback: false,
                    requested: &[],
                    turned_on: &[],
                },
                &format!("feature-defaults-managed-{index}-{status}"),
            )
            .await;
            assert_eq!(
                created.status, 201,
                "case {guardrail:?} asked for {status}: expected 201 from CreateHostedZone, got \
                 {} with body {}",
                created.status, created.body
            );
            let zone_id = bare_zone_id(&created);
            let case = format!("{guardrail:?} asked for {status}");

            // A batch that mixes a permitted entry with the managed one is refused WHOLE, and
            // the refusal names the managed entry.
            let refusal = update_guardrails(
                &router,
                &zone_id,
                &[
                    (CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED),
                    (guardrail, status),
                ],
            )
            .await;
            assert_eq!(
                (refusal.status, refusal.error_code()),
                (400, "InvalidInput"),
                "case {case:?}: expected HTTP 400 InvalidInput, got {} / {:?} with body {}",
                refusal.status,
                refusal.error_code(),
                refusal.body
            );
            let expected = always_on_refusal(&zone_id, guardrail);
            assert_eq!(
                refusal.first("Error/Message"),
                Some(expected.as_str()),
                "case {case:?}: expected the message {expected:?}, got {:?} with body {}",
                refusal.first("Error/Message"),
                refusal.body
            );

            // Nothing moved: the permitted entry of the refused batch was not applied either,
            // and the managed guardrail is still reported on.
            let after = get_zone(&router, &zone_id).await;
            assert_eq!(
                guardrail_entries(&after),
                expected_guardrail_set(false, guardrails_on_a_new_zone(false)),
                "case {case:?}: a refused list leaves every guardrail of the zone as it was; \
                 body {}",
                after.body
            );

            // The create is held to the same rule, and creates no zone.
            let named_by_create = call(
                &router,
                "POST",
                "/2013-04-01/hostedzone",
                &create_zone_body(
                    "defaults-managed-refused.example.com",
                    &format!("feature-defaults-managed-refused-{index}-{status}"),
                    &guardrails_block(&[(guardrail, status)]),
                ),
            )
            .await;
            assert_eq!(
                (named_by_create.status, named_by_create.error_code()),
                (400, "InvalidInput"),
                "case {case:?}: a create naming it is refused the same way, got {} / {:?} with \
                 body {}",
                named_by_create.status,
                named_by_create.error_code(),
                named_by_create.body
            );
            assert!(
                named_by_create
                    .first("Error/Message")
                    .unwrap_or_default()
                    .ends_with(
                        "is managed by Route 53 and cannot be enabled or disabled for a hosted \
                         zone"
                    ),
                "case {case:?}: the refusal says why, got {:?} with body {}",
                named_by_create.first("Error/Message"),
                named_by_create.body
            );
        }
    }
}

#[tokio::test]
async fn a_tier_move_leaves_the_managed_guardrails_on() {
    // The first rule along the axis the model names: "the tier of the hosted zone determines
    // which guardrails it includes and which ones you can turn on", so a move changes the
    // guardrails the TIER offers the caller and nothing about the ones the service manages —
    // they are reported on in the entry tier, in the richer one, and after the move back, while
    // the guardrail the richer tier offered had to be turned off to come back and the one the
    // caller configures keeps the status it was left in.
    let router = router();
    let created = create_row(
        &router,
        &Row {
            case: "a public zone moved between tiers",
            name: "defaults-tier-move.example.com",
            private: false,
            tier: None,
            fallback: false,
            requested: &[],
            turned_on: &[],
        },
        "feature-defaults-tier-move",
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone_id = bare_zone_id(&created);

    // In the entry tier, with one guardrail the caller configures turned on.
    let turned_on = update_guardrails(
        &router,
        &zone_id,
        &[(CONFIGURABLE_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
    )
    .await;
    assert_eq!(
        turned_on.status, 200,
        "expected 200 turning {CONFIGURABLE_GUARDRAIL} on, got {} with body {}",
        turned_on.status, turned_on.body
    );
    let in_entry_tier = get_zone(&router, &zone_id).await;
    assert_eq!(
        guardrail_entries(&in_entry_tier),
        expected_guardrail_set(
            false,
            &on_over_the_new_zone_set(&[CONFIGURABLE_GUARDRAIL]),
        ),
        "in the entry tier the zone reports the managed guardrails on and the one it turned \
         on; body {}",
        in_entry_tier.body
    );

    // Moved to the richer tier, with a guardrail only that tier offers turned on.
    update_tier_ok(&router, "the move up", &zone_id, HOSTED_ZONE_TIER_ADVANCED).await;
    let advanced_on = update_guardrails(
        &router,
        &zone_id,
        &[(ADVANCED_ONLY_GUARDRAIL, CHANGE_GUARDRAIL_ENABLED)],
    )
    .await;
    assert_eq!(
        advanced_on.status, 200,
        "expected 200 turning {ADVANCED_ONLY_GUARDRAIL} on, got {} with body {}",
        advanced_on.status, advanced_on.body
    );
    let in_richer_tier = get_zone(&router, &zone_id).await;
    assert_eq!(
        guardrail_entries(&in_richer_tier),
        expected_guardrail_set(
            false,
            &on_over_the_new_zone_set(&[CONFIGURABLE_GUARDRAIL, ADVANCED_ONLY_GUARDRAIL]),
        ),
        "in the richer tier the zone reports the managed guardrails on beside both it turned \
         on; body {}",
        in_richer_tier.body
    );

    // The move back is refused while the richer tier's guardrail is still on, and served once
    // it is off — and the managed guardrails are reported on throughout.
    let blocked = update_tier(&router, &zone_id, HOSTED_ZONE_TIER_STANDARD, false).await;
    assert_eq!(
        (blocked.status, blocked.error_code()),
        (400, "InvalidInput"),
        "the move back is refused while {ADVANCED_ONLY_GUARDRAIL} is on, got {} / {:?} with \
         body {}",
        blocked.status,
        blocked.error_code(),
        blocked.body
    );
    let advanced_off = update_guardrails(
        &router,
        &zone_id,
        &[(ADVANCED_ONLY_GUARDRAIL, CHANGE_GUARDRAIL_DISABLED)],
    )
    .await;
    assert_eq!(
        advanced_off.status, 200,
        "expected 200 turning {ADVANCED_ONLY_GUARDRAIL} off, got {} with body {}",
        advanced_off.status, advanced_off.body
    );
    update_tier_ok(&router, "the move back", &zone_id, HOSTED_ZONE_TIER_STANDARD).await;

    let back = get_zone(&router, &zone_id).await;
    assert_eq!(
        back.first("Config/HostedZoneTier"),
        Some(HOSTED_ZONE_TIER_STANDARD),
        "the zone is back in the entry tier; body {}",
        back.body
    );
    assert_eq!(
        guardrail_entries(&back),
        expected_guardrail_set(
            false,
            &on_over_the_new_zone_set(&[CONFIGURABLE_GUARDRAIL]),
        ),
        "after the move back the managed guardrails are still on and the configurable one \
         keeps the status it was left in; body {}",
        back.body
    );
}

#[tokio::test]
async fn the_fallback_status_of_a_private_zone_follows_what_a_request_leaves() {
    // The second rule in both directions: the status is the zone's own, so a private zone
    // reports the feature off before anything turns it on, on once an accepted update does,
    // and off again once one turns it off — the member being reported throughout, which is
    // what lets a client watch the feature rather than wait for a member to appear.
    let router = router();
    let created = create_row(
        &router,
        &Row {
            case: "a private zone the feature is turned on and off for",
            name: "defaults-fallback-cycle.example.com",
            private: true,
            tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            fallback: false,
            requested: &[],
            turned_on: &[],
        },
        "feature-defaults-fallback-cycle",
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    let zone_id = bare_zone_id(&created);

    for (case, enable, expected) in [
        ("before anything turns it on", None, PUBLIC_DNS_FALLBACK_DISABLED),
        ("after the enable", Some(true), PUBLIC_DNS_FALLBACK_ENABLED),
        ("after the disable", Some(false), PUBLIC_DNS_FALLBACK_DISABLED),
    ] {
        if let Some(enable) = enable {
            let reply = call(
                &router,
                "POST",
                &format!("/2013-04-01/hostedzone/{zone_id}/features"),
                &format!(
                    "<UpdateHostedZoneFeaturesRequest \
                     xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
                     <EnablePublicDNSFallback>{enable}</EnablePublicDNSFallback>\
                     </UpdateHostedZoneFeaturesRequest>"
                ),
            )
            .await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
                reply.status, reply.body
            );
        }
        let read = get_zone(&router, &zone_id).await;
        let reported = read.first("Features/PublicDNSFallbackStatus");
        assert_eq!(
            reported,
            Some(expected),
            "case {case:?}: expected the public-DNS fallback status {expected:?}, got \
             {reported:?} with body {}",
            read.body
        );
    }
}
