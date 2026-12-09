Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-list-policy-engines-page-size-bounds
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-list-policy-engines-page-size-bounds bedrock-agentcore-control-policy-engine-summaries-metadata-only bedrock-agentcore-control-policy-summary-id-constraints bedrock-agentcore-control-update-policy-engine-description-bounds
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|4xx->4xx|$.fieldList
Issue-Key: bedrock-agentcore-control|ListPolicyEngines|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListPolicyEngineSummaries|4xx->4xx|$.fieldList
Issue-Key: bedrock-agentcore-control|ListPolicyEngineSummaries|4xx->4xx|$.message
Issue-Related: 20261209T100707Z-bedrock-agentcore-control-identifier-constraint-violations-answer-403-accessdeniedexception-instead-of.md
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Policy surface validation errors use the wrong message template and omit fieldList

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPolicyEngines

## Description
4 causes. The policy-engine / policy operations use a DIFFERENT ValidationException rendering from the rest of the service, and the emulator renders them with the generic one. Two things diverge together in each cause: the message template and the absence of the per-field list.

AWS (shared): Smithy: ValidationException carries message (required), reason (required) and fieldList: ValidationExceptionFieldList. On the policy surface the recording shows the message as "1 validation error detected. Value <qualifier>at '/<member>' failed to satisfy constraint: <constraint sentence>" — note the PERIOD after "detected", the JSON-pointer-style member path with a leading '/', and the inclusive-range phrasing — and shows fieldList populated with one entry {path: '/<member>', message: <the same sentence from "Value" onward>}. Fixed text: "1 validation error detected. Value ", " at '/", "' failed to satisfy constraint: ". Variable parts: the qualifier ("with length <n> " for a length violation, empty for a pattern or range violation), the member path, and the constraint sentence with the limits taken from the model.
Emulator (shared): emits the generic service template "1 validation error detected: Value '<rejected value>' at '<member>' failed to satisfy constraint: Member must have value/length <greater|less> than or equal to <bound>" — colon instead of period, no leading '/', the rejected value interpolated, a one-sided bound instead of the inclusive range — and NO fieldList.
Why (shared): a client that reads fieldList to point a user at the offending field finds nothing and must fall back to parsing a message whose text it does not recognise.
Fix (shared): the policy-surface validation error builder (message template plus population of ValidationException.fieldList) in these operations' validation stage.

Cause 1 of 4: ListPolicyEngines maxResults out of range.
AWS: maxResults is range 1..100; message "1 validation error detected. Value at '/maxResults' failed to satisfy constraint: Member must be between 1 and 100, inclusive" with fieldList [{path: '/maxResults', message: "Value at '/maxResults' failed to satisfy constraint: Member must be between 1 and 100, inclusive"}].
Emulator: 400 with "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" and no fieldList.
Traces: bedrock-agentcore-control-list-policy-engines-page-size-bounds#task#7.

Cause 2 of 4: ListPolicyEngineSummaries maxResults above the ceiling.
AWS: same template and fieldList, inclusive 1..100 phrasing.
Emulator: 400 with "Value '101' at 'maxResults' ... Member must have value less than or equal to 100" and no fieldList.
Traces: bedrock-agentcore-control-policy-engine-summaries-metadata-only#task#6.

Cause 3 of 4: GetPolicySummary policyId over length.
AWS: policyId targets ResourceId @length(12,59); message "1 validation error detected. Value with length 60 at '/policyId' failed to satisfy constraint: Member must have length between 12 and 59, inclusive" with the matching fieldList entry. The length number is taken from the request value.
Emulator: 400 with the whole 60-character id interpolated and the one-sided "Member must have length less than or equal to 59", and no fieldList.
Traces: bedrock-agentcore-control-policy-summary-id-constraints#task#2.

Cause 4 of 4: UpdatePolicyEngine description.optionalValue empty.
AWS: Description is @length(1,4096); message "1 validation error detected. Value with length 0 at '/description/optionalValue' failed to satisfy constraint: Member must have length between 1 and 4096, inclusive" with the matching fieldList entry — note the nested pointer path.
Emulator: 400 with "Value '' at 'description.optionalValue' ... Member must have length greater than or equal to 1" — dotted path instead of a pointer — and no fieldList.
Traces: bedrock-agentcore-control-update-policy-engine-description-bounds#task#3.

## Evidence
Replay of simparity-wire-aws-v1; all four matched on status 400 and diverge in the body. ListPolicyEngines: `$.fieldList: missing (expected [{'path': '/maxResults', 'message': "Value at '/maxResults' failed to satisfy constraint: Member must be between 1 and 100, inclusive"}], got None)` and `$.message: value_mismatch (expected "1 validation error detected. Value at '/maxResults' failed to satisfy constraint: Member must be between 1 and 100, inclusive", got "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1")`. ListPolicyEngineSummaries: same with '101'. GetPolicySummary: `expected "1 validation error detected. Value with length 60 at '/policyId' ... between 12 and 59, inclusive"`, got the value-interpolated one-sided form. UpdatePolicyEngine: `expected "... Value with length 0 at '/description/optionalValue' ... between 1 and 4096, inclusive"`, got "Value '' at 'description.optionalValue' ...". Model: ValidationException has message (required), reason (required) and fieldList: ValidationExceptionFieldList.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-list-policy-engines-page-size-bounds step task#7 (maxResults=0) — the body has no fieldList and the message uses the generic template.
3. Replay bedrock-agentcore-control-policy-engine-summaries-metadata-only task#6, bedrock-agentcore-control-policy-summary-id-constraints task#2 and bedrock-agentcore-control-update-policy-engine-description-bounds task#3 — same two divergences on each.
