Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-advanced-prompt-optimization-jobs-list-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-advanced-prompt-optimization-jobs-list-validation bedrock-ar-result-assets-asset-id-length-bound bedrock-marketplace-model-endpoints-source-filter bedrock-automated-reasoning-policy-import-build-and-test-run bedrock-custom-prompt-router-create-list-delete bedrock-foundation-model-availability-and-agreement-offers bedrock-reasoning-policy-import-build-lifecycle
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAdvancedPromptOptimizationJobs|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|4xx->4xx|$.message
Issue-Key: bedrock|ListMarketplaceModelEndpoints|4xx->4xx|$.message
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|4xx->4xx|$.message
Issue-Key: bedrock|CreatePromptRouter|4xx->4xx|$.message
Issue-Key: bedrock|CreatePromptRouter|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|ListFoundationModelAgreementOffers|4xx->4xx|$.message
Issue-Key: bedrock|DeleteAutomatedReasoningPolicyBuildWorkflow|4xx->4xx|$.message
Issue-Commit: f1d60474c2072b61103f7fea6522ffa00e2e9ff0

# bedrock error responses are emulator-authored: ValidationException messages quote the rejected value and not-found/conflict refusals are reworded

> _Note: this issue was identified against the code base at commit `f1d60474c2072b61103f7fea6522ffa00e2e9ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAdvancedPromptOptimizationJobs

## Description
Seven net-new causes in the bedrock control plane, all of the same family: the refusal is raised at the right moment and (except in cause 5) with the right HTTP status, but the body AWS serves is not reproduced — the emulator writes its own message text, and in one case its own error code. An HTTP status, an error code and an error message are all requirements, so each of these is a defect a client that branches on them sees.

Cause 1 of 7 - ListAdvancedPromptOptimizationJobs, maxResults above the modeled ceiling.
AWS: Smithy ListAdvancedPromptOptimizationJobs.maxResults @range min 1 max 1000, error ValidationException (httpError 400). AWS's framework message for a @range violation is "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>" — fixed text, with the member path and the limit taken from the model; the rejected value is NOT quoted.
Emulator: 400 with "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000" — it interpolates the submitted value before "at '<member>'".
Why: a client or test that matches AWS's constraint-violation text (and anything that treats the message as non-sensitive, value-free diagnostic text) does not match, and the emulator echoes caller input into an error body AWS keeps out of it.
Fix: the shared constraint-violation message formatter used by the bedrock control-plane input validation layer — drop the quoted value from the @range/@length/@pattern templates.
Traces: bedrock-advanced-prompt-optimization-jobs-list-validation#task#1 (cluster also covers task#2, task#3).

Cause 2 of 7 - GetAutomatedReasoningPolicyBuildWorkflowResultAssets, over-long assetId.
AWS: Smithy GetAutomatedReasoningPolicyBuildWorkflowResultAssets.assetId (httpQuery assetId) @length max 36, error ValidationException (400). Message: "1 validation error detected: Value at 'assetId' failed to satisfy constraint: Member must have length less than or equal to 36" — fixed text plus member name and the modeled limit.
Emulator: 400 with "1 validation error detected: Value '0123456789abcdef0123456789abcdef01234' at 'assetId' failed to satisfy constraint: Member must have length less than or equal to 36" — same value-quoting defect on the @length template.
Why: same as cause 1; the length rule is reported in non-AWS wording.
Fix: same constraint-violation formatter (the @length branch).
Traces: bedrock-ar-result-assets-asset-id-length-bound#task#3.

Cause 3 of 7 - ListMarketplaceModelEndpoints, modelSourceEquals failing its pattern.
AWS: Smithy ListMarketplaceModelEndpoints.modelSourceEquals (httpQuery modelSourceIdentifier) @pattern arn:aws:sagemaker:.*:hub-content/SageMakerPublicHub/Model/.*, error ValidationException (400). Message: "1 validation error detected: Value at 'modelSourceEquals' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — fixed text, member name and the modeled pattern; no quoted value.
Emulator: 400 with "1 validation error detected: Value 'arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0' at 'modelSourceEquals' failed to satisfy constraint: Member must satisfy regular expression pattern: .*arn:aws:sagemaker:.*:hub-content/SageMakerPublicHub/Model/.*".
Why: same as cause 1, on the @pattern branch.
Fix: same constraint-violation formatter (the @pattern branch).
Traces: bedrock-marketplace-model-endpoints-source-filter#task#2 (cluster also covers task#3).

Cause 4 of 7 - GetAutomatedReasoningPolicyTestResult for an unknown testCaseId.
AWS: Smithy GetAutomatedReasoningPolicyTestResult errors include ResourceNotFoundException (httpError 404). Recorded behavior: the body's message is "Test case not found for test case id: <testCaseId>" — the fixed text is "Test case not found for test case id: " and the only variable part is the testCaseId taken from the request URI label.
Emulator: 404 with "The TestCase with testCaseId: <testCaseId> and policyArn: <policyArn> does not exist" — emulator-authored sentence that also names the policy ARN AWS does not mention.
Why: a client that surfaces or matches AWS's not-found text gets different prose, and the emulator leaks the resolved policy ARN into a message AWS scopes to the test case.
Fix: the GetAutomatedReasoningPolicyTestResult handler's not-found path in the bedrock control-plane crate.
Traces: bedrock-automated-reasoning-policy-import-build-and-test-run#task#8.

Cause 5 of 7 - CreatePromptRouter on a name that already exists: wrong error code AND wrong message.
AWS: Smithy CreatePromptRouter errors include ConflictException (httpError 400) alongside ValidationException; a duplicate router name is the conflict case, so x-amzn-errortype is ConflictException. Recorded message: "A router named <promptRouterName> already exists: <promptRouterId>." — fixed text "A router named " / " already exists: " / ".", with the name taken from the request and the id of the existing router taken from state.
Emulator: 400 but x-amzn-errortype: ValidationException, message "Failed to create the resource because the prompt router with name <name> already exists."
Why: this is the one cause here that changes the modeled error shape. An SDK client catching ConflictException (or branching on x-amzn-errortype) never sees the conflict and falls through to its validation path, and the message omits the existing router's id AWS hands back for recovery.
Fix: the CreatePromptRouter handler's duplicate-name branch — raise ConflictException and render AWS's message, including the existing router id from state.
Traces: bedrock-custom-prompt-router-create-list-delete#task#4.

Cause 6 of 7 - ListFoundationModelAgreementOffers for a model that has no agreement.
AWS: Smithy ListFoundationModelAgreementOffers errors include ValidationException (400). Recorded message: "Agreement not supported for this model" — entirely fixed text, no variable part.
Emulator: 400 with "The provided model identifier is invalid." — it reports the request as a malformed identifier rather than as a model without agreement support, which is a different diagnosis for a well-formed modelId.
Why: a caller cannot tell "this model has no marketplace agreement" from "you sent a bad model id", so retry/fallback logic keyed on the message takes the wrong branch.
Fix: the ListFoundationModelAgreementOffers handler — separate the unsupported-agreement refusal from identifier validation and use AWS's fixed text.
Traces: bedrock-foundation-model-availability-and-agreement-offers#task#4.

Cause 7 of 7 - DeleteAutomatedReasoningPolicyBuildWorkflow with a stale lastUpdatedAt.
AWS: Smithy DeleteAutomatedReasoningPolicyBuildWorkflow takes a @required lastUpdatedAt (httpQuery updatedAt, @timestampFormat date-time) and declares ConflictException (400) — the parameter is the optimistic-concurrency check. Recorded message: "Conflict with updating workflow status: The lastUpdateTime provided is different from what is currently stored in the table" — entirely fixed text.
Emulator: 400 with "Conflict with deleting Build WorkflowExecution with buildWorkflowId: <id> and policyArn: <arn>" — emulator-authored text that names the workflow id and policy ARN and never states that the supplied lastUpdateTime did not match.
Why: the caller cannot distinguish a concurrency conflict (re-read and retry with the fresh updatedAt) from any other delete conflict.
Fix: the DeleteAutomatedReasoningPolicyBuildWorkflow handler's lastUpdatedAt comparison branch.
Traces: bedrock-reasoning-policy-import-build-lifecycle#task#6.

Related but not covering: open issue 20261209T100707Z-bedrock-agentcore-control-validationexception-messages-quote-the-rejected-value-diverging-from.md reports the same value-quoting template, but for service bedrock-agentcore-control; it does not touch the bedrock control plane. 20261208T011136Z-bedrock-listfoundationmodels-catalog-body-diverges-from-aws-in.md is unrelated (ListFoundationModels body).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (57 fixtures, 362 steps, 63 mismatched).

Cause 1 - bedrock-advanced-prompt-optimization-jobs-list-validation#task#1, ListAdvancedPromptOptimizationJobs, status 400 expected and 400 actual:
  expected $.message = "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"
  actual   $.message = "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"
  (cluster of 3: task#1, task#2, task#3)

Cause 2 - bedrock-ar-result-assets-asset-id-length-bound#task#3, GetAutomatedReasoningPolicyBuildWorkflowResultAssets, 400 -> 400:
  expected "1 validation error detected: Value at 'assetId' failed to satisfy constraint: Member must have length less than or equal to 36"
  actual   "1 validation error detected: Value '0123456789abcdef0123456789abcdef01234' at 'assetId' failed to satisfy constraint: Member must have length less than or equal to 36"

Cause 3 - bedrock-marketplace-model-endpoints-source-filter#task#2, ListMarketplaceModelEndpoints, 400 -> 400:
  expected "1 validation error detected: Value at 'modelSourceEquals' failed to satisfy constraint: Member must satisfy regular expression pattern: .*arn:aws:sagemaker:.*:hub-content/SageMakerPublicHub/Model/.*"
  actual   same sentence with "Value 'arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0' at 'modelSourceEquals'"
  (cluster of 2: task#2, task#3)

Cause 4 - bedrock-automated-reasoning-policy-import-build-and-test-run#task#8, GetAutomatedReasoningPolicyTestResult, 404 -> 404:
  expected $.message = "Test case not found for test case id: ZZZZZZZZZZZZ"
  actual   $.message = "The TestCase with testCaseId: ZZZZZZZZZZZZ and policyArn: arn:aws:bedrock:us-west-2:000000000000:automated-reasoning-policy/0000015ik5cx does not exist"

Cause 5 - bedrock-custom-prompt-router-create-list-delete#task#4, CreatePromptRouter, 400 -> 400:
  expected $.message = "A router named sim2real-probe-bedrock-router-884de080 already exists: 0000012jvale."
  actual   $.message = "Failed to create the resource because the prompt router with name sim2real-probe-bedrock-router-884de080 already exists."
  expected $headers.x-amzn-errortype shape did not match actual "ValidationException" (AWS's conflict error for this operation is ConflictException)

Cause 6 - bedrock-foundation-model-availability-and-agreement-offers#task#4, ListFoundationModelAgreementOffers, 400 -> 400:
  expected $.message = "Agreement not supported for this model"
  actual   $.message = "The provided model identifier is invalid."

Cause 7 - bedrock-reasoning-policy-import-build-lifecycle#task#6, DeleteAutomatedReasoningPolicyBuildWorkflow, 400 -> 400:
  expected $.message = "Conflict with updating workflow status: The lastUpdateTime provided is different from what is currently stored in the table"
  actual   $.message = "Conflict with deleting Build WorkflowExecution with buildWorkflowId: 194b4d2c-fa30-426a-93c3-e5e8a42c2806 and policyArn: arn:aws:bedrock:us-west-2:000000000000:automated-reasoning-policy/00000187c289"

Model citations: Smithy services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice — ListAdvancedPromptOptimizationJobs.maxResults @range 1..1000; GetAutomatedReasoningPolicyBuildWorkflowResultAssets.assetId @length max 36; ListMarketplaceModelEndpoints.modelSourceEquals @pattern arn:aws:sagemaker:.*:hub-content/SageMakerPublicHub/Model/.*; CreatePromptRouter errors ConflictException(400)/ValidationException(400); GetAutomatedReasoningPolicyTestResult errors ResourceNotFoundException(404); DeleteAutomatedReasoningPolicyBuildWorkflow @required lastUpdatedAt (httpQuery updatedAt) + ConflictException(400); ListFoundationModelAgreementOffers errors ValidationException(400).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: GET /advanced-prompt-optimization-jobs?maxResults=1001 — compare $.message with AWS's value-free @range template (fixture bedrock-advanced-prompt-optimization-jobs-list-validation, step task#1).
4. Cause 2: GET /automated-reasoning-policies/{policyArn}/build-workflows/{id}/result-assets?assetType=...&assetId=<37 chars> (fixture bedrock-ar-result-assets-asset-id-length-bound, step task#3).
5. Cause 3: GET /marketplace-model/endpoints?modelSourceIdentifier=arn:aws:bedrock:...:foundation-model/... (fixture bedrock-marketplace-model-endpoints-source-filter, step task#2).
6. Cause 4: GET .../test-cases/ZZZZZZZZZZZZ/test-results on an existing policy+workflow (fixture bedrock-automated-reasoning-policy-import-build-and-test-run, step task#8).
7. Cause 5: POST /prompt-routers twice with the same promptRouterName; inspect the second response's x-amzn-errortype header and message (fixture bedrock-custom-prompt-router-create-list-delete, step task#4).
8. Cause 6: GET /list-foundation-model-agreement-offers/{modelId} for a model with no agreement (fixture bedrock-foundation-model-availability-and-agreement-offers, step task#4).
9. Cause 7: DELETE /automated-reasoning-policies/{policyArn}/build-workflows/{id}?updatedAt=<stale timestamp> (fixture bedrock-reasoning-policy-import-build-lifecycle, step task#6).
