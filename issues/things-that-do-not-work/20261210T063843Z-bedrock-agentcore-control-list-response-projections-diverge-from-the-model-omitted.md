Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds memory-timestamps-epoch-seconds-millisecond-precision policy-engine-and-policy-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_0cdd32c60e"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_586cfc7ea3"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem043e3797-ry04va9aqs"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem043e3797-ry04va9aqs"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol12dd1833"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol12dd1833"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 312f32ac503e3420fc86710a95bc6aef31106260

# List response projections diverge from the model: omitted member and mis-serialized timestamps

> _Note: this issue was identified against the code base at commit `312f32ac503e3420fc86710a95bc6aef31106260`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
3 causes, all in bedrock-agentcore-control list-operation response projections. Each list encoder builds its element objects from emulator state without going through the modeled shape, so one element member is dropped entirely and two timestamp members are written in the wrong wire form. Statuses all matched (200), so only the response bodies diverge.

NOTE ON OVERLAP WITH OPEN ISSUES: the replay reports these three clusters as owned by NO issue, because the open issues that describe the same faults carry replay keys built from a previous run's generated resource names/ARNs (e.g. policy-engine name suffix, memory ARN suffix) and therefore do not join to this run's steps. Related open issues to read alongside this one, which do NOT own these steps: 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md (cause 1 here) and 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md (cause 2 here). Cause 3 is a distinct wire-type fault not covered by either.

Cause 1 of 3: ListPolicyEngines omits policyInformationProviderConfiguration on every element of a multi-engine page.
AWS: Smithy: ListPolicyEnginesResponse.policyEngines targets PolicyEngines (list, @length 0..100) whose member is the full PolicyEngine structure; PolicyEngine.policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map with @length(min 0, max 7) keyed by PolicyInformationProviderTemplateId, documented as "The guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider." The recording shows AWS returning the built-in BedrockGuardrails entry on each listed engine, carrying credentialProvider, url, settings and a providerCapabilities map (BedrockGuardrails::PromptAttack, ::ContentFilter, ::SensitiveInformation, each with argumentTypes, outputType and availableMethods). The specific provider url and windowSize in the recording are environment values, not requirements; the requirement is that the map is present with the built-in provider and its capability catalogue.
Emulator: 200 with $.policyEngines[<each>].policyInformationProviderConfiguration absent entirely (reported `missing (expected {'BedrockGuardrails': {...}}, got None)`) on both engines of the page.
Why: a client that enumerates registered guardrail providers and their callable capabilities before authoring a Cedar/Dogwood policy sees none on any listed engine and cannot discover which provider methods it may reference; a list-then-use flow breaks even though per-engine Get would be the only workaround.
Fix: the ListPolicyEngines response projection, and the policy-engine state it reads from (the state must hold the default PIP configuration for the projection to emit).
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 2 of 3: ListMemories serializes element timestamps with sub-millisecond precision.
AWS: Smithy: MemorySummary.createdAt and MemorySummary.updatedAt are @required and target Timestamp with no @timestampFormat, so restJson1 serializes them as epoch-seconds numbers. Recorded behavior only for the digit count: the recording shows AWS emitting at most millisecond precision (three fractional digits) — the fixture is named for exactly that contract (memory-timestamps-epoch-seconds-millisecond-precision).
Emulator: 200 with $.memories[<each>].createdAt and .updatedAt as epoch-seconds floats carrying seven fractional digits (a value of the form <epoch>.<7 digits>), which fails the timestamp shape assertion. The absolute instant is a per-run clock value and is not the finding; the number of fractional digits is.
Why: a client that round-trips, hashes or compares the timestamp, or parses it into a millisecond-precision date type, sees a value AWS would never emit, so equality against a stored copy of the same timestamp fails.
Fix: the shared epoch-seconds timestamp encoder used by the bedrock-agentcore-control response serializers, reached through the ListMemories response projection (truncate to millisecond precision before writing the number).
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3.

Cause 3 of 3: ListPolicies writes date-time timestamps as epoch-seconds numbers instead of ISO-8601 strings.
AWS: Smithy: ListPoliciesResponse.policies targets Policies (list) whose member is Policy; Policy.createdAt and Policy.updatedAt are @required and target com.amazonaws.bedrockagentcorecontrol#DateTimestamp, which carries @timestampFormat("date-time"). Under restJson1 a date-time timestamp is serialized as an RFC 3339 / ISO-8601 UTC string (e.g. of the form YYYY-MM-DDTHH:MM:SS.sssZ), not as a number — the fixture is named for exactly that contract (policy-engine-and-policy-timestamps-iso8601-utc). PolicySummary.createdAt/updatedAt carry the same @timestampFormat date-time, so every policy-shaped projection owes the same form.
Emulator: 200 with $.policies[<each>].createdAt and .updatedAt emitted as bare epoch-seconds JSON numbers (a value of the form <epoch>.<fraction>), i.e. the wrong JSON type for the member, not merely the wrong precision.
Why: this is a type divergence, not a formatting nicety — a generated AWS SDK client deserializing a date-time member expects a string and fails to parse a JSON number, so ListPolicies is unusable from a real client even though the status is 200. Any consumer that sorts or displays the timestamp gets no value at all.
Fix: the ListPolicies response serializer must honour @timestampFormat("date-time") on DateTimestamp members (route them through the date-time encoder rather than the default epoch-seconds encoder); the same defect will exist in every projection of Policy / PolicySummary / PolicyEngine / PolicyEngineSummary, whose createdAt/updatedAt all target DateTimestamp.
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout; all three clusters are `verdict: mismatch` with expected status == actual status (200), so only the body diverges.

Cause 1 — ListPolicyEngines, fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6, expected 200 / actual 200:
  $.policyEngines[name="<engine-a>"].policyInformationProviderConfiguration: missing (expected {'BedrockGuardrails': {'credentialProvider': {'iam': {}}, 'url': 'https://bedrock-runtime.<region>.amazonaws.com', 'settings': {'windowSize': 1024}, 'providerCapabilities': {'BedrockGuardrails::ContentFilter': {...}, 'BedrockGuardrails::SensitiveInformation': {...}, 'BedrockGuardrails::PromptAttack': {...}}}}, got None)
  $.policyEngines[name="<engine-b>"].policyInformationProviderConfiguration: missing, same expectation.
  (The two engine names are per-run generated values; the requirement is that the member is present on every element.)

Cause 2 — ListMemories, fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3, expected 200 / actual 200:
  $.memories[arn="arn:aws:bedrock-agentcore:<region>:<account>:memory/<memory-id>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796884499.7776496)
  $.memories[arn=...].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796884499.7776496)
  The assertion is on the timestamp SHAPE, not the instant: expected epoch seconds with at most 3 fractional digits, got 7.

Cause 3 — ListPolicies, fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6, expected 200 / actual 200:
  $.policies[name="<policy-name>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796884565.660444)
  $.policies[name="<policy-name>"].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796884565.660444)
  Expected an ISO-8601 UTC date-time string (Policy.createdAt/updatedAt -> DateTimestamp, @timestampFormat date-time); got a JSON number.

Model evidence (smithy_query on services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json):
  - PolicyEngines = list<PolicyEngine>; PolicyEngine.policyInformationProviderConfiguration -> PolicyInformationProviderConfigurations (map, @length 0..7).
  - MemorySummary.createdAt/.updatedAt: @required, target Timestamp, NO @timestampFormat (=> epoch seconds).
  - Policies = list<Policy>; Policy.createdAt/.updatedAt: @required, target DateTimestamp with @timestampFormat "date-time"; DateTimestamp itself is timestampFormat date-time.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6 (ListPolicyEngines over a page containing two engines) and inspect each element of $.policyEngines — policyInformationProviderConfiguration is absent on both; AWS returns the BedrockGuardrails provider entry with its providerCapabilities catalogue on each.
3. Cause 2: replay fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3 (ListMemories) and inspect $.memories[*].createdAt / .updatedAt — each is an epoch-seconds float with 7 fractional digits; AWS emits at most 3.
4. Cause 3: replay fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6 (ListPolicies) and inspect $.policies[*].createdAt / .updatedAt — each is a JSON number; AWS emits an ISO-8601 UTC date-time string because the members target DateTimestamp (@timestampFormat date-time).
5. Compare each against the recorded AWS response in the same fixture step. Statuses already match (200), so only the body needs fixing.
