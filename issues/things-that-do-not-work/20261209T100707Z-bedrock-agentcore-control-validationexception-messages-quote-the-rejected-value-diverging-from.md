Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-evaluator-listing-membership
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-evaluator-listing-membership online-evaluation-config-list-page-size-bounds bedrock-agentcore-control-dataset-description-update-and-listing bedrock-agentcore-control-dataset-draft-examples-add-list-delete dataset-examples-update-input-bounds api-key-credential-provider-update-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListEvaluators|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListOnlineEvaluationConfigs|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateDataset|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteDatasetExamples|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateApiKeyCredentialProvider|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateApiKeyCredentialProvider|4xx->4xx|$.fieldList
Issue-Key: bedrock-agentcore-control|UpdateApiKeyCredentialProvider|4xx->4xx|$.reason
Issue-Related: 20261209T100707Z-bedrock-agentcore-control-identifier-constraint-violations-answer-403-accessdeniedexception-instead-of.md
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# ValidationException messages quote the rejected value, diverging from AWS wording

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEvaluators

## Description
7 causes. The status (400) and the error type (ValidationException) are right in all seven; the MESSAGE text diverges. AWS's message for these constraint classes names the member and the constraint but does NOT interpolate the rejected value; the emulator inserts "Value '<rejected value>' at ...". Two further causes diverge in the enum ordering and in the conditional-required wording/shape. One root cause: the shared constraint-violation message formatter.

AWS (shared): the recorded template is "1 validation error detected: Value at '<member>' failed to satisfy constraint: <constraint sentence>". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: ". Variable parts: the member name taken from the request, and the constraint sentence with the limit taken from the model ("Member must have value less than or equal to <max>", "Member must have value greater than or equal to <min>", "Member must have length less than or equal to <max>", "Member must have length greater than or equal to <min>"). The rejected value is NOT part of the template.
Emulator (shared): "1 validation error detected: Value '<rejected value>' at '<member>' failed to satisfy constraint: <same constraint sentence>" — it adds a "Value '...' " clause.
Why (shared): a client or test that matches on the AWS message (prefix, regexp or equality) does not match, and the emulator leaks the rejected value — which for a length violation is the entire oversized string — into the error surface where AWS does not.
Fix (shared): the service's constraint-violation message formatter (and, for causes 6 and 7, the UpdateApiKeyCredentialProvider validation).

Cause 1 of 7: ListEvaluators maxResults above the ceiling.
AWS: ListEvaluators maxResults is range 1..100; message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Emulator: 400 with "Value '101' at 'maxResults' ...".
Traces: bedrock-agentcore-control-evaluator-listing-membership#task#4.

Cause 2 of 7: ListOnlineEvaluationConfigs maxResults below the floor.
AWS: message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Emulator: 400 with "Value '0' at 'maxResults' ...".
Traces: online-evaluation-config-list-page-size-bounds#task#1.

Cause 3 of 7: UpdateDataset description over length.
AWS: message "1 validation error detected: Value at 'description' failed to satisfy constraint: Member must have length less than or equal to 200".
Emulator: 400 with the entire 201-character description interpolated between "Value '" and "' at 'description'".
Traces: bedrock-agentcore-control-dataset-description-update-and-listing#task#4.

Cause 4 of 7: DeleteDatasetExamples with an empty exampleIds list.
AWS: message "1 validation error detected: Value at 'exampleIds' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: 400 with "Value '0 items' at 'exampleIds' ..." — it renders a collection length as a pseudo-value.
Traces: bedrock-agentcore-control-dataset-draft-examples-add-list-delete#task#9.

Cause 5 of 7: UpdateDatasetExamples with an empty examples list.
AWS: message "1 validation error detected: Value at 'examples' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: 400 with "Value '0 items' at 'examples' ...".
Traces: dataset-examples-update-input-bounds#task#1.

Cause 6 of 7: UpdateApiKeyCredentialProvider enum message lists the allowed values in the wrong order.
AWS: recorded behavior only for the ordering — Smithy declares SecretSourceType values as [MANAGED, EXTERNAL], but the recorded message enumerates them alphabetically: "1 validation error detected: Value at 'apiKeySecretSource' failed to satisfy constraint: Member must satisfy enum value set: [EXTERNAL, MANAGED]".
Emulator: 400 with "... enum value set: [MANAGED, EXTERNAL]" — model declaration order.
Why: equality matching on the AWS message fails.
Fix: the enum-constraint branch of the message formatter must emit the value set in AWS's order.
Traces: api-key-credential-provider-update-validation#task#3.

Cause 7 of 7: UpdateApiKeyCredentialProvider conditional-required error uses the wrong message and adds unrecorded members.
AWS: recorded behavior only — the model has no conditional-required trait for this pair. The recording shows 400 whose body carries only `message` = "ApiKeySecretConfig is required when secret source is EXTERNAL" (all fixed text), with NO `reason` and NO `fieldList`.
Emulator: 400 with message "apiKeySecretConfig: is required when apiKeySecretSource is EXTERNAL", plus reason = 'FieldValidationFailed' and fieldList = [{name: 'apiKeySecretConfig', message: 'is required when apiKeySecretSource is EXTERNAL'}].
Why: a client matching the documented sentence does not match, and the extra per-field structure is absent from the recorded AWS answer for this error.
Fix: the UpdateApiKeyCredentialProvider validation's conditional-required branch (message text and omission of reason/fieldList).
Traces: api-key-credential-provider-update-validation#task#4.

## Evidence
Replay of simparity-wire-aws-v1; all seven clusters matched on status 400 and diverge only in the body. ListEvaluators: `$.message: value_mismatch (expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got "1 validation error detected: Value '101' at 'maxResults' ...")`. ListOnlineEvaluationConfigs: same shape with '0' and the >= 1 sentence. UpdateDataset: same with the full 201-char description interpolated. DeleteDatasetExamples and UpdateDatasetExamples: same with "Value '0 items'". UpdateApiKeyCredentialProvider task#3: `expected "... enum value set: [EXTERNAL, MANAGED]", got "... enum value set: [MANAGED, EXTERNAL]"`. UpdateApiKeyCredentialProvider task#4: `$.message: value_mismatch (expected 'ApiKeySecretConfig is required when secret source is EXTERNAL', got 'apiKeySecretConfig: is required when apiKeySecretSource is EXTERNAL')`, `$.reason: type_mismatch (expected None, got 'FieldValidationFailed')`, `$.fieldList: type_mismatch (expected None, got [{'name': 'apiKeySecretConfig', ...}])`.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-evaluator-listing-membership step task#4 (ListEvaluators maxResults=101) and read $.message — it contains "Value '101' at".
3. Replay online-evaluation-config-list-page-size-bounds task#1, bedrock-agentcore-control-dataset-description-update-and-listing task#4, bedrock-agentcore-control-dataset-draft-examples-add-list-delete task#9 and dataset-examples-update-input-bounds task#1 — each message interpolates the rejected value or "0 items".
4. Replay api-key-credential-provider-update-validation task#3 (enum order) and task#4 (conditional-required message plus unrecorded reason/fieldList).
