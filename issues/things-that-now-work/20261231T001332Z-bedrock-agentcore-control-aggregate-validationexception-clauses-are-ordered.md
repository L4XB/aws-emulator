Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge bedrock-agentcore-control-gateway-rate-limit-update-length-edges configuration-bundle-get-branch-name-length-bound acc-browser-profile-name-scoped-listing
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|DeleteGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|UpdateGatewayRateLimit|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetConfigurationBundle|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteBrowserProfile|2xx->4xx|$.lastUpdatedAt
Issue-Key: bedrock-agentcore-control|DeleteBrowserProfile|2xx->4xx|$.profileArn
Issue-Key: bedrock-agentcore-control|DeleteBrowserProfile|2xx->4xx|$.profileId
Issue-Key: bedrock-agentcore-control|DeleteBrowserProfile|2xx->4xx|$.status
Issue-Key: bedrock-agentcore-control|DeleteBrowserProfile|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 13ff10aa4b0ef200ee0ba3fded07dcf35e4df0e6

# bedrock-agentcore-control: aggregate ValidationException clauses are ordered length-before-pattern, and a browser-profile delete answers 404 (5 causes)

> _Note: this issue was identified against the code base at commit `13ff10aa4b0ef200ee0ba3fded07dcf35e4df0e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteGatewayRateLimit

## Description
Five net-new wire divergences in the bedrock-agentcore-control emulator. Causes 1-4 share one fault: when a single request member violates BOTH its @pattern and its @length constraint, the emulator emits the two clauses of the aggregate "N validation errors detected" message in the opposite order from AWS (length first, pattern second). Cause 5 is a separate state fault on the browser-profile delete path. All 5 causes must be fixed before this issue is closed.

Related open issues that do NOT cover these causes: 20261103T045151Z-bedrock-agentcore-control-deletebrowserprofile-skips-client-token-validation-and-reports-deleting.md (DeleteBrowserProfile client-token validation and the DELETING-vs-DELETED status value on a 200 response — not the 404 of cause 5); 20261227T101851Z / 20261230T073149Z bedrock-agentcore-control bundles (customer-key refusals, client-token idempotency) — none of them concerns the ordering of clauses inside an aggregate constraint-violation message.

Cause 1 of 5: DeleteGatewayRateLimit orders the rateLimitId pattern and length clauses inversely.
AWS: Smithy DeleteGatewayRateLimit (DELETE /gateways/{gatewayIdentifier}/rate-limits/{rateLimitId}), input member rateLimitId -> GatewayRateLimitId, @httpLabel, required, @length min 2 max 64, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_\.]{0,62}[a-zA-Z0-9]$; modeled error ValidationException, errorKind client, httpError 400. For a rateLimitId that is 65 characters long AND does not match the pattern, the recording shows AWS answering 400 ValidationException with the framework aggregate message whose PATTERN clause comes first and LENGTH clause second: "2 validation errors detected: Value '<rateLimitId>' at 'rateLimitId' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern without its ^ and $ anchors>; Value '<rateLimitId>' at 'rateLimitId' failed to satisfy constraint: Member must have length less than or equal to <max>". Fixed text of the class: "N validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", "' failed to satisfy constraint: Member must have length less than or equal to ", and the "; " clause separator. Variable parts: the rejected value (from the request), the member name (rateLimitId), the pattern and the max length (from the model), and the violation count.
Emulator: answers 400 ValidationException with both clauses present and correctly worded, but in reverse order - the length clause first, the regular-expression clause second.
Why: a client (or an SDK test, a log scraper, a user-facing error renderer) that reads the first reported violation, or that compares the whole message against AWS's, sees a different leading cause for the same request; the two reports also disagree about which constraint the service considers primary, so a retry/repair path driven by the first clause repairs the wrong thing.
Fix: the crate's shared request-constraint reporter - the code that collects a member's @length and @pattern violations and renders them into the aggregate "N validation errors detected" sentence - must emit the pattern clause before the length clause for the same member.
Traces: bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge#task#1.

Cause 2 of 5: GetGatewayRateLimit orders the same two rateLimitId clauses inversely.
AWS: Smithy GetGatewayRateLimit (GET /gateways/{gatewayIdentifier}/rate-limits/{rateLimitId}), rateLimitId -> GatewayRateLimitId, @httpLabel, required, @length min 2 max 64, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_\.]{0,62}[a-zA-Z0-9]$; error ValidationException 400. Recording: same aggregate message as cause 1, pattern clause first, length clause second.
Emulator: 400 ValidationException with the length clause first and the pattern clause second.
Why: same as cause 1 - the refusal message differs from AWS for every rateLimitId that breaks both constraints on the read path.
Fix: same shared constraint reporter, reached from GetGatewayRateLimit's input validation.
Traces: bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge#task#1.

Cause 3 of 5: UpdateGatewayRateLimit orders the same two rateLimitId clauses inversely.
AWS: Smithy UpdateGatewayRateLimit (PATCH /gateways/{gatewayIdentifier}/rate-limits/{rateLimitId}), rateLimitId -> GatewayRateLimitId, @httpLabel, required, @length min 2 max 64, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_\.]{0,62}[a-zA-Z0-9]$; error ValidationException 400. Recording: pattern clause first, length clause second.
Emulator: 400 ValidationException with the clauses reversed.
Why: same as cause 1, on the update path.
Fix: same shared constraint reporter, reached from UpdateGatewayRateLimit's input validation.
Traces: bedrock-agentcore-control-gateway-rate-limit-update-length-edges#task#1.

Cause 4 of 5: GetConfigurationBundle orders the branchName pattern and length clauses inversely.
AWS: Smithy GetConfigurationBundle (GET /configuration-bundles/{bundleId}), input member branchName -> BranchName, @httpQuery("branchName"), @length min 1 max 128, @pattern ^[a-zA-Z][a-zA-Z0-9_/-]{0,127}$; modeled error ValidationException, errorKind client, httpError 400. For a branchName that exceeds 128 characters AND breaks the pattern, the recording shows AWS answering 400 with "2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern without anchors>; Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to <max>" - the pattern clause first. Note that for this member AWS does NOT echo the rejected value (the clause reads "Value at 'branchName'"), and the emulator matches AWS on that point; the only divergence is clause order. Fixed text as in cause 1; variable parts are the member name, the pattern, the max length and the violation count.
Emulator: 400 ValidationException with the length clause first and the pattern clause second.
Why: same as cause 1, on a query-parameter member of a different operation - confirming the ordering fault lives in the shared reporter rather than in one handler.
Fix: same shared constraint reporter, reached from GetConfigurationBundle's branchName query-parameter validation.
Traces: configuration-bundle-get-branch-name-length-bound#task#3.

Cause 5 of 5: a DeleteBrowserProfile call for a profile AWS still holds answers 404 instead of 200 with the terminal delete body.
AWS: Smithy DeleteBrowserProfile (DELETE /browser-profiles/{profileId}, HTTP 200), output members profileId, profileArn, status -> BrowserProfileStatus (required), lastUpdatedAt (required); modeled errors include ResourceNotFoundException 404 and ValidationException 400. In the recording the earlier step of this fixture issues a DeleteBrowserProfile with a blank clientToken, which AWS REFUSES (400 ValidationException), so the profile still exists; the later delete then succeeds with HTTP 200 and a body carrying profileId, profileArn, lastUpdatedAt and status DELETED.
Emulator: answers HTTP 404 with no profileId/profileArn/status/lastUpdatedAt - the profile is already gone, because the emulator performed the earlier delete that AWS refused. The emulator's browser-profile state therefore diverges from AWS's from that point on, and every later read or delete of the profile is a not-found.
Why: a client driving a browser-profile lifecycle gets a 404 where AWS returns a terminal delete acknowledgement, so teardown and idempotent-delete paths report failure, and any assertion on the delete response body (status DELETED, the profile ARN) has nothing to read. This is the state consequence of the missing clientToken refusal; the open issue 20261103T045151Z-...-deletebrowserprofile-skips-client-token-validation-and-reports-deleting.md covers that refusal and the DELETING-vs-DELETED value on a 200 body, but its replay key for this step expects a 200, so this 404 is not covered by it and will not be exercised by its fix.
Fix: DeleteBrowserProfile's handler and the browser-profile state it mutates - the delete must not be applied when the request is refused by input validation, and a delete of an existing profile must answer 200 with the terminal representation.
Traces: acc-browser-profile-name-scoped-listing#teardown#6.

## Evidence
Cause 1 - fixture bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge, step task#1, DeleteGatewayRateLimit, expected 400 / actual 400. Replay detail: "$.message: value_mismatch (expected \"2 validation errors detected: Value '<id>' at 'rateLimitId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_\\.]{0,62}[a-zA-Z0-9]; Value '<id>' at 'rateLimitId' failed to satisfy constraint: Member must have length less than or equal to 64\", got \"2 validation errors detected: Value '<id>' at 'rateLimitId' failed to satisfy constraint: Member must have length less than or equal to 64; Value '<id>' at 'rateLimitId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_\\.]{0,62}[a-zA-Z0-9]\")". <id> is the 65-character rateLimitId taken from the request; the clause wording, the pattern and the limit 64 match AWS - only the clause order differs.

Cause 2 - fixture bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge, step task#1, GetGatewayRateLimit, expected 400 / actual 400, byte-identical divergence to cause 1 (pattern clause expected first, length clause served first).

Cause 3 - fixture bedrock-agentcore-control-gateway-rate-limit-update-length-edges, step task#1, UpdateGatewayRateLimit, expected 400 / actual 400, same inverted clause order on rateLimitId.

Cause 4 - fixture configuration-bundle-get-branch-name-length-bound, step task#3, GetConfigurationBundle, expected 400 / actual 400. Replay detail: expected "2 validation errors detected: Value at 'branchName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_/-]{0,127}; Value at 'branchName' failed to satisfy constraint: Member must have length less than or equal to 128", got the same two clauses with the length clause first.

Cause 5 - fixture acc-browser-profile-name-scoped-listing, step teardown#6, DeleteBrowserProfile, expected 200 / actual 404. Replay detail: "status: expected 200, got 404; $.lastUpdatedAt: missing; $.profileArn: missing; $.profileId: missing; $.status: missing (expected 'DELETED', got None)". The recorded profileArn/profileId values are per-run identifiers and are not part of the requirement; the requirement is a 200 whose body carries the profile's own id/ARN, lastUpdatedAt and status DELETED.

## Steps to Reproduce
1. Replay the wire corpus against the emulator (replay_wire_corpus).
2. Cause 1: fixture bedrock-agentcore-control-gateway-rate-limit-delete-id-length-edge, step task#1 - issue DELETE /gateways/{gatewayIdentifier}/rate-limits/{rateLimitId} with a rateLimitId longer than 64 characters that also breaks the GatewayRateLimitId pattern, and compare $.message: AWS puts the "Member must satisfy regular expression pattern" clause first and the "Member must have length less than or equal to 64" clause second; the emulator reverses them.
3. Cause 2: same request shape via GET on that URI (fixture bedrock-agentcore-control-gateway-rate-limit-get-id-length-edge, step task#1).
4. Cause 3: same request shape via PATCH on that URI (fixture bedrock-agentcore-control-gateway-rate-limit-update-length-edges, step task#1).
5. Cause 4: fixture configuration-bundle-get-branch-name-length-bound, step task#3 - GET /configuration-bundles/{bundleId}?branchName=<over-128-character value that also breaks ^[a-zA-Z][a-zA-Z0-9_/-]{0,127}$> and compare the clause order in $.message.
6. Cause 5: fixture acc-browser-profile-name-scoped-listing - run the fixture in order: the task-step DeleteBrowserProfile with a blank clientToken must be refused 400 (see the related open issue) so the profile survives, then step teardown#6's DeleteBrowserProfile must answer 200 with $.status == DELETED and the profile's profileId/profileArn/lastUpdatedAt. The emulator answers 404 with an empty-of-those body because it already destroyed the profile in the earlier step.
