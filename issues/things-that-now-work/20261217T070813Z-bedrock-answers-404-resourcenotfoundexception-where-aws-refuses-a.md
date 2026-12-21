Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-export-reasoning-policy-arn-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-export-reasoning-policy-arn-length-bound bedrock-export-reasoning-policy-arn-version-pattern bedrock-get-guardrail-identifier-length-edge bedrock-reasoning-test-case-delete-id-and-arn-pattern bedrock-reasoning-test-case-list-arn-and-token-pattern bedrock-update-reasoning-policy-unknown-partition-arn prompt-router-delete-arn-length-edge prompt-router-get-arn-length-edge
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|status
Issue-Key: bedrock|GetGuardrail|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|GetGuardrail|4xx->4xx|status
Issue-Key: bedrock|DeleteAutomatedReasoningPolicyTestCase|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|DeleteAutomatedReasoningPolicyTestCase|4xx->4xx|status
Issue-Key: bedrock|ListAutomatedReasoningPolicyTestCases|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|ListAutomatedReasoningPolicyTestCases|4xx->4xx|status
Issue-Key: bedrock|UpdateAutomatedReasoningPolicy|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|UpdateAutomatedReasoningPolicy|4xx->4xx|status
Issue-Key: bedrock|DeletePromptRouter|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|DeletePromptRouter|4xx->4xx|status
Issue-Key: bedrock|GetPromptRouter|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|GetPromptRouter|4xx->4xx|status
Issue-Related: 20261217T070813Z-bedrock-identifier-refusal-text-diverges-for-export-trusted.md
Issue-Related: 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md
Issue-Related: 20261217T070813Z-bedrock-validationexception-messages-echo-the-rejected-value-where.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock answers 404 ResourceNotFoundException where AWS refuses a malformed identifier with 400

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGuardrail

## Description
An identifier AWS considers malformed is refused BEFORE lookup: 400 ValidationException, x-amzn-errortype ValidationException, with the operation's fixed refusal sentence. The emulator instead takes the identifier to its state store, finds nothing, and answers 404 ResourceNotFoundException with a not-found sentence. Both the status and the error class are requirements (Smithy classifies ValidationException @httpError 400 and ResourceNotFoundException @httpError 404 on every one of these operations), so a client's retry/branch logic takes the wrong path. 7 net-new causes; each quotes the status, error code and message that diverge.

Cause 1 of 7: ExportAutomatedReasoningPolicyVersion — malformed/foreign-region policyArn
AWS: 400, ValidationException, message "The provided ARN is invalid for the service region".
Emulator: 404, x-amzn-errortype ResourceNotFoundException, message "Policy does not exist".
Why: a caller that distinguishes "you sent a bad ARN" (do not retry, fix the request) from "no such policy" (may be a race) is told the wrong thing.
Fix: ExportAutomatedReasoningPolicyVersion's handler — validate/admit the ARN before the state lookup.
Traces: bedrock-export-reasoning-policy-arn-length-bound#task#1 (cluster of 5 steps, also bedrock-export-reasoning-policy-arn-version-pattern#task#1).

Cause 2 of 7: GetGuardrail — over-long guardrailIdentifier
AWS: 400, ValidationException, "The provided ARN is invalid.".
Emulator: 404, ResourceNotFoundException, "This guardrail does not exist.".
Why / Fix: as cause 1, in GetGuardrail's identifier parsing.
Traces: bedrock-get-guardrail-identifier-length-edge#task#2 (cluster of 2 steps).

Cause 3 of 7: DeleteAutomatedReasoningPolicyTestCase — policyArn carrying a version suffix
AWS: 400, ValidationException, message "PolicyArn: +<the policy ARN as sent> should not contain version." — fixed text "PolicyArn: +" and " should not contain version.", with the ARN taken from the request.
Emulator: 404, ResourceNotFoundException, "Policy does not exist".
Why / Fix: as cause 1 — reject a versioned policyArn in the operation's input validation.
Traces: bedrock-reasoning-test-case-delete-id-and-arn-pattern#task#3.

Cause 4 of 7: ListAutomatedReasoningPolicyTestCases — policyArn carrying a version suffix
AWS: 400, ValidationException, "PolicyArn: +<the policy ARN as sent> should not contain version.".
Emulator: 404, ResourceNotFoundException, "Policy does not exist".
Why / Fix: as cause 3.
Traces: bedrock-reasoning-test-case-list-arn-and-token-pattern#task#3.

Cause 5 of 7: UpdateAutomatedReasoningPolicy — ARN in an unknown partition
AWS: 400, ValidationException, "The provided ARN is invalid.".
Emulator: 404, ResourceNotFoundException, "Policy was not found".
Why / Fix: as cause 1.
Traces: bedrock-update-reasoning-policy-unknown-partition-arn#task#3.

Cause 6 of 7: DeletePromptRouter — over-long promptRouterArn
AWS: 400, ValidationException, "The provided smart router identifier is invalid.".
Emulator: 404, ResourceNotFoundException, "Cannot find prompt router <the ARN as sent>".
Why / Fix: as cause 1, in DeletePromptRouter's identifier validation.
Traces: prompt-router-delete-arn-length-edge#task#2.

Cause 7 of 7: GetPromptRouter — over-long promptRouterArn
AWS: 400, ValidationException, "The provided smart router identifier is invalid.".
Emulator: 404, ResourceNotFoundException, "Cannot find prompt router <the ARN as sent>".
Why / Fix: as cause 6, in GetPromptRouter.
Traces: prompt-router-get-arn-length-edge#task#2.

## Evidence
Replay of simparity-wire-aws-v1, 7 mismatch clusters each reporting a status divergence plus $.message and $headers.x-amzn-errortype. bedrock-export-reasoning-policy-arn-length-bound#task#1: status expected 400, got 404; expected 'The provided ARN is invalid for the service region', got 'Policy does not exist'; errortype 'ResourceNotFoundException'. bedrock-get-guardrail-identifier-length-edge#task#2: expected 400 / 'The provided ARN is invalid.', got 404 / 'This guardrail does not exist.'. bedrock-reasoning-test-case-delete-id-and-arn-pattern#task#3 and bedrock-reasoning-test-case-list-arn-and-token-pattern#task#3: expected 400 / 'PolicyArn: +arn:...:automated-reasoning-policy/<id>:1 should not contain version.', got 404 / 'Policy does not exist'. bedrock-update-reasoning-policy-unknown-partition-arn#task#3: expected 400 / 'The provided ARN is invalid.', got 404 / 'Policy was not found'. prompt-router-get-arn-length-edge#task#2 and prompt-router-delete-arn-length-edge#task#2: expected 400 / 'The provided smart router identifier is invalid.', got 404 / 'Cannot find prompt router <arn>'.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay each listed fixture step, e.g. prompt-router-get-arn-length-edge task#2 (GetPromptRouter with an over-long prompt-router ARN) or bedrock-reasoning-test-case-list-arn-and-token-pattern task#3 (ListAutomatedReasoningPolicyTestCases with a versioned policyArn). 3. Observe HTTP 404 with x-amzn-errortype ResourceNotFoundException where the recording has HTTP 400 ValidationException.
