Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-harness-create-ready-and-duplicate-name
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-harness-create-ready-and-duplicate-name bedrock-agentcore-control-harness-version-and-endpoint-lifecycle
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.allowedTools[*]
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.environment.agentCoreRuntimeEnvironment.agentRuntimeName
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.memory
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.model.bedrockModelConfig.apiFormat
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.systemPrompt[*]
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.timeoutSeconds
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.truncation.config
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.truncation.strategy
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.allowedTools[*]
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.environment.agentCoreRuntimeEnvironment.agentRuntimeArn
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.environment.agentCoreRuntimeEnvironment.agentRuntimeId
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.environment.agentCoreRuntimeEnvironment.agentRuntimeName
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.memory
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.model.bedrockModelConfig.apiFormat
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.systemPrompt[*]
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.timeoutSeconds
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.truncation.config
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->2xx|$.harness.truncation.strategy
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.allowedTools[*]
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.environment.agentCoreRuntimeEnvironment.agentRuntimeName
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.memory
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.model.bedrockModelConfig.apiFormat
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.systemPrompt[*]
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.timeoutSeconds
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.truncation.config
Issue-Key: bedrock-agentcore-control|DeleteHarness|2xx->2xx|$.harness.truncation.strategy
Issue-Key: bedrock-agentcore-control|UpdateHarness|2xx->2xx|$.harness.allowedTools[*]
Issue-Key: bedrock-agentcore-control|UpdateHarness|2xx->2xx|$.harness.environment.agentCoreRuntimeEnvironment.agentRuntimeName
Issue-Key: bedrock-agentcore-control|UpdateHarness|2xx->2xx|$.harness.model.bedrockModelConfig.apiFormat
Issue-Key: bedrock-agentcore-control|UpdateHarness|2xx->2xx|$.harness.timeoutSeconds
Issue-Key: bedrock-agentcore-control|UpdateHarness|2xx->2xx|$.harness.truncation.config
Issue-Key: bedrock-agentcore-control|UpdateHarness|2xx->2xx|$.harness.truncation.strategy
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Harness responses omit required members and do not prefix the managed runtime name

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHarness

## Description
8 causes. Every operation that returns a Harness returns an incomplete one: members the model marks REQUIRED are absent, the server-applied defaults are not applied, and the managed AgentCore runtime the harness creates is named without the `harness_` prefix AWS uses. One root cause: the harness state records only the members the request named, so no projection can emit the rest.

AWS (shared, Smithy): the Harness structure marks allowedTools, systemPrompt, tools, skills, truncation, model and environment REQUIRED. allowedTools is documented "All tools are allowed by default"; the recording shows AWS defaulting it to ["*"], truncation to strategy `summarization` with config {summarization: {preserveRecentMessages: 10, summaryRatio: 0.3}}, timeoutSeconds to 3600, model.bedrockModelConfig.apiFormat to `converse_stream`, and memory to the managed/disabled configuration matching the request. The recording also shows environment.agentCoreRuntimeEnvironment.agentRuntimeName being the harness name prefixed with the fixed text `harness_` (the harness name itself is the variable part taken from the request).
Emulator (shared): returns the right status but with allowedTools[0], model.bedrockModelConfig.apiFormat, timeoutSeconds, truncation.config and (where applicable) systemPrompt[0] and memory absent; truncation.strategy is `none` instead of `summarization`; and agentRuntimeName (and the derived agentRuntimeId/agentRuntimeArn) is the bare harness name with no `harness_` prefix.
Why (shared): a generated SDK deserializing Harness fails on the missing required members, so the call errors rather than returning a harness. A client that resolves the managed runtime by name — or by the id/ARN derived from it — looks up a runtime that does not exist under that name, and one that reads truncation sees context truncation disabled when the service has it enabled.
Fix (shared): the harness state must record the server-applied defaults at create time, and the Harness projection shared by Create/Get/Update/DeleteHarness must emit the full modeled structure; the managed-runtime naming belongs in the CreateHarness handler.

Cause 1 of 8: CreateHarness — bedrock-agentcore-control-harness-create-ready-and-duplicate-name#task#3 (201; allowedTools, memory, apiFormat, systemPrompt[0], timeoutSeconds, truncation.config absent; truncation.strategy 'none'; agentRuntimeName unprefixed).
Cause 2 of 8: GetHarness — bedrock-agentcore-control-harness-create-ready-and-duplicate-name#task#4 (200; same omissions, and agentRuntimeId/agentRuntimeArn also carry the unprefixed name).
Cause 3 of 8: DeleteHarness — bedrock-agentcore-control-harness-create-ready-and-duplicate-name#task#6 (200; same omissions in the returned harness).
Cause 4 of 8: CreateHarness — bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#3 (201; same omissions).
Cause 5 of 8: GetHarness — bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#4 (200; same omissions).
Cause 6 of 8: UpdateHarness — bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#5 (200; same omissions, so an update does not repair them either).
Cause 7 of 8: GetHarness — bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#6 (200; same omissions after the update).
Cause 8 of 8: DeleteHarness — bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#14 (200; same omissions).

Traces: the eight fixture#step pairs listed above.

## Evidence
Replay of simparity-wire-aws-v1. CreateHarness 201: `$.harness.allowedTools[0]: missing (expected '*', got None)`; `$.harness.model.bedrockModelConfig.apiFormat: missing (expected 'converse_stream', got None)`; `$.harness.timeoutSeconds: missing (expected 3600, got None)`; `$.harness.truncation.config: missing (expected {'summarization': {'preserveRecentMessages': 10, 'summaryRatio': 0.3...}}, got None)`; `$.harness.truncation.strategy: value_mismatch (expected 'summarization', got 'none')`; `$.harness.memory: missing (expected {'managedMemoryConfiguration': {...}}, got None)`; `$.harness.systemPrompt[0]: missing`; `$.harness.environment.agentCoreRuntimeEnvironment.agentRuntimeName: value_mismatch (expected 'harness_<harnessName>', got '<harnessName>')`. GetHarness 200 adds `agentRuntimeArn`/`agentRuntimeId` mismatches that follow from the unprefixed name. The same cluster repeats on UpdateHarness 200 and DeleteHarness 200 across both harness fixtures. Model: com.amazonaws.bedrockagentcorecontrol#Harness marks allowedTools, systemPrompt, tools, skills, truncation, model and environment required.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-harness-create-ready-and-duplicate-name steps task#3, task#4 and task#6.
3. Replay bedrock-agentcore-control-harness-version-and-endpoint-lifecycle steps task#3, task#4, task#5, task#6 and task#14.
4. In every returned harness, allowedTools / timeoutSeconds / model.bedrockModelConfig.apiFormat / truncation.config are absent, truncation.strategy is 'none', and environment.agentCoreRuntimeEnvironment.agentRuntimeName lacks the 'harness_' prefix.
