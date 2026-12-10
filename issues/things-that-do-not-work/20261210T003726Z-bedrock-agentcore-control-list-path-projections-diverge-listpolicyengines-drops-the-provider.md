Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds memory-timestamps-epoch-seconds-millisecond-precision policy-engine-and-policy-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_019ff3bbf6"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_e3e780566a"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem54de593a-g1y9fmlcw1"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem54de593a-g1y9fmlcw1"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol50a6b4f3"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol50a6b4f3"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: cc5b21d59ad33c046c8c89129ad30880f4460bda

# List-path projections diverge: ListPolicyEngines drops the provider map, ListMemories and ListPolicies mis-serialize summary timestamps

> _Note: this issue was identified against the code base at commit `cc5b21d59ad33c046c8c89129ad30880f4460bda`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
3 causes, all in bedrock-agentcore-control list-path response projections: the listing serializers render their own private shape of a member instead of the modeled one — one drops a modeled map entirely, two write a timestamp in a shape AWS never emits. All three statuses matched (200), so these are body-shape divergences only.

NOTE ON RELATED OPEN ISSUES: the replay report marks all three clusters as unowned (owned_by empty), so they are filed here. Open issues describing the same classes exist but do not carry these replay keys, because their Issue-Key lines embed per-run generated resource names/ARNs (e.g. $.policyEngines[name="sim2real_pgsize_a_dd8ecb6c18"], $.memories[arn="...memory/sim2realprobetsmem45134be9-367ds7tpbg"]) that change on every replay and therefore never join: 20261209T203305Z-bedrock-agentcore-control-listpolicyengines-omits-the-modeled-policyinformationproviderconfiguration-map-from-every.md, 20261209T203305Z-bedrock-agentcore-control-listmemories-and-listpolicies-serialize-summary-timestamps-in-the.md, 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md (its ListMemories cause key has the same per-run-ARN problem), and 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md (the Get path, not the list path). A fixer should expect these to close together.

Cause 1 of 3: ListPolicyEngines omits the modeled policyInformationProviderConfiguration map from every listed engine.
AWS: Smithy: ListPolicyEngines output member `policyEngines` is @required and targets PolicyEngines, a list of the FULL PolicyEngine structure (length 0..100), not a summary shape. PolicyEngine declares `policyInformationProviderConfiguration` targeting PolicyInformationProviderConfigurations, a map (@length 0..7) whose keys are PolicyInformationProviderTemplateId and whose values are PolicyInformationProviderConfiguration; its documentation reads "The guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider." The recorded 200 response carries that map populated on each engine in the page, with the built-in BedrockGuardrails entry and its url, credentialProvider, settings and providerCapabilities descriptor (per-capability argumentTypes, outputType, availableMethods).
Emulator: answers 200 with each element of $.policyEngines lacking the key entirely — replay reports `policyInformationProviderConfiguration: missing (... got None)` for every engine in the listing.
Why: a client that enumerates engines to discover which guardrail providers and capabilities are registered sees none, so provider-driven code takes the no-providers branch against an engine that on AWS always exposes the built-in provider; the member exists only on the full PolicyEngine shape, so callers cannot recover it from the listing and must do per-engine reads AWS does not require.
Fix: the ListPolicyEngines handler's response projection/serializer — it must render the full PolicyEngine shape, including the provider-configuration map held in state (with the built-in provider seeded), rather than a summary-only projection.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 2 of 3: ListMemories writes MemorySummary createdAt/updatedAt with sub-millisecond precision.
AWS: Smithy: ListMemories output `memories` targets MemorySummaryList of MemorySummary; MemorySummary.createdAt and .updatedAt are @required and target the prelude shape smithy.api#Timestamp with no @timestampFormat, so restJson1 serializes them as epoch-second numbers. AWS emits epoch seconds at millisecond resolution — at most three fractional digits — which is the shape the recording asserts (the fixture is named for exactly that contract: memory-timestamps-epoch-seconds-millisecond-precision). Recorded behavior only for the digit count.
Emulator: answers 200 with $.memories[*].createdAt and .updatedAt as epoch floats carrying seven fractional digits (the raw host-clock float), failing the shape assertion on every member of the page. The integer part is a per-run clock value and is not the requirement; the fractional-digit count is.
Why: a client that parses the member into a millisecond-resolution instant type, or compares it to a timestamp it previously round-tripped, gets a value AWS would never emit, so equality and ordering checks drift by a sub-millisecond remainder.
Fix: the epoch-second timestamp encoder used by the ListMemories response serializer (truncate to millisecond resolution before writing the number).
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3.

Cause 3 of 3: ListPolicies writes policy summary createdAt/updatedAt as epoch numbers instead of ISO-8601 date-time strings.
AWS: Smithy: ListPolicies output `policies` is @required and targets Policies, a list of the Policy structure; Policy.createdAt and Policy.updatedAt are @required and target DateTimestamp, which carries @timestampFormat("date-time"). A date-time member serializes as an RFC 3339 / ISO-8601 UTC STRING, so AWS returns a quoted date-time for both members of every policy in the page (the fixture is named for that contract: policy-engine-and-policy-timestamps-iso8601-utc).
Emulator: answers 200 with $.policies[*].createdAt and .updatedAt as JSON numbers (epoch seconds with microsecond precision), so the member's wire TYPE as well as its precision diverges.
Why: a strict SDK deserializer for a date-time member fails or coerces when handed a number, and anything that displays or re-sends the value as the documented ISO-8601 string cannot do so.
Fix: the Policy serializer on the ListPolicies read path — it must honour @timestampFormat("date-time") from DateTimestamp instead of falling through to the epoch-second default.
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up=true, bootstrap_signal=false, score 76.7%). All three clusters are verdict=mismatch with expected status == actual status, i.e. body shape only.

Cause 1 — fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds, step task#6, ListPolicyEngines, expected 200 / got 200. Detail: $.policyEngines[name="..."].policyInformationProviderConfiguration missing for each of the two engines in the page — expected a map keyed by provider ID containing the built-in BedrockGuardrails entry (url, credentialProvider, settings, providerCapabilities with argumentTypes/outputType/availableMethods), got None. The engine names and the capability payload are per-run/registry values; the requirement is that the modeled map is present and carries the built-in provider.

Cause 2 — fixture memory-timestamps-epoch-seconds-millisecond-precision, step task#3, ListMemories, expected 200 / got 200. Detail: $.memories[arn="..."].createdAt and .updatedAt value_mismatch (expected '<shaped-not-asserted>', got an epoch float with seven fractional digits, of the form 1796862804.3563895). Expected shape: epoch seconds with at most three fractional digits.

Cause 3 — fixture policy-engine-and-policy-timestamps-iso8601-utc, step task#6, ListPolicies, expected 200 / got 200. Detail: $.policies[name="..."].createdAt and .updatedAt value_mismatch (expected '<shaped-not-asserted>', got a JSON number of the form 1796862866.1198642). Expected shape: an ISO-8601 UTC date-time string.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds (it creates two policy engines and lists them) and inspect step task#6 (ListPolicyEngines): no element of $.policyEngines carries a policyInformationProviderConfiguration key, although the modeled PolicyEngine shape and the recorded response both do.
3. Cause 2: replay fixture memory-timestamps-epoch-seconds-millisecond-precision and inspect step task#3 (ListMemories): every $.memories[*].createdAt/.updatedAt has more than three fractional digits.
4. Cause 3: replay fixture policy-engine-and-policy-timestamps-iso8601-utc and inspect step task#6 (ListPolicies): $.policies[*].createdAt/.updatedAt are JSON numbers rather than ISO-8601 UTC date-time strings.
5. Compare each against the recorded AWS response for the same step.
