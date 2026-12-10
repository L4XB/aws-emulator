Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds memory-timestamps-epoch-seconds-millisecond-precision policy-engine-and-policy-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_07b7028a7c"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_0ea0a9fb16"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem9b166a98-5ywsvbtv8p"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem9b166a98-5ywsvbtv8p"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol810001de"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol810001de"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: bbf06ad09bac5592cea8c18c528269b98a317977

# bedrock-agentcore-control list element encoders bypass the modeled output shape (3 causes)

> _Note: this issue was identified against the code base at commit `bbf06ad09bac5592cea8c18c528269b98a317977`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
3 net-new causes, all in the bedrock-agentcore-control list-operation response encoders. Each list path builds its element objects directly out of emulator state instead of projecting the modeled element structure, so one modeled member is dropped from every element and two timestamp members are written in a wire form AWS never emits. All three clusters answered 200 where 200 was expected, so only the response BODY diverges.

OVERLAP WITH OPEN ISSUES (none of them owns these steps): the replay reports all three clusters with owned_by = [] and stub_path = "". The open issues that describe the same faults carry replay keys built from a PREVIOUS run's generated resource identifiers (policy-engine name suffix, memory ARN suffix, policy name), and those identifiers are regenerated every run, so their keys do not join to this run's steps and the steps go unexercised. Read alongside, but they do NOT cover these causes: 20261210T140549Z-bedrock-agentcore-control-listpolicyengines-drops-the-provider-map-and-listmemories-listpolicies.md, 20261210T063843Z-bedrock-agentcore-control-list-response-projections-diverge-from-the-model-omitted.md, 20261210T003726Z-bedrock-agentcore-control-list-path-projections-diverge-listpolicyengines-drops-the-provider.md, 20261209T231732Z-bedrock-agentcore-control-list-response-projections-diverge-date-time-timestamps-emitted.md, 20261209T203305Z-bedrock-agentcore-control-listmemories-and-listpolicies-serialize-summary-timestamps-in-the.md, 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md and 20261209T100707Z-bedrock-agentcore-control-timestamps-modeled-timestampformat-date-time-are-emitted-as.md.

Cause 1 of 3: ListPolicyEngines omits policyInformationProviderConfiguration on every element of a multi-engine page.
AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json): ListPolicyEngines = GET /policy-engines, output member policyEngines is @required and targets PolicyEngines, a list (@length 0..100) whose member is the FULL PolicyEngine structure (not a summary). PolicyEngine.policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map (@length 0..7, key PolicyInformationProviderTemplateId ^[A-Za-z][A-Za-z0-9_]*$), documented as "The guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider." The recording shows AWS returning the built-in BedrockGuardrails entry on EACH listed engine, carrying credentialProvider, url, settings and a providerCapabilities map (BedrockGuardrails::ContentFilter, ::SensitiveInformation, ::PromptAttack, each with argumentTypes, outputType and availableMethods). The provider url and the settings values in the recording are environment values and are NOT the requirement; the requirement is that the member is present on every listed engine and carries the built-in provider with its capability catalogue.
Emulator: 200 with the member absent entirely on both engines of the page - reported `$.policyEngines[name=...].policyInformationProviderConfiguration: missing (expected {'BedrockGuardrails': {...}}, got None)` for each element.
Why: a client that enumerates the registered guardrail providers and their callable capabilities before authoring a Cedar/Dogwood policy discovers none on any listed engine, so it cannot learn which provider methods its policy may reference; a list-then-use flow breaks despite the 200.
Fix: the ListPolicyEngines response projection, plus the policy-engine state it reads from (state must hold the default policy-information-provider configuration for the projection to have anything to emit).
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 2 of 3: ListMemories serializes MemorySummary createdAt/updatedAt with sub-millisecond precision.
AWS: Smithy: ListMemories = POST /memories/, output member memories @required -> MemorySummaryList of MemorySummary; MemorySummary.createdAt and MemorySummary.updatedAt are @required and target smithy.api#Timestamp with NO @timestampFormat, so under restJson1 they are epoch-seconds JSON numbers. Recorded behavior only for the digit count: the recording asserts the timestamp SHAPE and accepts at most millisecond resolution (three fractional digits), which is the contract the fixture is named for (memory-timestamps-epoch-seconds-millisecond-precision).
Emulator: 200 with $.memories[*].createdAt and .updatedAt emitted as epoch-seconds floats carrying seven fractional digits (the raw host clock, of the form <epoch>.<7 digits>), failing the shape assertion. The absolute instant and the memory ARN suffix are per-run values and are not the finding; the number of fractional digits is.
Why: a client that parses the value into a millisecond-resolution instant type, or compares it to a copy of the same timestamp it round-tripped earlier, sees a number AWS would never emit, so equality and ordering checks drift by a sub-millisecond remainder.
Fix: the epoch-seconds timestamp encoder used by this crate's read-path serializers, reached through the ListMemories response projection - truncate to millisecond resolution before writing the number.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3.

Cause 3 of 3: ListPolicies writes date-time timestamps as epoch-seconds numbers instead of ISO-8601 strings.
AWS: Smithy: ListPolicies = GET /policy-engines/{policyEngineId}/policies, output member policies @required -> Policies, a list (@length 0..100) of Policy; Policy.createdAt and Policy.updatedAt are @required and target com.amazonaws.bedrockagentcorecontrol#DateTimestamp, a timestamp shape carrying @timestampFormat("date-time"). Under restJson1 a date-time timestamp is serialized as an RFC 3339 / ISO-8601 UTC STRING (form YYYY-MM-DDTHH:MM:SS.sssZ), never as a number - the contract the fixture is named for (policy-engine-and-policy-timestamps-iso8601-utc). PolicyEngine.createdAt/.updatedAt target the same DateTimestamp, so every policy-shaped projection owes the same form.
Emulator: 200 with $.policies[*].createdAt and .updatedAt emitted as bare epoch-seconds JSON numbers (form <epoch>.<fraction>) - the wrong JSON TYPE for the member, not merely the wrong precision.
Why: a generated AWS SDK client deserializing a date-time member expects a quoted string and fails to parse a JSON number, so ListPolicies is unusable from a real client despite the 200; anything that displays, sorts or re-sends the documented ISO-8601 value gets nothing usable.
Fix: the ListPolicies response serializer must honour @timestampFormat("date-time") on DateTimestamp members and route them through the date-time encoder instead of falling through to the epoch-seconds default.
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up = true, bootstrap_signal = false, 729 steps, 559 passed). All three clusters are verdict: mismatch with expected status == actual status (200), so only the body diverges; all three report stub_path = "" and owned_by = [], i.e. no open issue carries their replay key.

Cause 1 - ListPolicyEngines, fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6, expected 200 / actual 200:
  $.policyEngines[name="<engine-a>"].policyInformationProviderConfiguration: missing (expected {'BedrockGuardrails': {'credentialProvider': {'iam': {}}, 'url': 'https://bedrock-runtime.<region>.amazonaws.com', 'settings': {'windowSize': 1024}, 'providerCapabilities': {'BedrockGuardrails::ContentFilter': {...}, 'BedrockGuardrails::SensitiveInformation': {...}, 'BedrockGuardrails::PromptAttack': {...}}}}, got None)
  $.policyEngines[name="<engine-b>"].policyInformationProviderConfiguration: missing, same expectation.
  The two engine names, the provider url and the windowSize number are per-run/environment values; the requirement is that the member is present on EVERY element with the built-in provider and its capability catalogue.

Cause 2 - ListMemories, fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3, expected 200 / actual 200:
  $.memories[arn="arn:aws:bedrock-agentcore:<region>:<account>:memory/<memory-id>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796937986.127517)
  $.memories[arn=...].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796937986.127517)
  The assertion is on the timestamp SHAPE, not the instant: epoch seconds with at most 3 fractional digits expected. The recorded instant and the ARN suffix are per-run values.

Cause 3 - ListPolicies, fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6, expected 200 / actual 200:
  $.policies[name="<policy-name>"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796938051.3931613)
  $.policies[name="<policy-name>"].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796938051.3931613)
  Expected an ISO-8601 UTC date-time string (Policy.createdAt/.updatedAt -> DateTimestamp, @timestampFormat "date-time"); got a JSON number. The policy name and the instant are per-run values.

Model evidence (smithy_query, model_path services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json):
  - ListPolicyEngines: GET /policy-engines; output policyEngines @required -> PolicyEngines = list<PolicyEngine> (@length 0..100); PolicyEngine.policyInformationProviderConfiguration -> PolicyInformationProviderConfigurations (map, @length 0..7).
  - ListMemories: POST /memories/; output memories @required -> MemorySummaryList = list<MemorySummary>; MemorySummary.createdAt/.updatedAt @required -> smithy.api#Timestamp, no @timestampFormat (restJson1 default epoch seconds).
  - ListPolicies: GET /policy-engines/{policyEngineId}/policies; output policies @required -> Policies = list<Policy> (@length 0..100); Policy.createdAt/.updatedAt @required -> DateTimestamp, @timestampFormat "date-time".

## Steps to Reproduce
1. Clone the repo, boot the emulator built from this checkout, and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6 (ListPolicyEngines over a page containing two engines) and inspect each element of $.policyEngines - policyInformationProviderConfiguration is absent on both; AWS returns the built-in BedrockGuardrails entry with its providerCapabilities catalogue on each element.
3. Cause 2: replay fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3 (ListMemories) and inspect $.memories[*].createdAt / .updatedAt - each is an epoch-seconds float with 7 fractional digits; AWS emits at most 3.
4. Cause 3: replay fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6 (ListPolicies) and inspect $.policies[*].createdAt / .updatedAt - each is a JSON number; AWS emits an ISO-8601 UTC date-time string because the members target DateTimestamp (@timestampFormat "date-time").
5. Compare each body against the recorded AWS response in the same fixture step. The statuses already match (200), so only the bodies need fixing; re-replay all three fixture steps (this issue's Issue-Trace/Issue-Step plus both Issue-Trace-Ids tokens) to confirm every cause is closed.
