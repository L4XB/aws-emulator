Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds bedrock-agentcore-control-policy-engine-and-policy-updates bedrock-agentcore-control-policy-summaries-metadata-listing bedrock-agentcore-control-update-policy-engine-description-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreatePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[*].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_695fd7ed33"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_5a13331273"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|2xx->2xx|$.status
Issue-Key: bedrock-agentcore-control|GetPolicyEngine|2xx->2xx|$.policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|2xx->2xx|$.description
Issue-Key: bedrock-agentcore-control|GetPolicyEngine|2xx->2xx|$.description
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Policy engine responses omit policyInformationProviderConfiguration and drop the updated description

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePolicyEngine

## Description
8 causes. Every policy-engine read and write answer leaves out the policy information provider (PIP) capability catalogue that AWS attaches to a policy engine, and two of them additionally drop the description the caller just set. The shared fault is that the policy-engine state does not hold the PIP configuration (nor the updated description), so no response builder can project it.

Cause 1 of 8: CreatePolicyEngine omits policyInformationProviderConfiguration.
AWS: Smithy: GetPolicyEngineResponse.policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map with @length(min 0, max 7); the recording shows AWS returning the default BedrockGuardrails entry on creation, carrying credentialProvider, url, settings and a providerCapabilities map (BedrockGuardrails::PromptAttack, ::ContentFilter, ::SensitiveInformation, each with argumentTypes, outputType and availableMethods).
Emulator: 202 with $.policyInformationProviderConfiguration absent entirely.
Why: a client that enumerates the available PIP capabilities before authoring a Cedar/Dogwood policy sees none and cannot discover which provider methods it may reference.
Fix: the CreatePolicyEngine handler and the policy-engine state (seed and store the default PIP configuration).
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#setup#1.

Cause 2 of 8: ListPolicyEngines omits it on each element.
AWS: the same map appears on each listed policy engine.
Emulator: 200 with $.policyEngines[0].policyInformationProviderConfiguration absent.
Fix: the ListPolicyEngines response projection.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#5.

Cause 3 of 8: ListPolicyEngines omits it on a multi-engine page.
Emulator: 200 with the member absent on both named engines in the page.
Fix: same projection, exercised over more than one element.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 4 of 8: UpdatePolicyEngine omits it in the update answer.
Emulator: 202 with $.policyInformationProviderConfiguration absent.
Fix: the UpdatePolicyEngine response projection.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#3.

Cause 5 of 8: GetPolicyEngine omits it.
AWS: Smithy: GetPolicyEngine output declares the member explicitly.
Emulator: 200 with the member absent.
Fix: the GetPolicyEngine response projection.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#4.

Cause 6 of 8: UpdatePolicyEngine does not return the description it was given.
AWS: Smithy: GetPolicyEngineResponse.description targets Description @length(1,4096), sensitive; the recording shows the update answer echoing the description supplied in the request.
Emulator: 202 with $.description absent (plus the PIP map absent).
Why: a caller cannot confirm the description was accepted, and a read-after-write shows the engine as having no description.
Fix: the UpdatePolicyEngine handler must persist description into policy-engine state and project it.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#5.

Cause 7 of 8: GetPolicyEngine does not return the description set by a prior update.
Emulator: 200 with $.description absent after a successful UpdatePolicyEngine.
Why: the update is silently lost; the description never becomes readable.
Fix: policy-engine state (description must survive the update) and the GetPolicyEngine projection.
Traces: bedrock-agentcore-control-policy-engine-and-policy-updates#task#6.

Cause 8 of 8: UpdatePolicyEngine omits the PIP map on the description-bounds fixture.
Emulator: 202 with $.policyInformationProviderConfiguration absent.
Fix: as cause 4.
Traces: bedrock-agentcore-control-update-policy-engine-description-bounds#task#7.

## Evidence
Replay of simparity-wire-aws-v1. CreatePolicyEngine 202: `$.policyInformationProviderConfiguration: missing (expected {'BedrockGuardrails': {'credentialProvider': {'iam': {}}, 'url': 'https://bedrock-runtime.<region>.amazonaws.com', 'settings': {'windowSize': 1024}, 'providerCapabilities': {...}}}, got None)`. ListPolicyEngines 200 (single and multi element), GetPolicyEngine 200 and UpdatePolicyEngine 202: the same member missing. UpdatePolicyEngine 202 / GetPolicyEngine 200 on bedrock-agentcore-control-policy-engine-and-policy-updates additionally report `$.description: missing (expected 'Routes tool calls for the billing desk', got None)` — the description the request had just set. Statuses matched throughout (202/200), so only the body diverges. Model: GetPolicyEngine output declares policyInformationProviderConfiguration (PolicyInformationProviderConfigurations map, length 0..7) and description (Description, length 1..4096, sensitive).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-list-policy-engines-page-size-bounds steps setup#1, task#5 and task#6 and inspect policyInformationProviderConfiguration — absent on create and on both listings.
3. Replay bedrock-agentcore-control-policy-engine-and-policy-updates steps task#3 and task#4 — the map is absent; steps task#5 and task#6 — the description just set by UpdatePolicyEngine is absent from both the update answer and the subsequent read.
4. Replay bedrock-agentcore-control-update-policy-engine-description-bounds step task#7 — the map is absent.
