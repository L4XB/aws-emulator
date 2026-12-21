// SPDX-License-Identifier: CC0-1.0

//! The cross-member rule a guardrail's policy TIER is held to: which tier a policy block may
//! be configured on, and what else the same request has to carry for it.
//!
//! `GuardrailTopicPolicyConfig`, `GuardrailContentPolicyConfig` and
//! `GuardrailContextualGroundingPolicyConfig` each carry an optional `tierConfig` whose
//! `tierName` is `[CLASSIC, STANDARD]`, and the request carries `crossRegionConfig` beside
//! all three
//! (`smithy_query(query="shape",shape="GuardrailTopicPolicyConfig,GuardrailContentPolicyConfig,GuardrailContextualGroundingPolicyConfig,GuardrailCrossRegionConfig")`).
//! No modelled trait relates one to the other, so the rule below is a service-side
//! PRE-CONDITION the model cannot express, in the class every other one of this service's
//! pre-conditions sits in ([`super::guardrail_content_filters`], [`super::kms_key`]): a
//! well-formed request whose members do not go together.
//!
//! The model itself states the dependency in prose — `STANDARD` "requires that your guardrail
//! use cross-Region inference", while `CLASSIC` "provides established guardrails
//! functionality" ([`super::TIER_CLASSIC`]) — and the recorded behaviour is the refusal that
//! enforces it: a request configuring the opt-in tier on ANY of the three policy blocks while
//! naming no guardrail profile is refused with the modelled `ValidationException` (HTTP 400)
//! rather than stored, so nothing is minted for it and the name it carried names no guardrail
//! afterwards.
//!
//! The rule is about the TIER and the PROFILE, not about either policy's contents: it holds
//! for each of the three blocks that models a tier, on the create that mints a guardrail and
//! on the update that rewrites one — an update carries the whole policy set, so a guardrail
//! moving onto the opt-in tier has to name a profile on that very request.

use super::*;

/// `GuardrailContentFiltersTierName` / `GuardrailTopicsTierName` /
/// `GuardrailContextualGroundingTierName` — the OPT-IN tier, the one that routes guardrail
/// inference across Regions.
///
/// All three enums are `[CLASSIC, STANDARD]` and the model documents this value as the tier
/// that "requires that your guardrail use cross-Region inference", beside
/// [`TIER_CLASSIC`], the tier a guardrail is on until a request names this one.
pub const TIER_STANDARD: &str = "STANDARD";

/// The sentence Amazon Bedrock refuses a policy tier it cannot configure with.
///
/// RECORDED behaviour, and wholly FIXED text: it names neither the policy block whose tier
/// the request carried, nor the tier, nor the guardrail — so one request earns one sentence
/// whichever of the three blocks asked for the opt-in tier.
pub const POLICY_TIER_WITHOUT_CROSS_REGION: &str =
    "Can't configure guardrail policy tier. Enable cross-Region inference for your guardrail \
     to use Standard tier. For more information, see the Amazon Bedrock documentation.";

/// The refusal a request earns for configuring the opt-in policy tier
/// ([`TIER_STANDARD`]) on a guardrail that names no cross-Region guardrail profile, or
/// `None` when the tiers the request configured go together with what it carries.
///
/// Read off the whole policy set a create or an update carries ([`GuardrailPolicyConfigs`]),
/// so one reading covers all three blocks that model a tier: a request is refused when ANY of
/// them asks for the opt-in tier while `crossRegionConfig` is absent, and a block carrying no
/// `tierConfig` asks for nothing ([`TIER_CLASSIC`] is what it reports).
#[must_use]
pub fn policy_tier_without_cross_region(
    configs: &GuardrailPolicyConfigs,
) -> Option<&'static str> {
    if configs.cross_region.is_some() {
        return None;
    }
    let tiers = [
        configs
            .topic
            .as_ref()
            .and_then(|policy| policy.tier_config.as_ref())
            .map(|tier| tier.tier_name.as_str()),
        configs
            .content
            .as_ref()
            .and_then(|policy| policy.tier_config.as_ref())
            .map(|tier| tier.tier_name.as_str()),
        configs
            .contextual_grounding
            .as_ref()
            .and_then(|policy| policy.tier_config.as_ref())
            .map(|tier| tier.tier_name.as_str()),
    ];
    tiers
        .into_iter()
        .flatten()
        .any(|tier| tier == TIER_STANDARD)
        .then_some(POLICY_TIER_WITHOUT_CROSS_REGION)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cross-Region configuration naming a guardrail profile, as
    /// `GuardrailCrossRegionGuardrailProfileIdentifier` spells one.
    fn profile() -> GuardrailCrossRegionConfig {
        GuardrailCrossRegionConfig {
            guardrail_profile_identifier: "us.guardrail.v1:0".to_string(),
        }
    }

    /// The policy set a request carries, with `tier` configured on the block `block` names.
    fn configs(block: &str, tier: Option<&str>, cross_region: bool) -> GuardrailPolicyConfigs {
        let mut set = GuardrailPolicyConfigs {
            cross_region: cross_region.then(profile),
            ..GuardrailPolicyConfigs::default()
        };
        match block {
            "topicPolicyConfig" => {
                set.topic = Some(GuardrailTopicPolicyConfig {
                    topics_config: Vec::new(),
                    tier_config: tier.map(|name| GuardrailTopicsTierConfig {
                        tier_name: name.to_string(),
                    }),
                });
            }
            "contentPolicyConfig" => {
                set.content = Some(GuardrailContentPolicyConfig {
                    filters_config: Vec::new(),
                    tier_config: tier.map(|name| GuardrailContentFiltersTierConfig {
                        tier_name: name.to_string(),
                    }),
                });
            }
            _ => {
                set.contextual_grounding = Some(GuardrailContextualGroundingPolicyConfig {
                    filters_config: Vec::new(),
                    tier_config: tier.map(|name| GuardrailContextualGroundingTierConfig {
                        tier_name: name.to_string(),
                    }),
                });
            }
        }
        set
    }

    /// The rule holds over every block that models a tier and every value the three tier
    /// enums publish: the opt-in tier needs a profile, and nothing else does.
    ///
    /// The value lists are the model's
    /// (`smithy_query(query="shape",shape="GuardrailTopicsTierName,GuardrailContentFiltersTierName,GuardrailContextualGroundingTierName")`),
    /// taken from the catalogue this crate publishes them through.
    #[test]
    fn only_the_opt_in_tier_requires_a_cross_region_profile() {
        let blocks = [
            (
                "topicPolicyConfig",
                crate::ops::types::GUARDRAIL_TOPICS_TIER_NAME_VALUES,
            ),
            (
                "contentPolicyConfig",
                crate::ops::types::GUARDRAIL_CONTENT_FILTERS_TIER_NAME_VALUES,
            ),
            (
                "contextualGroundingPolicyConfig",
                crate::ops::types::GUARDRAIL_CONTEXTUAL_GROUNDING_TIER_NAME_VALUES,
            ),
        ];
        for (block, values) in blocks {
            for tier in values.iter().map(|value| Some(*value)).chain([None]) {
                for cross_region in [false, true] {
                    let case = format!("{block} tier {tier:?} crossRegionConfig={cross_region}");
                    let refusal =
                        policy_tier_without_cross_region(&configs(block, tier, cross_region));
                    let refused = tier == Some(TIER_STANDARD) && !cross_region;
                    assert_eq!(
                        refusal.is_some(),
                        refused,
                        "case {case:?}: expected refused={refused}, got {refusal:?}"
                    );
                }
            }
        }
    }

    /// A request configuring no policy at all breaks no rule: there is no tier to hold.
    #[test]
    fn an_unconfigured_policy_set_is_no_violation() {
        let refusal = policy_tier_without_cross_region(&GuardrailPolicyConfigs::default());
        assert!(
            refusal.is_none(),
            "case \"no policy configuration at all\": expected no refusal, got {refusal:?}"
        );
    }
}
