Issue-Source: trace-sweep-divergence
Issue-Trace: workload-access-token-name-constraints
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workload-access-token-name-constraints resource-api-key-provider-name-validation resource-payment-token-request-validation workload-access-token-for-user-id-length-bound workload-token-for-jwt-input-constraints
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetWorkloadAccessToken|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetResourcePaymentToken|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetWorkloadAccessTokenForUserId|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetWorkloadAccessTokenForJWT|4xx->4xx|$.message
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# AgentCore identity validation messages quote the rejected value, diverging from AWS wording (5 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkloadAccessToken

## Description
5 causes, one per bedrock-agentcore identity operation whose ValidationException message is built with the rejected value interpolated into it. AWS words these messages WITHOUT the value. Status (400) and error type (ValidationException) already match; only the message text diverges. The AWS template for this error class is:

  "<n> validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must have length {greater than or equal to <min>|less than or equal to <max>}"

Everything there is fixed text; the variable parts are the error count, the member name (from the request) and the bound (from the model). The emulator instead emits "Value '<rejected value>' at '<memberName>' ...". A sibling issue already filed for the other service, 20261209T100707Z-bedrock-agentcore-control-validationexception-messages-quote-the-rejected-value-diverging-from.md, describes the same fault on bedrock-agentcore-control; it does not carry any of the replay keys below, which are all on bedrock-agentcore.

Cause 1 of 5: GetWorkloadAccessToken, workloadName below the minimum length.
AWS: Smithy: GetWorkloadAccessToken.workloadName is @required, target WorkloadIdentityNameType with @length min 3 max 255; ValidationException is modeled with httpError 400. Recorded message: "1 validation error detected: Value at 'workloadName' failed to satisfy constraint: Member must have length greater than or equal to 3".
Emulator: 400 ValidationException with "1 validation error detected: Value 'ab' at 'workloadName' failed to satisfy constraint: Member must have length greater than or equal to 3" — the rejected value is interpolated after "Value".
Why: a client (or test) that matches on the AWS message text does not match, and the emulator echoes a caller-supplied value into an error string where AWS deliberately does not.
Fix: the shared validation-message formatter used by the bedrock-agentcore identity operations' input validation (drop the value from the "Value at '<member>'" clause).
Traces: workload-access-token-name-constraints#task#1 (cluster also covers task#2 and task#4 of that fixture).

Cause 2 of 5: GetWorkloadAccessTokenForJWT, workloadName below the minimum length.
AWS: Smithy: same WorkloadIdentityNameType @length min 3; message "1 validation error detected: Value at 'workloadName' failed to satisfy constraint: Member must have length greater than or equal to 3".
Emulator: the same message with "Value 'ab' at ...".
Fix: same formatter, reached through the GetWorkloadAccessTokenForJWT validation path.
Traces: workload-token-for-jwt-input-constraints#task#1 (cluster also covers task#2, task#4, task#5).

Cause 3 of 5: GetWorkloadAccessTokenForUserId, userId above the maximum length.
AWS: Smithy: userId is @required, target UserIdType with @length min 1 max 128; message "1 validation error detected: Value at 'userId' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: interpolates the whole 130-character rejected userId after "Value".
Fix: same formatter, via GetWorkloadAccessTokenForUserId validation.
Traces: workload-access-token-for-user-id-length-bound#task#3.

Cause 4 of 5: GetResourceApiKey, resourceCredentialProviderName above the maximum length.
AWS: Smithy: resourceCredentialProviderName is @required, target CredentialProviderName with @length min 1 max 128 and @pattern ^[a-zA-Z0-9\-_]+$; message "1 validation error detected: Value at 'resourceCredentialProviderName' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: interpolates the full over-long provider name.
Fix: same formatter, via GetResourceApiKey validation.
Traces: resource-api-key-provider-name-validation#task#5.

Cause 5 of 5: GetResourcePaymentToken, resourceCredentialProviderName above the maximum length.
AWS: Smithy: same CredentialProviderName @length max 128; message "1 validation error detected: Value at 'resourceCredentialProviderName' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: interpolates the full over-long provider name.
Fix: same formatter, via GetResourcePaymentToken validation.
Traces: resource-payment-token-request-validation#task#5.

## Evidence
Replay of simparity-wire-aws-v1. Every cluster is status 400 -> 400 with x-amzn-errortype matching, and only $.message diverging, e.g.:
- GetWorkloadAccessToken: "$.message: value_mismatch (expected \"1 validation error detected: Value at 'workloadName' failed to satisfy constraint: Member must have length greater than or equal to 3\", got \"1 validation error detected: Value 'ab' at 'workloadName' failed ...\")".
- GetWorkloadAccessTokenForJWT: identical expected/actual pair on workloadName.
- GetWorkloadAccessTokenForUserId: expected "Value at 'userId' ... less than or equal to 128", got "Value 'user-user-...-user' at 'userId' ...".
- GetResourceApiKey / GetResourcePaymentToken: expected "Value at 'resourceCredentialProviderName' ... less than or equal to 128", got the same message with the 130-char provider name quoted.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay workload-access-token-name-constraints step task#1 (GetWorkloadAccessToken with workloadName 'ab'); read $.message — it quotes 'ab'.
3. Replay workload-token-for-jwt-input-constraints#task#1, workload-access-token-for-user-id-length-bound#task#3, resource-api-key-provider-name-validation#task#5 and resource-payment-token-request-validation#task#5.
4. In each, the message contains "Value '<rejected value>' at" where the recorded AWS response has "Value at".
