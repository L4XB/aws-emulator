Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds memory-timestamps-epoch-seconds-millisecond-precision policy-engine-and-policy-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_048f50095c"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_39ac40a991"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmemcc7420a8-8ik8a7q2sq"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmemcc7420a8-8ik8a7q2sq"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspolb149338d"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspolb149338d"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 848570be60eeb13bb48a88256b8b6d180480e71c

# bedrock-agentcore-control list element encoders bypass the modeled element shape (3 causes)

> _Note: this issue was identified against the code base at commit `848570be60eeb13bb48a88256b8b6d180480e71c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
3 causes, all net-new (the replay reports stub_path = "" and owned_by = [] for all three clusters), all in bedrock-agentcore-control list-operation response projections. Each list encoder assembles its element objects out of emulator state instead of projecting the modeled element shape, so one modeled member is dropped entirely and the timestamp members are written in wire forms AWS never emits. Every cluster answered 200 where 200 was expected, so only the response BODY diverges.

OVERLAP WITH OPEN ISSUES (none of them owns these steps; the replay joins none of them to these clusters, because their recorded replay keys were built from a previous run's generated resource names/ARNs - policy-engine name suffixes, memory ARN suffix, policy name - which do not join to this run's steps, and their trace-id lists carry bare fixture ids without the step half). Read alongside, but they do NOT cover these causes: 20261210T140549Z-bedrock-agentcore-control-listpolicyengines-drops-the-provider-map-and-listmemories-listpolicies.md, 20261210T063843Z-bedrock-agentcore-control-list-response-projections-diverge-from-the-model-omitted.md, 20261210T003726Z-bedrock-agentcore-control-list-path-projections-diverge-listpolicyengines-drops-the-provider.md, 20261209T231732Z-bedrock-agentcore-control-list-response-projections-diverge-date-time-timestamps-emitted.md, 20261209T203305Z-bedrock-agentcore-control-listmemories-and-listpolicies-serialize-summary-timestamps-in-the.md, 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md and 20261209T100707Z-bedrock-agentcore-control-timestamps-modeled-timestampformat-date-time-are-emitted-as.md.

Cause 1 of 3: ListPolicyEngines omits policyInformationProviderConfiguration on every element of a multi-engine page. Fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds, step task#6.
AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json): ListPolicyEngines = GET /policy-engines, output member policyEngines is @required and targets PolicyEngines, a list (@length 0..100) whose member is the FULL PolicyEngine structure, not a trimmed summary. PolicyEngine.policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map @length(min 0, max 7) keyed by PolicyInformationProviderTemplateId, documented as "The guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider." The recording shows AWS returning that built-in BedrockGuardrails entry on EACH listed engine, carrying credentialProvider, url, settings and a providerCapabilities catalogue (BedrockGuardrails::ContentFilter, ::SensitiveInformation, ::PromptAttack, each with argumentTypes, outputType and availableMethods). The provider url and the settings values in the recording are environment values and are not the requirement; the requirement is that the member is PRESENT on every element, carrying the built-in provider and its capability catalogue.
Emulator: 200 with the member absent on every engine of the page - reported as "missing (expected {'BedrockGuardrails': {...}}, got None)" for both elements of the page.
Why: a client that enumerates registered guardrail providers and their callable capabilities before authoring a Cedar/Dogwood policy sees none on any listed engine, so it cannot discover which provider methods a policy may reference; a list-then-use flow breaks even though the status is 200.
Fix: the ListPolicyEngines response projection, plus the policy-engine state it reads (the state must hold the default policy-information-provider configuration for the projection to have anything to emit).
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 2 of 3: ListMemories serializes element epoch-seconds timestamps with sub-millisecond precision. Fixture memory-timestamps-epoch-seconds-millisecond-precision, step task#3.
AWS: Smithy: ListMemories output member memories is @required and targets MemorySummaryList; MemorySummary.createdAt and MemorySummary.updatedAt are @required and target smithy.api#Timestamp with NO @timestampFormat, so under restJson1 they are epoch-seconds JSON numbers. Recorded behavior only for the fraction width: the recording asserts the timestamp SHAPE (epoch seconds carrying at most millisecond precision, i.e. no more than three fractional digits) rather than an instant - the contract the fixture is named for.
Emulator: 200 with $.memories[*].createdAt and $.memories[*].updatedAt emitted as epoch-seconds floats carrying seven fractional digits (value of the form <epoch>.<7 digits>), which fails the shape assertion. The absolute instant and the memory ARN suffix are per-run values and are NOT the finding; the fraction width is.
Why: a client that round-trips, hashes or compares the value, or parses it into a millisecond-precision date type, sees a number AWS would never emit, so equality against a stored copy of the same timestamp fails and re-serialized records drift.
Fix: the epoch-seconds timestamp encoder used by this crate's response serializers, reached through the ListMemories response projection - truncate to millisecond precision before writing the number.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3.

Cause 3 of 3: ListPolicies writes @timestampFormat("date-time") members as epoch-seconds numbers instead of ISO-8601 UTC strings. Fixture policy-engine-and-policy-timestamps-iso8601-utc, step task#6.
AWS: Smithy: ListPolicies = GET /policy-engines/{policyEngineId}/policies, output member policies is @required and targets Policies, a list (@length 0..100) whose member is Policy; Policy.createdAt and Policy.updatedAt are @required and target com.amazonaws.bedrockagentcorecontrol#DateTimestamp, a timestamp shape carrying @timestampFormat("date-time"). Under restJson1 a date-time timestamp is serialized as an RFC 3339 / ISO-8601 UTC STRING (YYYY-MM-DDTHH:MM:SS.sssZ), never as a number - the contract the fixture is named for. PolicyEngine.createdAt/.updatedAt target the same DateTimestamp, so every policy-shaped projection owes the same form.
Emulator: 200 with $.policies[*].createdAt and $.policies[*].updatedAt emitted as bare epoch-seconds JSON numbers (value of the form <epoch>.<fraction>) - the wrong JSON TYPE for the member, not merely the wrong precision.
Why: a generated AWS SDK client deserializing a date-time member expects a string and fails to parse a JSON number, so ListPolicies is unusable from a real client despite the 200; any consumer that sorts, diffs or displays the policy timestamps gets no value at all.
Fix: the ListPolicies response serializer must honour @timestampFormat("date-time") on DateTimestamp members, routing them through the date-time encoder rather than the default epoch-seconds encoder.
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up = true, bootstrap_signal = false, 729 steps, score 76.7%). All three clusters are verdict "mismatch" with expected status == actual status (200), so only the body diverges, and all three report stub_path = "" and owned_by = [] (no open issue carries their replay key).

Cause 1 - ListPolicyEngines, fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6, expected 200 / actual 200:
  $.policyEngines[name="<engine-a>"].policyInformationProviderConfiguration: missing (expected {'BedrockGuardrails': {'credentialProvider': {'iam': {}}, 'url': 'https://bedrock-runtime.<region>.amazonaws.com', 'settings': {'windowSize': <n>}, 'providerCapabilities': {'BedrockGuardrails::ContentFilter': {'argumentTypes': [...], 'outputType': {...}, 'availableMethods': {...}}, 'BedrockGuardrails::SensitiveInformation': {...}, 'BedrockGuardrails::PromptAttack': {...}}}}, got None)
  $.policyEngines[name="<engine-b>"].policyInformationProviderConfiguration: missing, same expectation.
  The two engine names and the url/windowSize values are per-run or environment values; the requirement is presence of the member on EVERY element.

Cause 2 - ListMemories, fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3, expected 200 / actual 200:
  $.memories[arn="arn:aws:bedrock-agentcore:<region>:<account>:memory/<memory-id>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796932759.6853113)
  $.memories[arn=...].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796932759.6853113)
  The assertion is on the timestamp shape, not the instant: epoch seconds with at most 3 fractional digits expected, 7 emitted. The instant and the ARN suffix are per-run values.

Cause 3 - ListPolicies, fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6, expected 200 / actual 200:
  $.policies[name="<policy-name>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796932823.218541)
  $.policies[name="<policy-name>"].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796932823.218541)
  An ISO-8601 UTC date-time string was expected (Policy.createdAt/.updatedAt -> DateTimestamp, @timestampFormat "date-time"); a JSON number was emitted.

Model evidence (smithy_query, model_path services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json):
  - ListPolicyEngines: GET /policy-engines, output policyEngines @required -> PolicyEngines (list, @length 0..100) of PolicyEngine; PolicyEngine.policyInformationProviderConfiguration -> PolicyInformationProviderConfigurations (map, @length 0..7, key PolicyInformationProviderTemplateId).
  - ListMemories: POST /memories/, output memories @required -> MemorySummaryList; MemorySummary.createdAt/.updatedAt @required -> smithy.api#Timestamp, no @timestampFormat (epoch seconds).
  - ListPolicies: GET /policy-engines/{policyEngineId}/policies, output policies @required -> Policies (list, @length 0..100) of Policy; Policy.createdAt/.updatedAt @required -> DateTimestamp (timestamp, @timestampFormat "date-time").

## Steps to Reproduce
1. Clone the repository, boot the emulator built from this checkout, and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6 (ListPolicyEngines over a page containing two engines) and inspect each element of $.policyEngines - policyInformationProviderConfiguration is absent on every element; AWS returns the built-in BedrockGuardrails entry with its providerCapabilities catalogue on each one.
3. Cause 2: replay fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3 (ListMemories) and inspect $.memories[*].createdAt / .updatedAt - each is an epoch-seconds float with 7 fractional digits; AWS emits at most 3 (millisecond precision).
4. Cause 3: replay fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6 (ListPolicies) and inspect $.policies[*].createdAt / .updatedAt - each is a JSON number; AWS emits an ISO-8601 UTC date-time string because the members target DateTimestamp (@timestampFormat "date-time").
5. Compare each body against the recorded AWS response in the same fixture step. Statuses already match (200), so only the bodies need fixing; re-replay all three fixture steps (this issue's Issue-Trace/Issue-Step plus both tokens in its trace-id list) to confirm every cause is closed.
