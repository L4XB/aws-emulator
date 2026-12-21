// SPDX-License-Identifier: CC0-1.0

//! Which features of a hosted zone its TIER decides, besides the change guardrails.
//!
//! "The tier controls which features you get and which optional features you can turn on …
//! `ADVANCED` is a tier that includes Change History and offers more optional features"
//! (`HostedZoneConfig$HostedZoneTier`). So a tier-restricted feature is governed by one rule
//! in both directions, and both halves of it live here beside the guardrail half
//! ([`super::change_guardrails::available_in_tier`],
//! [`super::change_guardrails::enabled_outside_tier`]):
//!
//! * a feature only the richer tier offers can be turned ON only while the zone is in a tier
//!   that offers it ([`public_dns_fallback_available_in_tier`]);
//! * a zone cannot LEAVE that tier while such a feature is still on
//!   ([`enabled_outside_tier`]) — the caller is told which feature stands in the way and
//!   turns it off first.
//!
//! Turning a feature off is available in every tier: a zone never has to stay on a feature
//! its tier does not offer.

use crate::state::{change_guardrails, StoredZone, HOSTED_ZONE_TIER_ADVANCED};

/// The name a refusal names public DNS fallback by in the sentence Route 53 words a
/// tier-unavailable feature with.
pub const PUBLIC_DNS_FALLBACK: &str = "Public DNS Fallback";

/// How the service words the refusal of a request asking for a feature the zone's tier does
/// not offer: the feature, as Route 53 names it in that sentence, and the tier the zone is
/// in.
///
/// The ONE shape that refusal takes, whichever tier-restricted feature it is about — a change
/// guardrail ([`change_guardrails::feature_not_available_message`]) or public DNS fallback —
/// so the two cannot drift apart.
#[must_use]
pub fn not_available_for_tier_message(feature: &str, tier: &str) -> String {
    format!("{feature} is not available for tier {tier}")
}

/// Whether the tier `tier` offers public DNS fallback.
///
/// Public DNS fallback retries a name a private hosted zone does not answer against public
/// DNS, and it is one of the "more optional features" the richer tier offers: a zone reaches
/// the enabled status only once it is in that tier.
#[must_use]
pub fn public_dns_fallback_available_in_tier(tier: &str) -> bool {
    tier == HOSTED_ZONE_TIER_ADVANCED
}

/// The tier-restricted features `zone` still has ON that the tier `tier` does not offer, by
/// the name a refusal reports each of them under.
///
/// The ONE reading of "what stands in the way of this tier change": the guardrails outside
/// the new tier ([`change_guardrails::enabled_outside_tier`]) and the other tier-restricted
/// features the zone holds, in that order, so a caller is told the first thing to turn off.
#[must_use]
pub fn enabled_outside_tier(zone: &StoredZone, tier: &str) -> Vec<String> {
    let mut blocking = change_guardrails::enabled_outside_tier(&zone.enabled_change_guardrails, tier);
    if zone.public_dns_fallback_enabled && !public_dns_fallback_available_in_tier(tier) {
        blocking.push(PUBLIC_DNS_FALLBACK.to_string());
    }
    blocking
}

/// How the service words the refusal of a request asking to move a zone to the tier it is
/// ALREADY on: the zone, as this service spells a hosted zone's id, and the tier it holds.
///
/// A tier change moves a zone from one tier to another, so a request naming the tier the
/// zone already holds asks for no move at all and is refused rather than served as a
/// no-op — which is what lets a caller tell "moved" from "already there". Built wholly
/// from the request and the zone's own stored tier.
#[must_use]
pub fn already_on_tier_message(zone_id: &str, tier: &str) -> String {
    format!("Hosted zone {zone_id} is already on tier {tier}")
}
