// SPDX-License-Identifier: CC0-1.0

//! The SERVER-APPLIED defaults a created harness is stored with, and the naming of the
//! resources the service manages FOR a harness.
//!
//! `Harness` makes `model`, `systemPrompt`, `tools`, `skills`, `allowedTools`,
//! `truncation` and `environment` `@required` while `CreateHarnessRequest` leaves every
//! one of them optional (`smithy_query(query="shape", shape="Harness,\
//! CreateHarnessRequest")`), so the configuration a response reports is the caller's
//! REQUEST COMPLETED BY the service's own defaults. Those defaults are applied once,
//! here, at the moment the harness is stored: a read projects the stored record
//! ([`HarnessRecord::harness`]), so every operation that reports a harness reports the
//! same completed configuration and no two of them can default a member differently.

use super::*;
// The harness shapes the scaffold's generator declined, which the state root does not
// name because only this module renders them. See `crate::ops::types_local`.
use crate::ops::types_local::harness_types::{
    HarnessBedrockModelConfig, HarnessSummarizationConfiguration,
    HarnessTruncationStrategyConfiguration,
};

/// The fixed text the service puts before a harness's own name when it names a resource
/// it manages FOR that harness — the AgentCore Runtime the harness runs on
/// ([`harness_runtime_environment`]) and the AgentCore Memory it manages for it.
///
/// The caller never names either resource, so the service does, from the one name the
/// caller did supply. `HarnessName` is `^[a-zA-Z][a-zA-Z0-9_]{0,39}$`, so a prefixed name
/// is at most 48 characters and stays inside `AgentRuntimeName`'s 100 and the memory
/// `Name`'s 48 (`smithy_query(query="shape", shape="HarnessName,AgentRuntimeName,Name")`).
pub const HARNESS_MANAGED_RESOURCE_PREFIX: &str = "harness_";

/// The name the service gives a resource it manages for the harness named `harness_name`.
pub fn harness_managed_resource_name(harness_name: &str) -> String {
    format!("{HARNESS_MANAGED_RESOURCE_PREFIX}{harness_name}")
}

/// The AgentCore Runtime environment a harness runs in, for a harness whose id
/// is `harness_id` in `region`.
///
/// The runtime a harness runs on is managed BY the harness: the caller never
/// named it, so the service names it ([`harness_managed_resource_name`]) and mints its
/// identity 1:1 with the harness (the prefixed name, the harness's own id under that
/// name, the runtime ARN form `AgentRuntimeArn` publishes), reported so a caller can tell
/// two harnesses' environments apart and resolve the runtime by the name it carries. The
/// lifecycle configuration falls back to the defaults the model documents
/// ([`effective_lifecycle_configuration`]) and the network configuration to
/// [`NETWORK_MODE_PUBLIC`], the only mode that needs no caller-supplied VPC.
pub fn harness_runtime_environment(
    region: &str,
    harness_id: &str,
    harness_name: &str,
    requested: Option<HarnessEnvironmentProviderRequest>,
) -> HarnessAgentCoreRuntimeEnvironment {
    let requested = requested.map(|provider| match provider {
        HarnessEnvironmentProviderRequest::agentCoreRuntimeEnvironment(environment) => environment,
    });
    let requested = requested.unwrap_or(HarnessAgentCoreRuntimeEnvironmentRequest {
        lifecycle_configuration: None,
        network_configuration: None,
        filesystem_configurations: None,
    });
    // The runtime's id is the harness's own id under the runtime's name, so the id, the
    // name and the ARN a caller resolves the managed runtime by all agree.
    let runtime_id = harness_managed_resource_name(harness_id);
    HarnessAgentCoreRuntimeEnvironment {
        agent_runtime_arn: runtime_arn(region, &runtime_id),
        agent_runtime_name: harness_managed_resource_name(harness_name),
        agent_runtime_id: runtime_id,
        lifecycle_configuration: effective_lifecycle_configuration(
            requested.lifecycle_configuration,
        ),
        network_configuration: requested.network_configuration.unwrap_or(NetworkConfiguration {
            network_mode: NETWORK_MODE_PUBLIC.to_string(),
            network_mode_config: None,
        }),
        filesystem_configurations: requested.filesystem_configurations,
    }
}

/// `HarnessTruncationStrategy` for "summarize the context that falls out of the window".
/// The enum's full value list is `sliding_window | summarization | none`
/// (`smithy_query shape=HarnessTruncationStrategy`).
pub const HARNESS_TRUNCATION_SUMMARIZATION: &str = "summarization";

/// How many of the most recent messages the default truncation configuration keeps out of
/// the summary, and how much of the rest it summarises — the service's own defaults for
/// `HarnessSummarizationConfiguration`'s two members, applied to a harness created
/// without a `truncation` of its own.
pub const DEFAULT_PRESERVE_RECENT_MESSAGES: i32 = 10;
pub const DEFAULT_SUMMARY_RATIO: f32 = 0.3;

/// The truncation configuration to store for a request: the caller's, or — for a harness
/// created without one — the service's default, which summarises the context that no
/// longer fits rather than truncating nothing.
pub fn effective_truncation_configuration(
    requested: Option<HarnessTruncationConfiguration>,
) -> HarnessTruncationConfiguration {
    requested.unwrap_or_else(default_truncation_configuration)
}

/// The `truncation` a harness configured with none is stored with.
fn default_truncation_configuration() -> HarnessTruncationConfiguration {
    HarnessTruncationConfiguration {
        strategy: HARNESS_TRUNCATION_SUMMARIZATION.to_string(),
        config: Some(HarnessTruncationStrategyConfiguration::Summarization(
            HarnessSummarizationConfiguration {
                summary_ratio: Some(DEFAULT_SUMMARY_RATIO),
                preserve_recent_messages: Some(DEFAULT_PRESERVE_RECENT_MESSAGES),
                // The prompt the summariser runs with is the service's own; no member of
                // it is published, so the stored configuration carries none.
                summarization_system_prompt: None,
            },
        )),
    }
}

/// `HarnessAllowedTool` for "every tool this harness has": `allowedTools` "Supports glob
/// patterns such as * for all tools" (`smithy_query doc shape=CreateHarnessRequest
/// member=allowedTools`), and `HarnessAllowedTool`'s pattern
/// `^(\*|@?[^/]+(/[^/]+)?)$` admits it as a whole entry.
pub const HARNESS_ALLOWED_TOOLS_ALL: &str = "*";

/// The allowed-tool list to store for a request: the caller's, or the one entry that
/// allows every tool — "All tools are allowed by default"
/// (`smithy_query doc shape=Harness member=allowedTools`).
pub fn effective_allowed_tools(requested: Option<Vec<String>>) -> Vec<String> {
    requested.unwrap_or_else(|| vec![HARNESS_ALLOWED_TOOLS_ALL.to_string()])
}

/// The longest one invocation of a harness created without a `timeoutSeconds` of its own
/// may run: `timeoutSeconds` is "The maximum duration per invocation"
/// (`smithy_query doc shape=Harness member=timeoutSeconds`), and the service applies this
/// ceiling — one hour — to a harness that names none.
pub const DEFAULT_HARNESS_TIMEOUT_SECONDS: i32 = 3600;

/// The per-invocation timeout to store for a request: the caller's, or the service's
/// default ceiling.
pub fn effective_timeout_seconds(requested: Option<i32>) -> Option<i32> {
    Some(requested.unwrap_or(DEFAULT_HARNESS_TIMEOUT_SECONDS))
}

/// How many turns one invocation of a harness created without a `maxIterations` of its own
/// may take: `maxIterations` is "The maximum number of iterations in the agent loop allowed
/// before exiting per invocation" (`smithy_query doc shape=Harness member=maxIterations`),
/// and the service applies this ceiling to a harness that names none, exactly as it applies
/// [`DEFAULT_HARNESS_TIMEOUT_SECONDS`] to one that names no timeout.
pub const DEFAULT_HARNESS_MAX_ITERATIONS: i32 = 75;

/// The per-invocation iteration cap to store for a request: the caller's, or the service's
/// default ceiling.
pub fn effective_max_iterations(requested: Option<i32>) -> Option<i32> {
    Some(requested.unwrap_or(DEFAULT_HARNESS_MAX_ITERATIONS))
}

/// `HarnessBedrockApiFormat` for the streaming Converse API. The enum's full value list is
/// `converse_stream | responses | chat_completions`
/// (`smithy_query shape=HarnessBedrockApiFormat`), and the streaming one is the format the
/// service calls a Bedrock model with when the configuration names none.
pub const BEDROCK_API_FORMAT_CONVERSE_STREAM: &str = "converse_stream";

/// The model configuration a CREATE stores: the caller's, completed by the defaults the
/// service applies inside it ([`effective_model_configuration`]), or — for a harness created
/// without a `model` at all — the one the service RESOLVES for it
/// ([`default_harness_model`]).
///
/// `model` is `@required` on `Harness` and optional on `CreateHarnessRequest`, so the
/// service resolves one rather than storing a harness whose model configuration names no
/// provider: a union has exactly one member, and a client reading the harness back has to
/// be able to discover which model will run it.
pub fn created_model_configuration(
    requested: Option<HarnessModelConfiguration>,
    region: &str,
) -> HarnessModelConfiguration {
    effective_model_configuration(requested).unwrap_or_else(|| default_harness_model(region))
}

/// The model configuration to store for a request, with the defaults the service applies
/// INSIDE it filled in: a Bedrock model configured without an `apiFormat` is called
/// through [`BEDROCK_API_FORMAT_CONVERSE_STREAM`], so that is what the harness reports.
///
/// The other providers' formats are left exactly as the caller configured them: AWS
/// publishes no default for `HarnessOpenAiApiFormat`, and the Gemini and LiteLLM
/// configurations carry no format member at all
/// (`smithy_query shape=HarnessOpenAiModelConfig,HarnessGeminiModelConfig,\
/// HarnessLiteLlmModelConfig`).
pub fn effective_model_configuration(
    requested: Option<HarnessModelConfiguration>,
) -> Option<HarnessModelConfiguration> {
    Some(match requested? {
        HarnessModelConfiguration::bedrockModelConfig(config) => {
            HarnessModelConfiguration::bedrockModelConfig(HarnessBedrockModelConfig {
                api_format: Some(
                    config
                        .api_format
                        .unwrap_or_else(|| BEDROCK_API_FORMAT_CONVERSE_STREAM.to_string()),
                ),
                ..config
            })
        }
        other => other,
    })
}
