// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `invoke_harness` operation.
//!
//! Hand-authored rather than generated: `InvokeHarness`'s output member `stream` targets a
//! `@streaming` union, so the op-stub generator emitted neither the operation nor its
//! shapes (`src/ops/SKIPPED_STUBS.md`). Two groups, as a hand-authored event-stream
//! operation always needs:
//!
//! * the request shape, declared so the framework's own HTTP-binding deserializer fills it
//!   from the `harnessArn` query parameter, the session and tracing headers and the JSON
//!   body, and `constraints::validate` checks it against the model's `@pattern` /
//!   `@length` traits — the request half is validated by the model, not by hand; and
//! * the event structures `InvokeHarnessStreamOutput` carries, with the shapes beneath
//!   them.
//!
//! Member sets, member order, requiredness and targets come from
//! `smithy_query(query="closure", operation="InvokeHarness",
//! model_path="services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/\
//! smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")`, and the
//! derive re-checks each one against that model at compile time.
//!
//! One request member is declared `unsupported`, which means it is not read at all rather
//! than read and dropped: `skills` names a filesystem path, an S3 object or a git
//! repository the agent would FETCH its instructions from, and this emulator reaches none of
//! those, so nothing in a served turn could act on one.
//!
//! `tools` IS read: it is the tools the agent loop may request for this invocation, which
//! the model says override the harness's own
//! (`InvokeHarnessRequest$tools`), and the loop acts on them
//! ([`crate::state::tool_request_for_turn`]). The two nested unions that say how a harness
//! AUTHENTICATES to a gateway or to a remote MCP server (`HarnessGatewayOutboundAuth`,
//! `HarnessRemoteMcpOutboundAuth`) carry members targeting `smithy.api#Unit`, which the
//! vendored codegen cannot type, and no turn composed here opens an outbound connection to
//! either, so those two members are the `unsupported` ones inside the tool configurations
//! below.
//!
//! Each structure is declared exactly once across this service's `types/` modules, and
//! `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json");

/// `InvokeHarnessRequest`. `harnessArn` and `qualifier` are query parameters,
/// `runtimeSessionId` and the tracing members are headers, and the rest is the JSON body.
#[smithy_macros::smithy(
    shape = "com.amazonaws.bedrockagentcore#InvokeHarnessRequest",
    unsupported = ["skills"]
)]
#[derive(Debug, Clone, Default)]
pub struct InvokeHarnessInput {
    pub harness_arn: String,
    pub qualifier: Option<String>,
    pub runtime_session_id: String,
    pub runtime_user_id: Option<String>,
    pub trace_parent: Option<String>,
    pub trace_state: Option<String>,
    pub trace_id: Option<String>,
    pub baggage: Option<String>,
    pub messages: Vec<HarnessMessage>,
    pub model: Option<HarnessModelConfiguration>,
    pub system_prompt: Option<Vec<HarnessSystemContentBlock>>,
    pub tools: Option<Vec<HarnessTool>>,
    pub allowed_tools: Option<Vec<String>>,
    pub max_iterations: Option<i32>,
    pub max_tokens: Option<i32>,
    pub timeout_seconds: Option<i32>,
    pub actor_id: Option<String>,
}

/// `HarnessMessage`: one turn of the conversation the invocation carries.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessMessage")]
#[derive(Debug, Clone)]
pub struct HarnessMessage {
    pub role: String,
    pub content: Vec<HarnessContentBlock>,
}

/// `HarnessContentBlock`: one block of a message — text, a tool request, a tool result, or
/// the model's reasoning.
#[smithy_macros::smithy(union_for = "com.amazonaws.bedrockagentcore#HarnessContentBlock")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessContentBlock {
    Text(String),
    toolUse(HarnessToolUseBlock),
    toolResult(HarnessToolResultBlock),
    reasoningContent(HarnessReasoningContentBlock),
}

/// `HarnessToolUseBlock`: a tool request a previous turn of the conversation carried.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessToolUseBlock")]
#[derive(Debug, Clone, Default)]
pub struct HarnessToolUseBlock {
    pub name: String,
    pub tool_use_id: String,
    pub input: ::aws_smithy_types::Document,
    pub r#type: Option<String>,
    pub server_name: Option<String>,
}

/// `HarnessToolResultBlock`: what a tool invoked for a previous turn produced.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessToolResultBlock")]
#[derive(Debug, Clone)]
pub struct HarnessToolResultBlock {
    pub tool_use_id: String,
    pub content: Vec<HarnessToolResultContentBlock>,
    pub status: Option<String>,
    pub r#type: Option<String>,
}

/// `HarnessToolResultContentBlock`: one block of a tool result, as text or as a document.
#[smithy_macros::smithy(
    union_for = "com.amazonaws.bedrockagentcore#HarnessToolResultContentBlock"
)]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessToolResultContentBlock {
    Text(String),
    Json(::aws_smithy_types::Document),
}

/// `HarnessReasoningContentBlock`: the model's own reasoning, in text or redacted.
#[smithy_macros::smithy(
    union_for = "com.amazonaws.bedrockagentcore#HarnessReasoningContentBlock"
)]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessReasoningContentBlock {
    reasoningText(HarnessReasoningTextBlock),
    redactedContent(Vec<u8>),
}

/// `HarnessReasoningTextBlock`: reasoning text and the signature that verifies it.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessReasoningTextBlock")]
#[derive(Debug, Clone, Default)]
pub struct HarnessReasoningTextBlock {
    pub text: String,
    pub signature: Option<String>,
}

/// `HarnessModelConfiguration`: which model provider the invocation runs its turn against.
#[smithy_macros::smithy(union_for = "com.amazonaws.bedrockagentcore#HarnessModelConfiguration")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessModelConfiguration {
    bedrockModelConfig(HarnessBedrockModelConfig),
    openAiModelConfig(HarnessOpenAiModelConfig),
    geminiModelConfig(HarnessGeminiModelConfig),
    liteLlmModelConfig(HarnessLiteLlmModelConfig),
}

/// `HarnessBedrockModelConfig`: an Amazon Bedrock model and the inference bounds for it.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessBedrockModelConfig")]
#[derive(Debug, Clone, Default)]
pub struct HarnessBedrockModelConfig {
    pub model_id: String,
    pub max_tokens: Option<i32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub api_format: Option<String>,
    pub additional_params: Option<::aws_smithy_types::Document>,
}

/// `HarnessOpenAiModelConfig`: a model served by an OpenAI-compatible API.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessOpenAiModelConfig")]
#[derive(Debug, Clone, Default)]
pub struct HarnessOpenAiModelConfig {
    pub model_id: String,
    pub api_key_arn: String,
    pub api_base: Option<String>,
    pub max_tokens: Option<i32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub api_format: Option<String>,
    pub additional_params: Option<::aws_smithy_types::Document>,
}

/// `HarnessGeminiModelConfig`: a model served by the Gemini API.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessGeminiModelConfig")]
#[derive(Debug, Clone, Default)]
pub struct HarnessGeminiModelConfig {
    pub model_id: String,
    pub api_key_arn: String,
    pub max_tokens: Option<i32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub top_k: Option<i32>,
    pub additional_params: Option<::aws_smithy_types::Document>,
}

/// `HarnessLiteLlmModelConfig`: a model served through a LiteLLM proxy.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessLiteLlmModelConfig")]
#[derive(Debug, Clone, Default)]
pub struct HarnessLiteLlmModelConfig {
    pub model_id: String,
    pub api_key_arn: Option<String>,
    pub api_base: Option<String>,
    pub max_tokens: Option<i32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub additional_params: Option<::aws_smithy_types::Document>,
}

/// `HarnessTool`: one tool the invocation makes available to the agent loop.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessTool")]
#[derive(Debug, Clone, Default)]
pub struct HarnessTool {
    pub r#type: String,
    pub name: Option<String>,
    pub config: Option<HarnessToolConfiguration>,
}

/// `HarnessToolConfiguration`: the configuration the tool's own kind takes.
#[smithy_macros::smithy(union_for = "com.amazonaws.bedrockagentcore#HarnessToolConfiguration")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessToolConfiguration {
    remoteMcp(HarnessRemoteMcpConfig),
    agentCoreBrowser(HarnessAgentCoreBrowserConfig),
    agentCoreGateway(HarnessAgentCoreGatewayConfig),
    inlineFunction(HarnessInlineFunctionConfig),
    agentCoreCodeInterpreter(HarnessAgentCoreCodeInterpreterConfig),
}

/// `HarnessRemoteMcpConfig`: the remote MCP server a tool of that kind is served by.
///
/// `outboundAuth` is not read: it is how a harness would AUTHENTICATE to that server, and a
/// turn composed here opens no connection to it (its union also carries a member targeting
/// `smithy.api#Unit`, which the vendored codegen cannot type).
#[smithy_macros::smithy(
    shape = "com.amazonaws.bedrockagentcore#HarnessRemoteMcpConfig",
    unsupported = ["outboundAuth"]
)]
#[derive(Debug, Clone, Default)]
pub struct HarnessRemoteMcpConfig {
    pub url: String,
    pub headers: Option<std::collections::HashMap<String, String>>,
}

/// `HarnessAgentCoreBrowserConfig`: the browser a tool of that kind is served by, or none
/// for the built-in one.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessAgentCoreBrowserConfig")]
#[derive(Debug, Clone, Default)]
pub struct HarnessAgentCoreBrowserConfig {
    pub browser_arn: Option<String>,
}

/// `HarnessAgentCoreGatewayConfig`: the gateway a tool of that kind is served by.
///
/// `outboundAuth` is not read, for the same reason as on the remote-MCP configuration
/// above.
#[smithy_macros::smithy(
    shape = "com.amazonaws.bedrockagentcore#HarnessAgentCoreGatewayConfig",
    unsupported = ["outboundAuth"]
)]
#[derive(Debug, Clone, Default)]
pub struct HarnessAgentCoreGatewayConfig {
    pub gateway_arn: String,
}

/// `HarnessInlineFunctionConfig`: what an inline-function tool does and the JSON Schema its
/// input takes — the schema a request for that tool instantiates its arguments from.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessInlineFunctionConfig")]
#[derive(Debug, Clone, Default)]
pub struct HarnessInlineFunctionConfig {
    pub description: String,
    pub input_schema: ::aws_smithy_types::Document,
}

/// `HarnessAgentCoreCodeInterpreterConfig`: the code interpreter a tool of that kind is
/// served by, or none for the built-in one.
#[smithy_macros::smithy(
    shape = "com.amazonaws.bedrockagentcore#HarnessAgentCoreCodeInterpreterConfig"
)]
#[derive(Debug, Clone, Default)]
pub struct HarnessAgentCoreCodeInterpreterConfig {
    pub code_interpreter_arn: Option<String>,
}

/// `HarnessSystemContentBlock`: one block of the system prompt the turn is given.
#[smithy_macros::smithy(union_for = "com.amazonaws.bedrockagentcore#HarnessSystemContentBlock")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessSystemContentBlock {
    Text(String),
}

/// The `messageStart` member of `InvokeHarnessStreamOutput`: the role of the message the
/// stream is about to carry.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessMessageStartEvent")]
#[derive(Debug, Clone, Default)]
pub struct HarnessMessageStartEvent {
    pub role: String,
}

/// The `contentBlockDelta` member: one increment of the content block at
/// `contentBlockIndex`.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessContentBlockDeltaEvent")]
#[derive(Debug, Clone)]
pub struct HarnessContentBlockDeltaEvent {
    pub content_block_index: i32,
    pub delta: HarnessContentBlockDelta,
}

/// `HarnessContentBlockDelta`: what one increment carries.
///
/// Three members are declared: the `text` of an assistant message, the `toolUse` input a
/// turn that requests a tool carries ([`crate::state::tool_request_for_turn`]), and the
/// `toolResult` the agent loop itself feeds back for a proposed call that was not carried
/// out ([`crate::state::skipped_tool_result`]). The remaining two are increments of model
/// reasoning and of a tool result's metadata — no reasoning is served and nothing here
/// produces tool-result metadata — so they are not modelled rather than declared and never
/// written.
#[smithy_macros::smithy(
    union_for = "com.amazonaws.bedrockagentcore#HarnessContentBlockDelta",
    unsupported = ["reasoningContent", "toolResultMetadata"]
)]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessContentBlockDelta {
    Text(String),
    toolUse(HarnessToolUseBlockDelta),
    toolResult(Vec<HarnessToolResultBlockDelta>),
}

/// `HarnessToolUseBlockDelta`: one increment of the argument document a tool request
/// carries, as the text the arguments are serialized to.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessToolUseBlockDelta")]
#[derive(Debug, Clone, Default)]
pub struct HarnessToolUseBlockDelta {
    pub input: String,
}

/// `HarnessToolResultBlockDelta`: one increment of a tool result, as text or as a document.
#[smithy_macros::smithy(
    union_for = "com.amazonaws.bedrockagentcore#HarnessToolResultBlockDelta"
)]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessToolResultBlockDelta {
    Text(String),
    Json(::aws_smithy_types::Document),
}

/// The `contentBlockStart` member: the content block at `contentBlockIndex` opens, and
/// what it opens as.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessContentBlockStartEvent")]
#[derive(Debug, Clone)]
pub struct HarnessContentBlockStartEvent {
    pub content_block_index: i32,
    pub start: HarnessContentBlockStart,
}

/// `HarnessContentBlockStart`: which kind of block opened.
///
/// Both members are declared: a block this stream opens is either the tool request a turn
/// of the agent loop made, or the tool RESULT the loop feeds back into the conversation for
/// a proposed call that was not carried out ([`crate::state::skipped_tool_result`]). A
/// result the caller itself produced for a request that stands reaches a harness in the
/// conversation of the next invocation rather than in this stream.
#[smithy_macros::smithy(union_for = "com.amazonaws.bedrockagentcore#HarnessContentBlockStart")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum HarnessContentBlockStart {
    toolUse(HarnessToolUseBlockStart),
    toolResult(HarnessToolResultBlockStart),
}

/// `HarnessToolUseBlockStart`: the id a tool request is issued under and the tool it is
/// for.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessToolUseBlockStart")]
#[derive(Debug, Clone, Default)]
pub struct HarnessToolUseBlockStart {
    pub tool_use_id: String,
    pub name: String,
    pub r#type: Option<String>,
    pub server_name: Option<String>,
}

/// `HarnessToolResultBlockStart`: the id of the tool request this result answers, and how
/// the tool call it answers ended.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessToolResultBlockStart")]
#[derive(Debug, Clone, Default)]
pub struct HarnessToolResultBlockStart {
    pub tool_use_id: String,
    pub status: Option<String>,
}

/// The `hookEvent` member: one decision a lifecycle hook of the harness applied during
/// this invocation ([`crate::state::apply_hooks`]).
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessHookEvent")]
#[derive(Debug, Clone, Default)]
pub struct HarnessHookEvent {
    pub hook_event_id: String,
    pub name: String,
    pub r#type: String,
    pub decision: Option<String>,
    pub reason: Option<String>,
}

/// The `contentBlockStop` member: the content block at `contentBlockIndex` is complete.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessContentBlockStopEvent")]
#[derive(Debug, Clone, Default)]
pub struct HarnessContentBlockStopEvent {
    pub content_block_index: i32,
}

/// The `messageStop` member: the message is complete, and why it ended.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessMessageStopEvent")]
#[derive(Debug, Clone, Default)]
pub struct HarnessMessageStopEvent {
    pub stop_reason: String,
}

/// The `metadata` member: the tokens the invocation used and how long it took.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessMetadataEvent")]
#[derive(Debug, Clone)]
pub struct HarnessMetadataEvent {
    pub usage: HarnessTokenUsage,
    pub metrics: HarnessStreamMetrics,
}

/// `HarnessTokenUsage`: the token counts of the invocation.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessTokenUsage")]
#[derive(Debug, Clone, Default)]
pub struct HarnessTokenUsage {
    pub input_tokens: i32,
    pub output_tokens: i32,
    pub total_tokens: i32,
    pub cache_read_input_tokens: Option<i32>,
    pub cache_write_input_tokens: Option<i32>,
}

/// `HarnessStreamMetrics`: the end-to-end latency of the invocation.
#[smithy_macros::smithy(shape = "com.amazonaws.bedrockagentcore#HarnessStreamMetrics")]
#[derive(Debug, Clone, Default)]
pub struct HarnessStreamMetrics {
    pub latency_ms: i64,
}
