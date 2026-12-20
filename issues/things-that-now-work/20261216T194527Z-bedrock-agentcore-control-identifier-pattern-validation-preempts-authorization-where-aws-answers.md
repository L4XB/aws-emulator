Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-browser-get-id-pattern-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-browser-get-id-pattern-edge bedrock-agentcore-control-browser-profile-get-id-pattern-edge bedrock-agentcore-control-code-interpreter-get-id-suffix-length-edge bedrock-agentcore-control-create-gateway-rule-identifier-and-token-pattern-edges gateway-delete-identifier-pattern-edge gateway-get-identifier-pattern-edge bedrock-agentcore-control-batch-put-gateway-rate-limits-identifier-and-token-pattern-edges
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetBrowser|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetBrowser|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetBrowser|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetBrowserProfile|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetBrowserProfile|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetBrowserProfile|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetCodeInterpreter|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetCodeInterpreter|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetCodeInterpreter|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|CreateGatewayRule|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreateGatewayRule|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|CreateGatewayRule|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|DeleteGateway|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteGateway|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|DeleteGateway|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetGateway|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetGateway|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|GetGateway|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|BatchPutGatewayRateLimits|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|BatchPutGatewayRateLimits|4xx->4xx|status
Issue-Related: 20261216T194527Z-bedrock-agentcore-control-validationexception-messages-echo-the-rejected-value-instead-of.md
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Identifier pattern validation preempts authorization where AWS answers 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGateway

## Description
For a request whose resource identifier does not match the modeled identifier pattern, AWS resolves the call against the caller's authorization FIRST and answers 403 AccessDeniedException; the emulator instead runs input validation first and answers 400 ValidationException. Both the HTTP status and the error code (x-amzn-errortype) diverge, on 7 operations. The ordering of these two checks is a single policy in the request pipeline. 7 causes.

For every cause below:
AWS: recorded behavior only (the model declares both AccessDeniedException @httpError 403 and ValidationException @httpError 400 on these operations but not their precedence; the recording shows authorization is evaluated before identifier validation). Recorded response: HTTP 403, x-amzn-errortype AccessDeniedException, $.message "User: <caller principal ARN> is not authorized to perform: bedrock-agentcore:<OperationName>". Fixed text: "User: " + the caller's principal ARN + " is not authorized to perform: " + the service's action name "bedrock-agentcore:<OperationName>"; the principal ARN comes from the signed request's credentials and the action name from the operation, so neither the account id nor the user name in any one recording is part of the requirement.
Emulator: HTTP 400, x-amzn-errortype ValidationException, $.message "1 validation error detected: Value '<identifier>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>".
Why: a client distinguishes a retry-never permissions failure (403) from a malformed-input failure (400) by status and error code; SDK error-type dispatch, waiters and retry policies all branch on it. Against the emulator an unauthorized call looks like a client-side input bug, and code that catches AccessDeniedException never fires.
Fix: the request pipeline's check ordering - evaluate the authorization decision before per-member identifier pattern/length validation for these operations' handlers.

Cause 1 of 7 - GetBrowser, browserId not matching (aws\\.browser\\.v1|[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}). Expected 403 AccessDeniedException "...is not authorized to perform: bedrock-agentcore:GetBrowser"; emulator 400 ValidationException on 'browserId'. Traces: bedrock-agentcore-control-browser-get-id-pattern-edge#task#2.

Cause 2 of 7 - GetBrowserProfile, profileId not matching [a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}. Expected 403 "...bedrock-agentcore:GetBrowserProfile"; emulator 400 ValidationException on 'profileId'. Traces: bedrock-agentcore-control-browser-profile-get-id-pattern-edge#task#2.

Cause 3 of 7 - GetCodeInterpreter, codeInterpreterId with a short suffix, not matching (aws\\.codeinterpreter\\.v1|[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}). Expected 403 "...bedrock-agentcore:GetCodeInterpreter"; emulator 400 ValidationException on 'codeInterpreterId'. Traces: bedrock-agentcore-control-code-interpreter-get-id-suffix-length-edge#task#2.

Cause 4 of 7 - CreateGatewayRule, gatewayIdentifier not matching ([0-9a-z][-]?){1,100}-[0-9a-z]{10}. Expected 403 "...bedrock-agentcore:CreateGatewayRule"; emulator 400 ValidationException on 'gatewayIdentifier'. Traces: bedrock-agentcore-control-create-gateway-rule-identifier-and-token-pattern-edges#task#2.

Cause 5 of 7 - DeleteGateway, gatewayIdentifier with an uppercase character breaking the same pattern. Expected 403 "...bedrock-agentcore:DeleteGateway"; emulator 400 ValidationException on 'gatewayIdentifier'. Traces: gateway-delete-identifier-pattern-edge#task#2.

Cause 6 of 7 - GetGateway, same gatewayIdentifier pattern break. Expected 403 "...bedrock-agentcore:GetGateway"; emulator 400 ValidationException on 'gatewayIdentifier'. Traces: gateway-get-identifier-pattern-edge#task#2.

Cause 7 of 7 - BatchPutGatewayRateLimits, gatewayIdentifier breaking the same pattern. Expected 403 "...bedrock-agentcore:BatchPutGatewayRateLimits"; emulator 400 ValidationException on 'gatewayIdentifier'. Traces: bedrock-agentcore-control-batch-put-gateway-rate-limits-identifier-and-token-pattern-edges#task#3.

## Evidence
Cause 1 - GetBrowser, bedrock-agentcore-control-browser-get-id-pattern-edge#task#2: status expected 403, got 400; $.message expected "User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: bedrock-agentcore:GetBrowser", got "1 validation error detected: Value 'b8d116432685c938a71cfed1e2432cae32080736fa152712q-z655468055' at 'browserId' failed to satisfy constraint: Member must satisfy regular expression pattern: (aws\\.browser\\.v1|[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10})"; $headers.x-amzn-errortype got 'ValidationException'.
Cause 2 - GetBrowserProfile, bedrock-agentcore-control-browser-profile-get-id-pattern-edge#task#2: expected 403 "...bedrock-agentcore:GetBrowserProfile"; got 400 ValidationException on 'profileId'.
Cause 3 - GetCodeInterpreter, bedrock-agentcore-control-code-interpreter-get-id-suffix-length-edge#task#2: expected 403 "...bedrock-agentcore:GetCodeInterpreter"; got 400 ValidationException on 'codeInterpreterId'.
Cause 4 - CreateGatewayRule, bedrock-agentcore-control-create-gateway-rule-identifier-and-token-pattern-edges#task#2: expected 403 "...bedrock-agentcore:CreateGatewayRule"; got 400 ValidationException on 'gatewayIdentifier'.
Cause 5 - DeleteGateway, gateway-delete-identifier-pattern-edge#task#2: expected 403 "...bedrock-agentcore:DeleteGateway"; got 400 ValidationException on 'gatewayIdentifier'.
Cause 6 - GetGateway, gateway-get-identifier-pattern-edge#task#2: expected 403 "...bedrock-agentcore:GetGateway"; got 400 ValidationException on 'gatewayIdentifier'.
Cause 7 - BatchPutGatewayRateLimits, bedrock-agentcore-control-batch-put-gateway-rate-limits-identifier-and-token-pattern-edges#task#3: expected 403 "...bedrock-agentcore:BatchPutGatewayRateLimits"; got 400 ValidationException on 'gatewayIdentifier'.
In each case the expected 403 body is AccessDeniedException while the emulator emits x-amzn-errortype: ValidationException with HTTP 400.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Call GetBrowser with a browserId that does not match the modeled pattern (e.g. a 10-char-suffix id with an illegal character).
3. Observe HTTP 400 with x-amzn-errortype: ValidationException instead of HTTP 403 with x-amzn-errortype: AccessDeniedException and the "User: <principal> is not authorized to perform: bedrock-agentcore:GetBrowser" message.
4. Repeat for GetBrowserProfile, GetCodeInterpreter, CreateGatewayRule, DeleteGateway, GetGateway and BatchPutGatewayRateLimits with pattern-invalid identifiers.
