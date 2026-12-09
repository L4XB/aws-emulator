Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-configuration-bundle-get-input-validation
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-configuration-bundle-get-input-validation bedrock-agentcore-control-configuration-bundle-version-get-input-validation bedrock-agentcore-control-configuration-bundle-versions-list-input-validation bedrock-agentcore-control-policy-engine-summary-id-constraints bedrock-agentcore-control-policy-summary-id-constraints bedrock-agentcore-control-update-policy-engine-description-bounds dataset-examples-update-input-bounds payment-connector-get-id-pattern-refusals
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetConfigurationBundle|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetConfigurationBundle|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetConfigurationBundle|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetConfigurationBundleVersion|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetConfigurationBundleVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetConfigurationBundleVersion|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|ListConfigurationBundleVersions|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|ListConfigurationBundleVersions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|ListConfigurationBundleVersions|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetPolicyEngineSummary|4xx->4xx|$.fieldList
Issue-Key: bedrock-agentcore-control|GetPolicyEngineSummary|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetPolicyEngineSummary|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetPolicyEngineSummary|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetPolicySummary|4xx->4xx|$.fieldList
Issue-Key: bedrock-agentcore-control|GetPolicySummary|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetPolicySummary|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetPolicySummary|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|4xx->4xx|$.fieldList
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|UpdatePolicyEngine|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|UpdateDatasetExamples|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateDatasetExamples|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|UpdateDatasetExamples|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetPaymentConnector|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetPaymentConnector|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetPaymentConnector|4xx->4xx|status
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Identifier constraint violations answer 403 AccessDeniedException instead of 400 ValidationException

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationBundle

## Description
8 causes. A path identifier that violates its modeled @pattern or @length is supposed to be rejected by input validation BEFORE any authorization decision. The emulator skips that validation, synthesizes a resource ARN from the malformed identifier, fails its authorization check against that ARN and answers 403 AccessDeniedException. One root cause: the request pipeline runs the authorization stage before (or instead of) httpLabel constraint validation.

AWS (shared): every one of these operations models ValidationException @httpError(400) alongside AccessDeniedException @httpError(403), and the recording shows AWS answering 400 with a message of the form "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" (or the length/range variant). The fixed text is "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the variable parts are the member name and the pattern taken from the model.
Emulator (shared): 403 with x-amzn-errortype AccessDeniedException and a message of the form "User: arn:aws:iam::<account>:user/emulator is not authorized to perform: bedrock-agentcore:<Operation> on resource: arn:aws:bedrock-agentcore:<region>:<account>:<type>/<the malformed id> because no identity-based policy allows the bedrock-agentcore:<Operation> action".
Why (shared): a client that distinguishes a client-side input bug (400, fix the request) from a permissions problem (403, fix the IAM policy) is sent down the wrong path entirely — it retries after granting permissions it already has, and the malformed identifier is never surfaced. SDK retry/classification logic also treats the two differently.
Fix (shared): the request-validation stage for httpLabel-bound identifiers must run before the authorization stage in each listed operation's handler.

Cause 1 of 8: GetConfigurationBundle — bundleId must match [a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10} (Smithy: GetConfigurationBundleRequest.bundleId, httpLabel, required). Expected 400 ValidationException; got 403 AccessDeniedException. Trace: bedrock-agentcore-control-configuration-bundle-get-input-validation#task#2.
Cause 2 of 8: GetConfigurationBundleVersion — same bundleId pattern. Expected 400; got 403. Trace: bedrock-agentcore-control-configuration-bundle-version-get-input-validation#task#3.
Cause 3 of 8: ListConfigurationBundleVersions — same bundleId pattern. Expected 400; got 403. Trace: bedrock-agentcore-control-configuration-bundle-versions-list-input-validation#task#4.
Cause 4 of 8: GetPolicyEngineSummary — policyEngineId targets ResourceId @length(12,59); the recorded 400 carries both the message "1 validation error detected. Value with length 10 at '/policyEngineId' failed to satisfy constraint: Member must have length between 12 and 59, inclusive" and a fieldList entry {path: '/policyEngineId', message: <same sentence>}. Got 403 AccessDeniedException with no fieldList. Trace: bedrock-agentcore-control-policy-engine-summary-id-constraints#task#2.
Cause 5 of 8: GetPolicySummary — policyEngineId must match ^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$; recorded 400 with that pattern in the message and in fieldList. Got 403. Trace: bedrock-agentcore-control-policy-summary-id-constraints#task#3.
Cause 6 of 8: UpdatePolicyEngine — same policyEngineId pattern; recorded 400 with message and fieldList. Got 403. Trace: bedrock-agentcore-control-update-policy-engine-description-bounds#task#5.
Cause 7 of 8: UpdateDatasetExamples — datasetId must match [a-zA-Z0-9_-]{1,110} (Smithy: DatasetId, httpLabel, required); recorded 400 naming that pattern. Got 403. Trace: dataset-examples-update-input-bounds#task#2.
Cause 8 of 8: GetPaymentConnector — paymentManagerId targets PaymentManagerId @length(12,211) @pattern(^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$); the recorded 400 message quotes the offending value and the pattern. Got 403. Trace: payment-connector-get-id-pattern-refusals#task#1.

## Evidence
Replay of simparity-wire-aws-v1; every cluster reports `status: expected 400, got 403` with `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'AccessDeniedException')`. Representative: GetConfigurationBundle — expected message "1 validation error detected: Value at 'bundleId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}", got "User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: bedrock-agentcore:GetConfigurationBundle on resource: arn:aws:bedrock-agentcore:us-west-2:000000000000:configuration-bundle/sim2realnosuffix because no identity-based policy allows the bedrock-agentcore:GetConfigurationBundle action". GetPolicyEngineSummary, GetPolicySummary and UpdatePolicyEngine additionally report `$.fieldList: missing (expected [{'path': '/policyEngineId', 'message': ...}], got None)`. All eight operations model ValidationException @httpError(400).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay each of the eight fixture#step pairs listed in the causes — each sends a path identifier that violates the member's modeled pattern or length.
3. Observe HTTP 403 with x-amzn-errortype AccessDeniedException and an IAM-style message, where the recording has HTTP 400 with x-amzn-errortype ValidationException and a "1 validation error detected" message naming the member and its constraint.
