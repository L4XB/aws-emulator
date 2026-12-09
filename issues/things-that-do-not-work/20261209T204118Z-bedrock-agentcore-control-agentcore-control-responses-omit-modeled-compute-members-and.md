Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-code-runtime-invoke-and-command-success
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-code-runtime-invoke-and-command-success bedrock-agentcore-harness-invoke-streams-reply resource-api-key-served-to-workload
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore-control|GetAgentRuntime|2xx->2xx|$.cpuConfigurations
Issue-Key: bedrock-agentcore-control|GetAgentRuntime|2xx->2xx|$.managedComputeConfiguration
Issue-Key: bedrock-agentcore-control|GetAgentRuntime|2xx->2xx|$.metadataConfiguration
Issue-Key: bedrock-agentcore-control|GetAgentRuntime|2xx->2xx|$.platformVersion
Issue-Key: bedrock-agentcore-control|CreateHarness|2xx->2xx|$.harness.maxIterations
Issue-Key: bedrock-agentcore-control|UpdateApiKeyCredentialProvider|2xx->2xx|$.createdTime
Issue-Key: bedrock-agentcore-control|UpdateApiKeyCredentialProvider|2xx->2xx|$.lastUpdatedTime
Issue-Related: 20261209T100707Z-bedrock-agentcore-control-harness-responses-omit-required-members-and-do-not.md
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# AgentCore control responses omit modeled compute members and server-applied defaults (3 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentRuntime

## Description
3 causes on bedrock-agentcore-control, each a response body that does not report configuration the service resolved at create time. Statuses match (200/201).

Cause 1 of 3: GetAgentRuntime omits the runtime's resolved compute configuration.
AWS: Smithy: GetAgentRuntimeResponse models cpuConfigurations (CpuConfigurations, @length max 1), metadataConfiguration (RuntimeMetadataConfiguration) and platformVersion (PlatformVersion, @length 1..128). The recording shows AWS resolving and returning them for a runtime created without naming them: cpuConfigurations [{architecture: 'ARM64'}], metadataConfiguration {requireMMDSV2: true}, platformVersion 'V1', plus managedComputeConfiguration {version: 'V1'} — that last member is present in the recording but NOT in the on-disk model (recorded behavior only). The values are the service's defaults, fixed for a default runtime; the enum/boolean constants above are the defaults themselves, not per-run values.
Emulator: 200 with all four members absent.
Why: a client that reads the runtime's architecture, platform version or IMDSv2 requirement — e.g. to decide which container image to deploy, or to assert a security posture — sees nothing and cannot distinguish "ARM64, MMDSv2 required" from "unspecified".
Fix: agent-runtime state must record the defaults resolved at CreateAgentRuntime, and the GetAgentRuntime response projection must emit them. A related open issue, 20261209T100707Z-bedrock-agentcore-control-response-bodies-omit-modeled-members-and-mis-shape.md, covers other omitted members on other operations and does not carry this replay key.
Traces: bedrock-agentcore-code-runtime-invoke-and-command-success#task#6.

Cause 2 of 3: CreateHarness returns a harness without its server-applied defaults, on a fixture step no filed issue covers.
AWS: Smithy: CreateHarness returns the required Harness structure. The recording shows AWS defaulting allowedTools to ['*'], truncation to strategy 'summarization' with config {summarization: {preserveRecentMessages: 10, summaryRatio: 0.3}}, timeoutSeconds to 3600, model.bedrockModelConfig.apiFormat to 'converse_stream', echoing maxIterations (75 here — the value comes from the request), and naming the managed runtime environment.agentCoreRuntimeEnvironment.agentRuntimeName with the fixed prefix 'harness_' before the harness name.
Emulator: 201 with allowedTools[0], maxIterations, model.bedrockModelConfig.apiFormat, timeoutSeconds and truncation.config absent, truncation.strategy 'none', and agentRuntimeName the bare harness name without the 'harness_' prefix.
Why: an SDK deserializing Harness fails on the absent required members; a client that resolves the managed runtime by name looks up a runtime that does not exist, and one that reads truncation believes context truncation is disabled when the service has it enabled. maxIterations not being echoed means the caller cannot confirm the iteration cap it asked for.
Fix: the harness state must record the server-applied defaults at create time and the Harness projection must emit the full modeled structure (the handler's managed-runtime naming for the prefix). The open issue 20261209T100707Z-bedrock-agentcore-control-harness-responses-omit-required-members-and-do-not.md describes the same root cause on other fixtures but carries neither this fixture step nor the maxIterations key, so this cause is not exercised by its replay pointer.
Traces: bedrock-agentcore-harness-invoke-streams-reply#setup#3.

Cause 3 of 3: UpdateApiKeyCredentialProvider serializes epoch-second timestamps with microsecond precision.
AWS: Smithy: UpdateApiKeyCredentialProviderResponse.createdTime and .lastUpdatedTime are @required and target the prelude shape smithy.api#Timestamp with no @timestampFormat, so restJson1 emits epoch-seconds numbers; the recording shows at most millisecond precision (three fractional digits).
Emulator: 200 with both members as epoch floats carrying seven fractional digits.
Why: a client that round-trips, hashes or compares the timestamp against a stored copy, or parses it with a millisecond-precision date type, sees a value AWS would never emit.
Fix: the UpdateApiKeyCredentialProvider response serializer, via the shared epoch-seconds timestamp encoder (truncate to milliseconds). The open issue 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md states the same rule but lists GetApiKeyCredentialProvider, not Update, so this operation's key is not in its pointer.
Traces: resource-api-key-served-to-workload#task#5.

## Evidence
Replay of simparity-wire-aws-v1:
- GetAgentRuntime 200->200: "$.cpuConfigurations: missing (expected [{'architecture': 'ARM64'}], got None)"; "$.managedComputeConfiguration: missing (expected {'version': 'V1'}, got None)"; "$.metadataConfiguration: missing (expected {'requireMMDSV2': True}, got None)"; "$.platformVersion: missing (expected 'V1', got None)".
- CreateHarness 201->201: "$.harness.allowedTools[0]: missing (expected '*', got None)"; "$.harness.maxIterations: missing (expected 75, got None)"; "$.harness.model.bedrockModelConfig.apiFormat: missing (expected 'converse_stream', got None)"; "$.harness.timeoutSeconds: missing (expected 3600, got None)"; "$.harness.truncation.config: missing (expected {'summarization': {'preserveRecentMessages': 10, 'summaryRatio': 0.3...}}, got None)"; "$.harness.truncation.strategy: value_mismatch (expected 'summarization', got 'none')"; "$.harness.environment.agentCoreRuntimeEnvironment.agentRuntimeName: value_mismatch (expected '<shaped-not-asserted>', got the unprefixed harness name)".
- UpdateApiKeyCredentialProvider 200->200: "$.createdTime: value_mismatch (expected '<shaped-not-asserted>', got 1796848371.8908696)"; "$.lastUpdatedTime: ... got 1796848371.942741".

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-code-runtime-invoke-and-command-success step task#6 (GetAgentRuntime): cpuConfigurations, managedComputeConfiguration, metadataConfiguration and platformVersion are all absent.
3. Replay bedrock-agentcore-harness-invoke-streams-reply step setup#3 (CreateHarness): the returned harness lacks allowedTools/maxIterations/apiFormat/timeoutSeconds/truncation.config, reports truncation.strategy 'none', and the managed runtime name has no 'harness_' prefix.
4. Replay resource-api-key-served-to-workload step task#5 (UpdateApiKeyCredentialProvider): createdTime/lastUpdatedTime carry 7 fractional digits instead of at most 3.
