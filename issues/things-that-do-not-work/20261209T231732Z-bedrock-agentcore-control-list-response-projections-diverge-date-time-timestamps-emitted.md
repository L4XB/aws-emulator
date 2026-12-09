Issue-Source: trace-sweep-divergence
Issue-Trace: policy-engine-and-policy-timestamps-iso8601-utc
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: policy-engine-and-policy-timestamps-iso8601-utc memory-timestamps-epoch-seconds-millisecond-precision bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspoladee3985"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspoladee3985"].updatedAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem561e39c2-w8vopt7ouw"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem561e39c2-w8vopt7ouw"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_ffad28ef5e"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_ac8795e414"].policyInformationProviderConfiguration
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: d34f69eddb80721702c5e2265b4cb6565f5188d8

# List response projections diverge: date-time timestamps emitted as epoch floats, epoch timestamps over-precise, provider map omitted

> _Note: this issue was identified against the code base at commit `d34f69eddb80721702c5e2265b4cb6565f5188d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicies

## Description
3 net-new causes, all in bedrock-agentcore-control list-operation response projection: the serializer writes a member in a wire form the model does not declare (causes 1 and 2) or drops a modeled member entirely (cause 3). All three statuses matched (200), so every divergence is body-only.

Cause 1 of 3: ListPolicies serializes Policy.createdAt / Policy.updatedAt as epoch-seconds numbers instead of ISO-8601 date-time strings.
AWS: Smithy: ListPolicies output member `policies` (@required) targets Policies, a list of the full `Policy` structure. `Policy.createdAt` and `Policy.updatedAt` are both @required and target `DateTimestamp` carrying @timestampFormat "date-time" (docs: "The timestamp when the policy was originally created" / "...was last modified"). Under restJson1 a date-time timestamp is serialized as an RFC 3339 / ISO-8601 UTC STRING, not as a number; the fixture is named for exactly that contract (policy-engine-and-policy-timestamps-iso8601-utc). The fixed part of the wire form is the ISO-8601 UTC encoding itself (date, 'T', time, 'Z' designator); the instant it carries is a value taken from the emulator's stored policy record and is not part of the requirement.
Emulator: answers 200 with $.policies[name=...].createdAt and .updatedAt as bare JSON numbers — epoch-seconds floats carrying sub-millisecond fractional digits (a value of the form 1796858093.0618567) — so both members fail their shape assertion.
Why: a client deserializing with the generated SDK expects a date-time string for these members; a number is the wrong JSON type for the modeled shape, so strict deserializers reject the response and lenient ones silently produce a wrong or default instant. Any client that renders, sorts or compares the policy's audit timestamps against a value it previously read from AWS gets a different type and value.
Fix: the ListPolicies response serializer for the Policy shape (and the shared timestamp encoder it calls, which must honour @timestampFormat date-time rather than defaulting to epoch seconds).
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6 (ListPolicies).

Cause 2 of 3: ListMemories serializes MemorySummary.createdAt / .updatedAt with sub-millisecond precision.
AWS: Smithy: ListMemories output member `memories` (@required) targets MemorySummaryList; `MemorySummary.createdAt` and `.updatedAt` are @required and target the prelude shape `Timestamp` with NO @timestampFormat, so restJson1 serializes them as epoch-seconds numbers. Recorded behavior only for the digit count: the recording shows AWS emitting at most millisecond precision (three fractional digits), and the fixture is named for that contract (memory-timestamps-epoch-seconds-millisecond-precision).
Emulator: answers 200 with $.memories[arn=...].createdAt and .updatedAt as epoch-seconds floats carrying seven fractional digits (a value of the form 1796858028.5432882), failing the shape assertion on both members.
Why: a client that round-trips, hashes or equality-compares a memory's timestamp against a stored copy of the same timestamp, or that parses it into a millisecond-precision date type, sees a value AWS would never emit, so the comparison fails and re-serialization is lossy.
Fix: the ListMemories response serializer, via the shared epoch-seconds timestamp encoder (truncate to millisecond precision before writing the number).
Note: the open issue 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md describes the same root serializer for ten other operations, but its ListMemories replay key names a different per-run memory ARN, so this cluster is NOT carried by it and is reported unowned; fixing the shared encoder should close both.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3 (ListMemories).

Cause 3 of 3: ListPolicyEngines omits the modeled policyInformationProviderConfiguration map from every listed engine.
AWS: Smithy: ListPolicyEngines output member `policyEngines` (@required) targets PolicyEngines, a list of the full `PolicyEngine` structure (not a summary shape). `PolicyEngine.policyInformationProviderConfiguration` targets the `PolicyInformationProviderConfigurations` map (@length 0..7, keys matching ^[A-Za-z][A-Za-z0-9_]*$), documented as "The guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider." AWS therefore returns that map on every listed engine, and it always carries at least the built-in provider entry, whose value exposes the provider's endpoint url, its credentialProvider, its settings and its providerCapabilities descriptor (each capability's argumentTypes, outputType and availableMethods). The recorded 200 response carries the populated map for each engine in the page; the concrete engine names and the capability payload are per-run/registry values, not requirements.
Emulator: answers 200 with each element of $.policyEngines missing policyInformationProviderConfiguration entirely (replay reports the key as `missing`, actual None, for every engine in the listing).
Why: a client that enumerates policy engines to discover which guardrail providers and capabilities are registered sees none, so provider-driven code paths (selecting a capability, reading its argument/output types, resolving the provider's credential configuration) take the no-providers branch against an engine that on AWS always exposes the built-in BedrockGuardrails provider.
Fix: the ListPolicyEngines handler's response projection/serializer, which must render the full PolicyEngine shape including the provider-configuration map held in state (with the built-in provider seeded), rather than a summary-only projection.
Note: the open issue 20261209T203305Z-bedrock-agentcore-control-listpolicyengines-omits-the-modeled-policyinformationproviderconfiguration-map-from-every.md describes this same cause, but its replay keys name the previous run's per-run engine names (sim2real_pgsize_a_dd8ecb6c18 / sim2real_pgsize_b_09556f26a9), so this cluster is reported unowned and is filed here with the current replay key.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6 (ListPolicyEngines).

## Evidence
Replay of simparity-wire-aws-v1 (trace set simparity-wire-aws-v1) against the emulator built from this checkout. 729 steps replayed, 91 divergence clusters; these three are the only clusters with no owning open issue and no blocking stub.

Cause 1 — fixture policy-engine-and-policy-timestamps-iso8601-utc, step task#6, ListPolicies. Expected status 200, got 200 (body-only divergence). Replay detail: $.policies[name="..."].createdAt value_mismatch (expected '<shaped-not-asserted>', got 1796858093.0618567) and $.policies[name="..."].updatedAt value_mismatch (expected '<shaped-not-asserted>', got 1796858093.0618567). Expected wire form: an ISO-8601 UTC date-time STRING, per Policy.createdAt/.updatedAt @timestampFormat "date-time". Actual: a JSON number. The specific instant and the engine/policy names are per-run values; the requirement is the JSON type and encoding.

Cause 2 — fixture memory-timestamps-epoch-seconds-millisecond-precision, step task#3, ListMemories. Expected status 200, got 200. Replay detail: $.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/..."].createdAt value_mismatch (expected '<shaped-not-asserted>', got 1796858028.5432882) and the same for .updatedAt. Expected shape: epoch seconds with at most 3 fractional digits; actual: 7 fractional digits. The memory ARN and the instant are per-run values.

Cause 3 — fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds, step task#6, ListPolicyEngines. Expected status 200, got 200. Replay detail: $.policyEngines[name="sim2real_pgsize_a_ffad28ef5e"].policyInformationProviderConfiguration missing (expected a map keyed by provider ID containing the built-in BedrockGuardrails entry with url, credentialProvider, settings and providerCapabilities carrying argumentTypes/outputType/availableMethods; got None), and the same for the second engine in the page (name="sim2real_pgsize_b_ac8795e414"). The engine names and the capability payload are per-run/registry values; the requirement is that the modeled map is present and carries the built-in provider entry.

## Steps to Reproduce
1. Clone this repository and boot the emulator built from the checkout.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1: replay fixture policy-engine-and-policy-timestamps-iso8601-utc and inspect step task#6 (ListPolicies). Each element of $.policies carries createdAt/updatedAt as a JSON number with sub-millisecond fractional digits; the model declares @timestampFormat "date-time" on Policy.createdAt/.updatedAt, so AWS and the recording carry an ISO-8601 UTC string.
4. Cause 2: replay fixture memory-timestamps-epoch-seconds-millisecond-precision and inspect step task#3 (ListMemories). Each element of $.memories carries createdAt/updatedAt as an epoch-seconds float with 7 fractional digits; the recorded AWS response carries at most 3.
5. Cause 3: replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds (it creates two policy engines and lists them) and inspect step task#6 (ListPolicyEngines). Neither element of $.policyEngines has a policyInformationProviderConfiguration key, while the modeled PolicyEngine shape and the recorded response both carry it populated with the built-in BedrockGuardrails provider.
6. All three steps answer the expected 200, so compare response bodies only.
