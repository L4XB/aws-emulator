Issue-Source: trace-sweep-divergence
Issue-Trace: policy-engine-and-policy-timestamps-iso8601-utc
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: policy-engine-and-policy-timestamps-iso8601-utc bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol82d6620a"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol82d6620a"].updatedAt
Issue-Key: bedrock-agentcore-control|CreateGatewayRule|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|GetGatewayRule|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|GetGatewayRule|2xx->2xx|$.updatedAt
Issue-Key: bedrock-agentcore-control|ListGatewayRules|2xx->2xx|$.gatewayRules[*].createdAt
Issue-Key: bedrock-agentcore-control|ListGatewayRules|2xx->2xx|$.gatewayRules[*].updatedAt
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Timestamps modeled @timestampFormat("date-time") are emitted as epoch numbers instead of ISO-8601 strings

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicies

## Description
4 causes. The service model has a dedicated timestamp shape, com.amazonaws.bedrockagentcorecontrol#DateTimestamp, carrying @timestampFormat("date-time"); members that target it must be serialized as ISO-8601 (RFC 3339) UTC strings, not epoch numbers. The emulator serializes them with the same epoch-seconds encoder it uses for plain Timestamp members, so the JSON value changes TYPE from string to number.

Cause 1 of 4: ListPolicies.
AWS: Smithy: Policy.createdAt and Policy.updatedAt are required and target DateTimestamp, which carries @timestampFormat("date-time") — so each is a JSON string such as an ISO-8601 UTC instant. The fixture is named for that contract (policy-engine-and-policy-timestamps-iso8601-utc).
Emulator: 200, but $.policies[name=...].createdAt and .updatedAt are JSON numbers (epoch-seconds floats) rather than ISO-8601 strings.
Why: a generated SDK deserializing Policy fails outright — a number is not accepted where the model declares date-time — so the whole ListPolicies call errors instead of returning policies.
Fix: the ListPolicies response serializer must route DateTimestamp-targeted members through the date-time timestamp encoder rather than the epoch-seconds one.
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6.

Cause 2 of 4: CreateGatewayRule.
AWS: Smithy: CreateGatewayRule output createdAt targets DateTimestamp @timestampFormat("date-time") (GetGatewayRuleResponse.createdAt is required with the same trait), so it is an ISO-8601 string.
Emulator: 202 with $.createdAt as an epoch-seconds float.
Why: as cause 1 — SDK deserialization of the gateway rule fails.
Fix: the CreateGatewayRule response serializer / the shared date-time timestamp encoder.
Traces: bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete#task#11.

Cause 3 of 4: GetGatewayRule.
AWS: Smithy: GetGatewayRuleResponse.createdAt (required) and .updatedAt both target DateTimestamp @timestampFormat("date-time").
Emulator: 200 with $.createdAt and $.updatedAt as epoch-seconds floats.
Fix: the GetGatewayRule response serializer.
Traces: bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete#task#12.

Cause 4 of 4: ListGatewayRules.
AWS: the gateway-rule summaries in the listing carry the same DateTimestamp createdAt/updatedAt members.
Emulator: 200 with $.gatewayRules[0].createdAt and .updatedAt as epoch-seconds floats.
Fix: the ListGatewayRules response serializer.
Traces: bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete#task#13.

Note: the emulator already serializes Harness and GatewayTarget date-time members correctly (no divergence was reported for those), so the defect is per-operation serializer wiring rather than a missing encoder.

## Evidence
Replay of simparity-wire-aws-v1. ListPolicies 200: `$.policies[name="sim2realprobetspol82d6620a"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796810165.914232)` and the same for .updatedAt — the recorded AWS value is an ISO-8601 UTC string, the emulator returns a number. CreateGatewayRule 202: `$.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796810183.5756438)`. GetGatewayRule 200 and ListGatewayRules 200: same on createdAt and updatedAt. Model: com.amazonaws.bedrockagentcorecontrol#DateTimestamp has timestampFormat=date-time and is the target of Policy.createdAt/updatedAt and GetGatewayRuleResponse.createdAt/updatedAt.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay policy-engine-and-policy-timestamps-iso8601-utc step task#6 (ListPolicies) and inspect $.policies[*].createdAt — it is a JSON number.
3. Replay bedrock-agentcore-control-gateway-rule-listing-tracks-create-and-delete steps task#11, task#12 and task#13 and inspect createdAt/updatedAt — all JSON numbers.
4. Compare with the model: those members target DateTimestamp @timestampFormat("date-time").
