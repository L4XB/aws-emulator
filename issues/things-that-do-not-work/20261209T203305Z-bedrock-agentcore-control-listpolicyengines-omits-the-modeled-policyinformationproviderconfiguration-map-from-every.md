Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_dd8ecb6c18"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_09556f26a9"].policyInformationProviderConfiguration
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# ListPolicyEngines omits the modeled policyInformationProviderConfiguration map from every policy engine

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
Cause 1 of 1: ListPolicyEngines returns policy-engine entries with the policyInformationProviderConfiguration member absent.
AWS: Smithy: ListPolicyEngines output member `policyEngines` (@required) targets PolicyEngines, a list of the full PolicyEngine structure — not PolicyEngineSummary. PolicyEngine declares `policyInformationProviderConfiguration` targeting the PolicyInformationProviderConfigurations map (length 0..7), documented as "The guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider." AWS therefore returns that map on every listed engine, and it always contains at least the built-in provider entry, whose value carries the provider's endpoint url, its credentialProvider, its settings, and its providerCapabilities descriptor (each capability's argumentTypes, outputType and availableMethods). Recorded behavior confirms this: the recorded 200 response carries the populated map for each engine in the page.
Emulator: answers 200 with each policy engine object missing policyInformationProviderConfiguration entirely (replay reports the key as `missing`, actual None, for every engine in the listing).
Why: a client that enumerates policy engines to discover which guardrail providers and capabilities are registered sees none, so provider-driven code paths (choosing a capability, reading its argument/output types, resolving the provider's credential configuration) take the no-providers branch against an engine that on AWS always exposes the built-in BedrockGuardrails provider. Because the member is only present on the full PolicyEngine shape, callers cannot recover it from the listing and must fall back to per-engine reads — behavior AWS does not require.
Fix: the ListPolicyEngines handler's response projection/serializer, which must render the full PolicyEngine shape (including the provider-configuration map held in state, with the built-in provider seeded) rather than a summary-only projection.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 (ListPolicyEngines).

## Evidence
Fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6, ListPolicyEngines; expected status 200 and 200 received, so the divergence is body-only. Replay detail: $.policyEngines[name="..."].policyInformationProviderConfiguration missing for each engine in the page (two engines in this listing) — expected a map keyed by provider ID containing the built-in BedrockGuardrails entry (url, credentialProvider, settings, providerCapabilities with argumentTypes/outputType/availableMethods), got None. The specific engine names and the recorded capability payload are per-run/registry values; the requirement is that the modeled map is present and carries the built-in provider entry.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds; it creates two policy engines and lists them.
3. Inspect step task#6 (ListPolicyEngines) response: each element of $.policyEngines has no policyInformationProviderConfiguration key, while the modeled PolicyEngine shape and the recorded response both carry it.
