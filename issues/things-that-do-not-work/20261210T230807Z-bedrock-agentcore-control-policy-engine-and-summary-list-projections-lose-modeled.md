Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds memory-timestamps-epoch-seconds-millisecond-precision policy-engine-and-policy-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_a_d64e3358c9"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|2xx->2xx|$.policyEngines[name="sim2real_pgsize_b_7bbe553628"].policyInformationProviderConfiguration
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem960f2afc-fahzud1ufr"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem960f2afc-fahzud1ufr"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol102df1ef"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol102df1ef"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: b1f8751e2aa401ed050949543280a8c03c14f82a

# Policy engine and summary list projections lose modeled map and timestamp encodings (3 causes)

> _Note: this issue was identified against the code base at commit `b1f8751e2aa401ed050949543280a8c03c14f82a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
Three net-new divergences on bedrock-agentcore-control, all in the way list operations project a stored resource into its modeled output element: a modeled member is dropped from the projection, and timestamp members are written in the emulator's internal numeric form rather than the form the member's modeled timestamp format requires. The list-path encoder clearly does not go through the same shape-driven serializer the single-resource paths use, so each list element loses whatever the element shape declares. THREE separate causes must be closed before this issue is resolved.

Cause 1 of 4 is not present; there are 3 causes. Enumerated below.

Cause 1 of 3: ListPolicyEngines omits policyInformationProviderConfiguration from every element of policyEngines.
AWS: Smithy: ListPolicyEngines output member policyEngines -> list PolicyEngines whose member is the PolicyEngine structure; PolicyEngine.policyInformationProviderConfiguration targets PolicyInformationProviderConfigurations, a map with @length(min:0, max:7), documented as "The guardrail providers registered on this policy engine, keyed by provider ID, including the built-in BedrockGuardrails provider." Because the built-in provider is always registered, AWS returns the map populated on every policy engine it lists, with the same content GetPolicyEngine/CreatePolicyEngine return for that engine: a BedrockGuardrails key whose value carries credentialProvider, url, settings and a providerCapabilities map (BedrockGuardrails::PromptAttack, ::ContentFilter, ::SensitiveInformation, each with argumentTypes/outputType/availableMethods). Status 200.
Emulator: status 200, but each listed engine has no policyInformationProviderConfiguration key at all ($.policyEngines[name=...].policyInformationProviderConfiguration: missing, expected the BedrockGuardrails map, got None). The same gap reproduces for both engines in the listing.
Why: a client that enumerates engines to discover which guardrail providers and capabilities are registered sees an engine with no providers, so capability discovery and any guardrail wiring driven off the listing silently does nothing; code that indexes the map unconditionally gets a missing-key/None error against the emulator but not against AWS.
Fix: the ListPolicyEngines handler's response projection / the PolicyEngine serializer - the list element must be built from the same PolicyEngine shape (including the provider-configuration map) that the single-engine read returns, not from a reduced summary.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.
Related-but-not-covering: the open issue 20261209T100707Z-bedrock-agentcore-control-policy-engine-responses-omit-policyinformationproviderconfiguration-and-drop-the.md carries the replay keys for CreatePolicyEngine setup#1 and ListPolicyEngines task#5 only; this step is reported with no owner and is not exercised by it.

Cause 2 of 3: ListMemories writes memory summary timestamps as epoch seconds with sub-millisecond precision.
AWS: Smithy: ListMemories output member memories -> MemorySummaryList of MemorySummary; MemorySummary.createdAt and .updatedAt are @required and target smithy.api#Timestamp with no @timestampFormat, so under restJson1 they serialize as epoch-seconds numbers. The fractional precision is recorded behavior only: the recording shows epoch seconds carrying at most millisecond precision (three fractional digits), matching the single-memory reads for the same resource. Status 200.
Emulator: status 200, but both members are emitted with the raw float precision of the emulator's clock - the recorded step shows a value with seven fractional digits where the asserted shape is epoch seconds at millisecond precision ($.memories[arn=...].createdAt and .updatedAt: value_mismatch against the asserted shape).
Why: the extra digits are not an AWS-producible value, so a client that round-trips or compares the listed timestamp against the same memory's timestamp from a differently-rounded path, or that treats the number as a millisecond-resolution instant, gets an instant AWS never emits and comparisons that should be equal are not.
Fix: the ListMemories handler's MemorySummary projection / the service's epoch-seconds timestamp serializer - truncate to millisecond precision in the shared timestamp encoder so the list path matches the single-resource path.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3.
Related-but-not-covering: 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md owns CreateMemory task#1 of that fixture; the ListMemories step is reported unowned.

Cause 3 of 3: ListPolicies writes policy timestamps as epoch numbers instead of ISO-8601 date-time strings.
AWS: Smithy: ListPolicies output member policies -> list Policies of the Policy structure; Policy.createdAt and Policy.updatedAt are @required, target DateTimestamp, and DateTimestamp carries @timestampFormat("date-time"). PolicySummary declares the same format for the same two members. Under restJson1 a date-time timestamp is a JSON string in ISO-8601 / RFC 3339 UTC form (e.g. "<yyyy>-<MM>-<dd>T<HH>:<mm>:<ss>.<SSS>Z"), never a number. Status 200.
Emulator: status 200, but both members are emitted as JSON numbers (epoch seconds with fractional digits), so the value has the wrong JSON type as well as the wrong format ($.policies[name=...].createdAt and .updatedAt: value_mismatch against the asserted date-time shape).
Why: an AWS SDK deserializing a date-time-formatted member expects a string; a number either fails to parse or is coerced, so every client enumerating policies either errors out or gets a wrong instant, and the member is @required so the error is unavoidable.
Fix: the ListPolicies handler's Policy projection / the service's timestamp serializer - honour the target shape's @timestampFormat("date-time") in the list path as the single-policy path must, rather than defaulting every timestamp to epoch seconds.
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6.
Related-but-not-covering: 20261209T100707Z-bedrock-agentcore-control-timestamps-modeled-timestampformat-date-time-are-emitted-as.md and 20261209T203305Z-bedrock-agentcore-control-listmemories-and-listpolicies-serialize-summary-timestamps-in-the.md describe the same family, but neither carries this step's replay key (the replay reports it with no owner), so a fix validated through them would never re-run it.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, score 76.7%).

Cause 1 - ListPolicyEngines, fixture bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#6:
  expected status 200, actual status 200
  $.policyEngines[name="sim2real_pgsize_a_..."].policyInformationProviderConfiguration: missing - expected the BedrockGuardrails provider map {credentialProvider:{iam:{}}, url:<bedrock-runtime endpoint>, settings:{windowSize:<n>}, providerCapabilities:{"BedrockGuardrails::ContentFilter":{...}, "BedrockGuardrails::SensitiveInformation":{...}, "BedrockGuardrails::PromptAttack":{...}}}, got None
  same for $.policyEngines[name="sim2real_pgsize_b_..."].policyInformationProviderConfiguration
  (the engine names/suffixes above are per-run generated values; the requirement is that the map is present and populated for every listed engine)

Cause 2 - ListMemories, fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3:
  expected status 200, actual status 200
  $.memories[arn=...].createdAt: value_mismatch - expected epoch seconds at millisecond precision, got 1796943861.0805838
  $.memories[arn=...].updatedAt: value_mismatch - expected epoch seconds at millisecond precision, got 1796943861.0805838
  (the numeric instant is a per-run clock value; the divergence is the sub-millisecond precision, not the instant)

Cause 3 - ListPolicies, fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6:
  expected status 200, actual status 200
  $.policies[name=...].createdAt: value_mismatch - expected an ISO-8601 UTC date-time string, got the number 1796943925.4842265
  $.policies[name=...].updatedAt: value_mismatch - expected an ISO-8601 UTC date-time string, got the number 1796943925.4842265
  (per-run instant; the divergence is the JSON type and format)

Model basis: PolicyEngine.policyInformationProviderConfiguration -> PolicyInformationProviderConfigurations map @length(0,7); Policy.createdAt/updatedAt @required -> DateTimestamp @timestampFormat("date-time"); MemorySummary.createdAt/updatedAt @required -> smithy.api#Timestamp (restJson1 default epoch-seconds).

## Steps to Reproduce
Cause 1: create two policy engines (CreatePolicyEngine), then call ListPolicyEngines and inspect each element of policyEngines - policyInformationProviderConfiguration is absent, while GetPolicyEngine/CreatePolicyEngine for the same engine is expected to carry the BedrockGuardrails provider map. Replay bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#6.

Cause 2: create a memory (CreateMemory), then call ListMemories and read memories[].createdAt / .updatedAt - the epoch-seconds number carries more than three fractional digits. Replay memory-timestamps-epoch-seconds-millisecond-precision#task#3.

Cause 3: create a policy engine and a policy under it, then call ListPolicies on that engine and read policies[].createdAt / .updatedAt - they are JSON numbers instead of ISO-8601 UTC date-time strings. Replay policy-engine-and-policy-timestamps-iso8601-utc#task#6.

All three are reproduced by replaying the simparity-wire-aws-v1 corpus against the emulator built from this branch.
