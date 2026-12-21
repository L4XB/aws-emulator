// SPDX-License-Identifier: CC0-1.0

//! The model a harness created WITHOUT one runs: the Bedrock model configuration the
//! service RESOLVES for it, and where the identity in it comes from.
//!
//! `Harness` makes `model` `@required` while `CreateHarnessRequest` leaves it optional
//! (`smithy_query(query="shape", shape="Harness,CreateHarnessRequest")`), so a harness
//! created without one still has to read back with a model configuration — and a union has
//! exactly one member, so the configuration a read reports names exactly one provider. The
//! provider the service resolves is Amazon Bedrock, the one provider a harness needs no
//! credential of the caller's to call: the other three
//! (`HarnessOpenAiModelConfig`, `HarnessGeminiModelConfig`, `HarnessLiteLlmModelConfig`)
//! each make an `apiKeyArn` or a base URL part of their configuration, which no default can
//! supply.
//!
//! WHERE THE IDENTITY COMES FROM. The `modelId` is not a string this crate invents: it is
//! read out of the catalog of the service that OWNS models, Amazon Bedrock's own control
//! plane, through the same published catalog its `GetInferenceProfile` and
//! `ListInferenceProfiles` answer from — so the model a defaulted harness reports is one a
//! caller can resolve, in the Region the harness was created in, and a model the catalog
//! stops publishing cannot go on being defaulted here. Nothing is written to that service's
//! store and nothing leaves this process: the catalog is published data, the same for every
//! account.

use ::service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state as bedrock_catalog;

use crate::ops::types_local::harness_types::{HarnessBedrockModelConfig, HarnessModelConfiguration};

use super::BEDROCK_API_FORMAT_CONVERSE_STREAM;

/// The base model a harness created without a `model` of its own is run with: Anthropic's
/// Claude Sonnet 4.5, the general-purpose agent-loop model of the catalog's Claude Sonnet
/// line. Named as a BASE model id, which is what the published cross-region inference
/// profile over it is keyed by
/// (`service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::cross_region_profile_id`).
pub const DEFAULT_HARNESS_BEDROCK_MODEL: &str = "anthropic.claude-sonnet-4-5-20250929-v1:0";

/// The model configuration a harness created without one is STORED with: a Bedrock model
/// configuration naming the model the service resolves for it in `region`, called through
/// the format a Bedrock model configured without an `apiFormat` is called through
/// ([`BEDROCK_API_FORMAT_CONVERSE_STREAM`]) — so a defaulted configuration and one the
/// caller supplied without a format report the same format.
///
/// Every other member of the configuration is one the CALLER tunes
/// (`maxTokens`, `temperature`, `topP`, `additionalParams`): the service defaults none of
/// them, so a defaulted model reports the model and the format alone.
pub fn default_harness_model(region: &str) -> HarnessModelConfiguration {
    HarnessModelConfiguration::bedrockModelConfig(HarnessBedrockModelConfig {
        model_id: default_bedrock_model_id(region),
        api_format: Some(BEDROCK_API_FORMAT_CONVERSE_STREAM.to_string()),
        ..HarnessBedrockModelConfig::default()
    })
}

/// The `modelId` a defaulted harness names in `region`.
///
/// The cross-region inference profile Amazon Bedrock publishes over
/// [`DEFAULT_HARNESS_BEDROCK_MODEL`] in that Region, while that profile is one the catalog
/// publishes as `ACTIVE`; otherwise the base model's own id, which is what
/// `GetFoundationModel` resolves there — the honest answer in a Region that publishes no
/// cross-region profile over that model, where naming some OTHER model's profile would run
/// the harness on a model nobody asked for.
fn default_bedrock_model_id(region: &str) -> String {
    active_profile_over(region, DEFAULT_HARNESS_BEDROCK_MODEL)
        .unwrap_or_else(|| DEFAULT_HARNESS_BEDROCK_MODEL.to_string())
}

/// The `inferenceProfileId` of the cross-region profile published over `model_id` in
/// `region`, while the catalog publishes it as `ACTIVE`.
///
/// Resolved through the owning service's own read of its published catalog
/// (`published_inference_profile`), which is the function `GetInferenceProfile` answers a
/// published profile from, so an id this returns is one that call resolves.
fn active_profile_over(region: &str, model_id: &str) -> Option<String> {
    let id = bedrock_catalog::cross_region_profile_id(region, model_id)?;
    let published = bedrock_catalog::published_inference_profile(&id, region)?;
    (published.status == bedrock_catalog::INFERENCE_PROFILE_ACTIVE).then_some(id)
}

#[cfg(test)]
mod tests {
    //! What the resolved default has to be true of, read off the OWNING service's published
    //! catalog rather than written out here. The end-to-end half — that a harness created
    //! without a model reads back with exactly this configuration — is
    //! `tests/all/harness_server_applied_defaults.rs`.

    use super::*;

    /// RULE: in every Region the catalog publishes a profile over the default model in, the
    /// id a defaulted harness names is a profile that Region publishes as `ACTIVE` — so a
    /// client reading the harness back can resolve the model that will run it; where it
    /// publishes none, the id is the base model's own.
    #[test]
    fn the_defaulted_model_is_a_profile_the_catalog_publishes_as_active() {
        // (case, Region) — one Region of each geography the catalog cuts its published
        // profiles along, and one Region it publishes none in.
        let rows: [(&str, &str); 4] = [
            ("a US Region", "us-west-2"),
            ("an EU Region", "eu-central-1"),
            ("an APAC Region", "ap-northeast-1"),
            ("a Region of no published geography", "sa-east-1"),
        ];
        for (case, region) in rows {
            let id = default_bedrock_model_id(region);
            let published = bedrock_catalog::published_inference_profile(&id, region);
            if published.is_none() {
                assert_eq!(
                    id, DEFAULT_HARNESS_BEDROCK_MODEL,
                    "case {case:?}: with no profile published over it there, expected the base \
                     model id {DEFAULT_HARNESS_BEDROCK_MODEL:?}, got {id:?}"
                );
                assert!(
                    bedrock_catalog::system_defined_inference_profiles(region).is_empty(),
                    "case {case:?}: expected a Region that publishes no profile at all, and \
                     {id:?} resolves to none while others are published there"
                );
                continue;
            }
            let status = published.as_ref().map(|profile| profile.status.as_str());
            assert_eq!(
                status,
                Some(bedrock_catalog::INFERENCE_PROFILE_ACTIVE),
                "case {case:?}: expected {id:?} to be published as an ACTIVE inference \
                 profile, got {status:?}"
            );
        }
    }

    /// RULE: the defaulted configuration names exactly the Bedrock member, and reports the
    /// format a Bedrock model with no `apiFormat` of its own is called through.
    #[test]
    fn the_defaulted_configuration_is_the_bedrock_member() {
        let case = "a harness created without a model";
        let HarnessModelConfiguration::bedrockModelConfig(config) = default_harness_model("us-west-2")
        else {
            panic!("case {case:?}: expected the bedrockModelConfig member of the union");
        };
        assert!(
            !config.model_id.is_empty(),
            "case {case:?}: expected a model id, got {:?}",
            config.model_id
        );
        assert_eq!(
            config.api_format.as_deref(),
            Some(BEDROCK_API_FORMAT_CONVERSE_STREAM),
            "case {case:?}: expected the default api format, got {:?}",
            config.api_format
        );
        for (member, absent) in [
            ("maxTokens", config.max_tokens.is_none()),
            ("temperature", config.temperature.is_none()),
            ("topP", config.top_p.is_none()),
            ("additionalParams", config.additional_params.is_none()),
        ] {
            assert!(
                absent,
                "case {case:?}: the service defaults no {member}, expected it absent"
            );
        }
    }
}
