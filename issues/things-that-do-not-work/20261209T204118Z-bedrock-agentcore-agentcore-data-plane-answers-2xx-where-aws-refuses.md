Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-harness-invoke-streams-reply
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-harness-invoke-streams-reply bedrock-agentcore-recommendation-client-token-reuse-conflict system-prompt-recommendation-from-inline-session memory-sessions-listed-and-records-retrieved
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|InvokeHarness|4xx->2xx|$.message
Issue-Key: bedrock-agentcore|InvokeHarness|4xx->2xx|$headers.content-type
Issue-Key: bedrock-agentcore|InvokeHarness|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|InvokeHarness|4xx->2xx|status
Issue-Key: bedrock-agentcore|StartRecommendation|4xx->2xx|$.message
Issue-Key: bedrock-agentcore|StartRecommendation|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|StartRecommendation|4xx->2xx|status
Issue-Key: bedrock-agentcore|GetRecommendation|4xx->2xx|$
Issue-Key: bedrock-agentcore|GetRecommendation|4xx->2xx|$.message
Issue-Key: bedrock-agentcore|GetRecommendation|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|GetRecommendation|4xx->2xx|status
Issue-Key: bedrock-agentcore|ListSessions|4xx->2xx|$.message
Issue-Key: bedrock-agentcore|ListSessions|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|ListSessions|4xx->2xx|status
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# AgentCore data plane answers 2xx where AWS refuses: missing session-id validation, client-token conflict and stale reads (4 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeHarness

## Description
4 causes, all of the same kind: a bedrock-agentcore data-plane operation serves a SUCCESS response for a request AWS refuses, so the refusal never reaches the client. Each cause must be closed separately (a request-validation gap, an idempotency gap and two state-lookup gaps).

Cause 1 of 4: InvokeHarness does not enforce the runtimeSessionId length bound.
AWS: Smithy: InvokeHarness.runtimeSessionId is @required, bound to header X-Amzn-Bedrock-AgentCore-Runtime-Session-Id, target SessionId with @length min 33 max 100 and @pattern ^[a-zA-Z0-9][a-zA-Z0-9-_]*$; a shorter value is refused with the modeled ValidationException (httpError 400), content-type application/json and an x-amzn-errortype header naming the error. Message: "1 validation error detected: Value at 'runtimeSessionId' failed to satisfy constraint: Member must have length greater than or equal to 33" — all of that is fixed text except the member name ('runtimeSessionId', taken from the request) and the bound (33, taken from the model); the recorded AWS message does NOT quote the rejected value.
Emulator: 200 with content-type application/vnd.amazon.eventstream, no $.message and no x-amzn-errortype — the harness turn is actually invoked.
Why: a client that sends a too-short session id gets a stream instead of a 400, so the bug it has (a session id that AWS will never accept) is masked in the emulator and only surfaces against AWS; the SDK's ValidationException branch is never exercised.
Fix: InvokeHarness input validation — validate header-bound members against their modeled length/pattern before the handler opens the event stream.
Traces: bedrock-agentcore-harness-invoke-streams-reply#task#6.

Cause 2 of 4: StartRecommendation ignores client-token reuse with a different payload.
AWS: Smithy: StartRecommendation.clientToken is an @idempotencyToken (length 33..256) and the operation models ConflictException (httpError 409). Replaying the same clientToken with a different request payload is refused 409 with message "Client token exists but request payload differs" — entirely fixed text, no variable part.
Emulator: 202 again, starting a second recommendation; no $.message and no x-amzn-errortype.
Why: idempotency is silently absent, so a retry with a mutated payload creates a duplicate job instead of being refused; clients that rely on the 409 to detect a mis-replayed request cannot.
Fix: the StartRecommendation handler's idempotency path — record clientToken against a digest of the request payload in recommendation state and answer 409 ConflictException when the digest differs.
Traces: bedrock-agentcore-recommendation-client-token-reuse-conflict#task#2.

Cause 3 of 4: GetRecommendation keeps serving a recommendation that no longer exists.
AWS: Smithy: GetRecommendation models ResourceNotFoundException (httpError 404). After the recommendation is removed by the preceding step, every read answers 404 with message "Recommendation not found: recommendationId=<recommendationId>" — fixed text "Recommendation not found: recommendationId=" followed by the id taken from the request.
Emulator: 200 with the complete recommendation body (recommendationId/recommendationArn/name/recommendationConfig/...), and it stays 200 for all 30 poll attempts, so the removal is never reflected in state.
Why: a client that polls for the resource to disappear never terminates, and a client that treats a 200 as "still live" acts on a resource AWS considers gone.
Fix: recommendation state — the delete must remove (or tombstone) the record, and the GetRecommendation handler must answer ResourceNotFoundException for an absent id.
Traces: bedrock-agentcore-recommendation-client-token-reuse-conflict#task#6.

Cause 4 of 4: ListSessions accepts an actor that has no sessions/does not exist.
AWS: Smithy: ListSessions binds memoryId and actorId as @httpLabel @required and models ResourceNotFoundException (httpError 404). Listing sessions for an unknown actor is refused 404 with message "Actor <actorId> not found" — fixed text "Actor " + the actorId from the request URI + " not found".
Emulator: 200 with an empty sessionSummaries list and no $.message / x-amzn-errortype.
Why: an empty page and a non-existent actor become indistinguishable, so a client cannot tell a typo'd/expired actor id from an actor with no sessions.
Fix: the ListSessions handler — resolve actorId in memory state and answer ResourceNotFoundException when it is unknown, rather than returning an empty listing.
Traces: memory-sessions-listed-and-records-retrieved#task#7.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout.
- InvokeHarness: "status: expected 400, got 200"; "$.message: missing (expected \"1 validation error detected: Value at 'runtimeSessionId' failed to satisfy constraint: Member must have length greater than or equal to 33\", got None)"; "$headers.content-type: value_mismatch (expected 'application/json', got 'application/vnd.amazon.eventstream')"; "$headers.x-amzn-errortype: missing".
- StartRecommendation: "status: expected 409, got 202"; "$.message: missing (expected 'Client token exists but request payload differs', got None)"; "$headers.x-amzn-errortype: missing".
- GetRecommendation: "status: expected 404, got 200"; "$.message: missing (expected 'Recommendation not found: recommendationId=<id>', got None)"; "$: poll: status 200 not in [404] after 30 attempt(s)".
- ListSessions: "status: expected 404, got 200"; "$.message: missing (expected 'Actor <actorId> not found', got None)"; "$headers.x-amzn-errortype: missing".
All four clusters are unowned by any open issue and are not blocked by an unimplemented-operation stub.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay bedrock-agentcore-harness-invoke-streams-reply step task#6 (InvokeHarness with a runtimeSessionId shorter than 33 chars): the emulator streams an eventstream 200 instead of 400 ValidationException.
3. Replay bedrock-agentcore-recommendation-client-token-reuse-conflict step task#2 (StartRecommendation replaying a clientToken with a changed payload): 202 instead of 409 ConflictException.
4. Replay the same fixture step task#6 (GetRecommendation after the recommendation is removed): 200 for 30 polls instead of 404 ResourceNotFoundException.
5. Replay memory-sessions-listed-and-records-retrieved step task#7 (ListSessions for an unknown actorId): 200 with an empty list instead of 404 ResourceNotFoundException.
