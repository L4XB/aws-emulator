Issue-Source: trace-sweep-divergence
Issue-Trace: runtime-session-stopped-after-invocation
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: runtime-session-stopped-after-invocation system-prompt-recommendation-from-inline-session memory-sessions-listed-and-records-retrieved bedrock-agentcore-list-ab-tests-page-size-bounds resource-api-key-provider-name-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|StopRuntimeSession|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetRecommendation|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|RetrieveMemoryRecords|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|ListABTests|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|$.Message
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|GetResourceApiKey|4xx->4xx|status
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# AgentCore data plane refusal messages are reworded and an empty provider name answers 400 instead of 401 (5 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopRuntimeSession

## Description
5 causes. Each is a bedrock-agentcore refusal whose body text (and in cause 5 the status and error shape) is the emulator's own invention rather than AWS's. An error message is a requirement, so each of these must be reworded to AWS's template; cause 5 additionally returns the wrong status class. The analogous fault on the other service is already filed as 20261209T100707Z-bedrock-agentcore-control-not-found-and-conflict-errors-use-emulator-specific.md and 20261102T113600Z-bedrock-agentcore-agentcore-not-found-refusals-diverge-wrong-status-wrong.md; neither carries the replay keys below.

Cause 1 of 5: StopRuntimeSession on an already-stopped session.
AWS: Smithy: StopRuntimeSession models ResourceNotFoundException (httpError 404); runtimeSessionId arrives in header X-Amzn-Bedrock-AgentCore-Runtime-Session-Id. Recorded message: "Session <runtimeSessionId> not found or has been terminated" — fixed text "Session " and " not found or has been terminated" around the session id taken from the request header. The message names only the session, not the runtime.
Emulator: 404 with "No session found with id '<runtimeSessionId>' for agent '<agentRuntimeArn>'" — different wording, quotes the id and appends the agent ARN AWS does not mention.
Why: AWS folds "never existed" and "terminated" into one sentence; a client matching the documented text, or surfacing it to an operator, sees an emulator-specific string and cannot tell the terminated case from a genuinely unknown session.
Fix: the StopRuntimeSession handler's not-found path (message template).
Traces: runtime-session-stopped-after-invocation#task#9.

Cause 2 of 5: GetRecommendation on an unknown recommendationId.
AWS: Smithy: GetRecommendation models ResourceNotFoundException (httpError 404); recommendationId is an @httpLabel. Recorded message: "Recommendation not found: recommendationId=<recommendationId>" — fixed text "Recommendation not found: recommendationId=" plus the id from the request path.
Emulator: 404 with "Recommendation not found: <recommendationId>" — drops the "recommendationId=" key from the template.
Why: the same fixed text must be reproduced for clients that parse or assert the message; the key names which identifier was not found.
Fix: the GetRecommendation handler's not-found path (message template).
Traces: system-prompt-recommendation-from-inline-session#task#3.

Cause 3 of 5: RetrieveMemoryRecords with searchCriteria absent.
AWS: Smithy: RetrieveMemoryRecords.searchCriteria is @required. For this missing-required-member case the recording shows AWS using a different template from the constraint-violation one: "Missing required field: searchCriteria" — fixed text "Missing required field: " plus the member name.
Emulator: 400 with the generic constraint wording "1 validation error detected: Value at 'searchCriteria' failed to satisfy constraint: Member must not be null".
Why: two distinct AWS error messages are collapsed into one; a client distinguishing "you omitted a field" from "your value broke a constraint" by message text gets the wrong class.
Fix: RetrieveMemoryRecords input validation — emit the missing-required-field message for an absent required member instead of routing it through the constraint formatter.
Traces: memory-sessions-listed-and-records-retrieved#task#12.

Cause 4 of 5: ListABTests with an undecodable nextToken.
AWS: Smithy: ListABTests.nextToken is an @httpQuery String with no modeled constraints; ValidationException is modeled (httpError 400). Recorded message: "Invalid nextToken: Incorrect padding" — fixed text "Invalid nextToken: " followed by the token decoder's reason for that token (here the base64 padding failure).
Emulator: 400 with "The provided nextToken is invalid. Use the nextToken value returned by a previous request." — a wholly different sentence that carries no decode reason.
Why: AWS reports WHY the opaque token could not be decoded; a client (or a human debugging a hand-edited token) loses that, and message assertions fail.
Fix: the pagination-token decoder used by the ListABTests handler — surface the decode failure reason behind the "Invalid nextToken: " prefix.
Traces: bedrock-agentcore-list-ab-tests-page-size-bounds#task#3.

Cause 5 of 5: GetResourceApiKey with an empty resourceCredentialProviderName answers 400 ValidationException instead of 401 UnauthorizedException.
AWS: Smithy: GetResourceApiKey models UnauthorizedException with httpError 401 as well as ValidationException with 400. For an EMPTY resourceCredentialProviderName the recording shows the 401 branch: status 401 with the body member spelled "Message" (capital M; the modeled member is lowercase `message`, so the capitalised key is recorded behavior only) and the text "CredentialProviderName must be provided" — entirely fixed text, no variable part.
Emulator: 400 with x-amzn-errortype ValidationException and "2 validation errors detected: Value '' at 'resourceCredentialProviderName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'resourceCredentialProviderName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9\\-_]+".
Why: the status class is wrong (4xx auth vs 4xx validation), so SDK error-type dispatch and any retry/credential-refresh logic keyed on UnauthorizedException never fires; the body key differs too (Message vs message), so even a lenient client reads no message.
Fix: the GetResourceApiKey handler — an absent/empty credential-provider name must short-circuit to UnauthorizedException (401) with that message before the generic length/pattern validation runs.
Traces: resource-api-key-provider-name-validation#task#7.

## Evidence
Replay of simparity-wire-aws-v1:
- StopRuntimeSession 404->404: "$.message: value_mismatch (expected 'Session <id> not found or has been terminated', got \"No session found with id '<id>' for agent '<runtimeArn>'\")".
- GetRecommendation 404->404: expected 'Recommendation not found: recommendationId=<id>', got 'Recommendation not found: <id>'.
- RetrieveMemoryRecords 400->400: expected 'Missing required field: searchCriteria', got "1 validation error detected: Value at 'searchCriteria' failed to satisfy constraint: Member must not be null".
- ListABTests 400->400: expected 'Invalid nextToken: Incorrect padding', got 'The provided nextToken is invalid. Use the nextToken value returned by a previous request.'.
- GetResourceApiKey: "status: expected 401, got 400"; "$.Message: value_mismatch (expected 'CredentialProviderName must be provided', got \"2 validation errors detected: ...\")"; "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')".

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay runtime-session-stopped-after-invocation step task#9 (StopRuntimeSession on a stopped session) and compare $.message with the recorded text.
3. Replay system-prompt-recommendation-from-inline-session#task#3 (GetRecommendation, unknown id).
4. Replay memory-sessions-listed-and-records-retrieved#task#12 (RetrieveMemoryRecords without searchCriteria).
5. Replay bedrock-agentcore-list-ab-tests-page-size-bounds#task#3 (ListABTests with a malformed nextToken).
6. Replay resource-api-key-provider-name-validation#task#7 (GetResourceApiKey with resourceCredentialProviderName ''): the emulator answers 400 ValidationException instead of 401 with {"Message": "CredentialProviderName must be provided"}.
