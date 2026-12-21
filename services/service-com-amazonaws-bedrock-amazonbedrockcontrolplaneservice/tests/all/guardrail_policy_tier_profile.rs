// SPDX-License-Identifier: CC0-1.0

//! The cross-Region guardrail profile a guardrail's POLICY TIER requires, driven end to end
//! through the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! A guardrail policy block configured on the opt-in tier (`STANDARD`) routes guardrail
//! inference across Regions, so the request configuring it must name a cross-Region guardrail
//! profile: a `CreateGuardrail` or `UpdateGuardrail` that sets `tierConfig.tierName` to
//! `STANDARD` on ANY policy block that models a tier while carrying no `crossRegionConfig` is
//! refused 400 `ValidationException` with one fixed sentence, and nothing is written — the
//! create mints no guardrail and the name it carried names none, the update leaves the stored
//! draft exactly as it was. The model states the dependency itself: `STANDARD` "requires that
//! your guardrail use cross-Region inference"
//! (`smithy_query(query="shape",shape="GuardrailContentFiltersTierName")`).
//!
//! # What the table below generalises over
//!
//! [`the_opt_in_policy_tier_is_served_only_with_a_cross_region_profile`] drives one row per
//! combination the rule generalises over: the POLICY BLOCK carrying the tier (each of the
//! three that models one —
//! `smithy_query(query="shape",shape="GuardrailTopicPolicyConfig,GuardrailContentPolicyConfig,GuardrailContextualGroundingPolicyConfig")`),
//! the TIER it names (every value the three tier enums publish, `CLASSIC` and `STANDARD`, and
//! the `tierConfig` left out altogether), whether the request carries a
//! `crossRegionConfig`, and WHICH call carries it (the create that mints a guardrail and the
//! update that rewrites one, the latter over a guardrail created on the default tier). Every
//! accepted row is read back through `GetGuardrail`, and every refused one is checked against
//! `ListGuardrails` — a refused create leaves no guardrail of that name, and a refused update
//! leaves the tier the guardrail already reported.

use serde_json::{json, Value};

use crate::support::{emulator, Emulator, Reply};

/// The sentence a request configuring the opt-in tier with no profile is refused with.
/// Spelled out here rather than read off the crate, so a re-wording of it fails this suite
/// instead of following it. It carries nothing of the request: no policy block, no tier, no
/// guardrail.
const TIER_WITHOUT_PROFILE: &str = "Can't configure guardrail policy tier. Enable cross-Region \
                                    inference for your guardrail to use Standard tier. For \
                                    more information, see the Amazon Bedrock documentation.";

/// The opt-in tier, and the established one beside it: `GuardrailTopicsTierName`,
/// `GuardrailContentFiltersTierName` and `GuardrailContextualGroundingTierName` are each
/// `[CLASSIC, STANDARD]`
/// (`smithy_query(query="shape",shape="GuardrailTopicsTierName,GuardrailContentFiltersTierName,GuardrailContextualGroundingTierName")`).
const STANDARD: &str = "STANDARD";
const CLASSIC: &str = "CLASSIC";

/// A guardrail profile identifier `GuardrailCrossRegionGuardrailProfileIdentifier` admits:
/// `^[a-z0-9-]+[.]guardrail[.]v[0-9:]+` with length at least 15
/// (`smithy_query(query="shape",shape="GuardrailCrossRegionConfig")`).
const PROFILE: &str = "us.guardrail.v1:0";

/// The policy block `block` carries, configured at `tier` when the row names one.
///
/// Each block carries the entries its own shape REQUIRES beside the tier, so the tier is the
/// only thing a row varies: `topicsConfig` and `filtersConfig` are each `@required` with a
/// `@length` minimum of one.
fn policy_block(block: &str, tier: Option<&str>) -> Value {
    let tier_config = tier.map(|name| json!({ "tierName": name }));
    let mut configured = match block {
        "topicPolicyConfig" => json!({
            "topicsConfig": [{
                "name": "elections",
                "definition": "questions about how to vote",
                "type": "DENY",
            }],
        }),
        "contentPolicyConfig" => json!({
            "filtersConfig": [{
                "type": "HATE",
                "inputStrength": "HIGH",
                "outputStrength": "HIGH",
            }],
        }),
        _ => json!({
            "filtersConfig": [{ "type": "GROUNDING", "threshold": 0.5 }],
        }),
    };
    if let Some(tier_config) = tier_config {
        configured["tierConfig"] = tier_config;
    }
    json!({ block: configured })
}

/// A `CreateGuardrail` / `UpdateGuardrail` body: the three members the model requires, the
/// policy block the row configures, and the profile when the row names one.
fn guardrail_body(name: &str, block: &str, tier: Option<&str>, profile: bool) -> Value {
    let mut body = json!({
        "name": name,
        "blockedInputMessaging": "blocked in",
        "blockedOutputsMessaging": "blocked out",
    });
    for (member, value) in policy_block(block, tier)
        .as_object()
        .expect("a policy block object")
    {
        body[member] = value.clone();
    }
    if profile {
        body["crossRegionConfig"] = json!({ "guardrailProfileIdentifier": PROFILE });
    }
    body
}

/// That one answer is the refusal this suite is about.
fn assert_refused(case: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let stated = reply
        .get("message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        stated, TIER_WITHOUT_PROFILE,
        "case {case:?}: expected {TIER_WITHOUT_PROFILE:?}, got {stated:?}"
    );
}

/// Whether `ListGuardrails` reports a guardrail named `name`.
async fn listed(emu: &Emulator, name: &str) -> bool {
    let listing = emu.list("").await;
    let summaries = listing.get("guardrails");
    summaries
        .as_array()
        .is_some_and(|rows| {
            rows.iter()
                .any(|summary| summary.get("name").and_then(Value::as_str) == Some(name))
        })
}

/// The `tierName` the read `reply` reports for the policy member `reported`, or `None` when
/// it reports no tier there.
fn reported_tier(reply: &Reply, reported: &str) -> Option<String> {
    let policy = reply.get(reported);
    policy
        .get("tier")
        .and_then(|tier| tier.get("tierName"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The three policy blocks that model a tier, each with the member `GetGuardrail` reports it
/// under (`smithy_query(query="operation",operation="GetGuardrail")`).
const BLOCKS: &[(&str, &str)] = &[
    ("topicPolicyConfig", "topicPolicy"),
    ("contentPolicyConfig", "contentPolicy"),
    ("contextualGroundingPolicyConfig", "contextualGroundingPolicy"),
];

#[tokio::test]
async fn the_opt_in_policy_tier_is_served_only_with_a_cross_region_profile() {
    let emu = emulator();
    let mut minted = 0_usize;

    for (block, reported) in BLOCKS {
        for tier in [Some(STANDARD), Some(CLASSIC), None] {
            for profile in [false, true] {
                let refused = tier == Some(STANDARD) && !profile;
                let case = format!(
                    "CreateGuardrail / {block} tier {tier:?} / crossRegionConfig={profile}"
                );
                minted += 1;
                let name = format!("tier-create-{minted}");
                let created = emu
                    .create(guardrail_body(&name, block, tier, profile))
                    .await;

                if refused {
                    assert_refused(&case, &created);
                    assert!(
                        !listed(&emu, &name).await,
                        "case {case:?}: a refused create leaves no guardrail of that name"
                    );
                    continue;
                }

                assert_eq!(
                    created.status, 202,
                    "case {case:?}: expected 202, got {} {:?}",
                    created.status, created.body
                );
                // The tier the stored guardrail reports: the one the request named, or the
                // established tier when it named none.
                let read = emu.get(&created.text("guardrailId"), None).await;
                let stated = reported_tier(&read, reported);
                assert_eq!(
                    stated.as_deref(),
                    Some(tier.unwrap_or(CLASSIC)),
                    "case {case:?}: expected the tier {:?} read back, got {:?}",
                    tier.unwrap_or(CLASSIC),
                    read.body
                );
            }
        }
    }
}

#[tokio::test]
async fn an_update_onto_the_opt_in_tier_needs_the_profile_on_that_request() {
    let emu = emulator();

    for (block, reported) in BLOCKS {
        // A guardrail created on the established tier, which the update then tries to move.
        let name = format!("tier-update-{block}");
        let created = emu
            .create(guardrail_body(&name, block, Some(CLASSIC), false))
            .await;
        assert_eq!(
            created.status, 202,
            "case {name:?}: the create that sets this suite up must answer 202, got {} {:?}",
            created.status, created.body
        );
        let id = created.text("guardrailId");

        // Without the profile the update is refused and the guardrail still reports the tier
        // it was created on.
        let case = format!("UpdateGuardrail / {block} onto STANDARD with no crossRegionConfig");
        let refused = emu
            .update(&id, guardrail_body(&name, block, Some(STANDARD), false))
            .await;
        assert_refused(&case, &refused);
        let read = emu.get(&id, None).await;
        let held = reported_tier(&read, reported);
        assert_eq!(
            held.as_deref(),
            Some(CLASSIC),
            "case {case:?}: a refused update leaves the stored tier, got {:?}",
            read.body
        );

        // With the profile on the same request the move is served, and the read reports it.
        let accepted = emu
            .update(&id, guardrail_body(&name, block, Some(STANDARD), true))
            .await;
        assert_eq!(
            accepted.status, 202,
            "case {case:?}: the same update naming a profile is served, got {} {:?}",
            accepted.status, accepted.body
        );
        let read = emu.get(&id, None).await;
        let moved = reported_tier(&read, reported);
        assert_eq!(
            moved.as_deref(),
            Some(STANDARD),
            "case {case:?}: expected the opt-in tier read back, got {:?}",
            read.body
        );
    }
}
