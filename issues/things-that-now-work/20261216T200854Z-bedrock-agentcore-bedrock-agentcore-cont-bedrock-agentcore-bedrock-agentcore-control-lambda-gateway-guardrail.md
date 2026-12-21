Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-forbid-overrides-gateway-permit bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-forbid-violent-argument-rejected bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-permit-omitted-screened-argument-rejected bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-threshold-above-every-score-denies-tool-call bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-unresolved-jsonpath-denies-tool-call bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-without-invoke-permission-fails-closed-rejected bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-suppress-output-withholds-result-of-a-tool-that-ran
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-forbid-overrides-gateway-permit|run#35|AssertionError|assert got == want, f"the call under the holding forbid answered {got!r}, expected {want!r}"
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-forbid-violent-argument-rejected|run#32|AssertionError|assert "received" not in json.dumps(denied), f"the denied call reached the tool: {denied!r}"
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-permit-omitted-screened-argument-rejected|run#27|AssertionError|assert "received" not in json.dumps(omitted), f"the call without details reached the tool: {omitted!r}"
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-threshold-above-every-score-denies-tool-call|run#33|AssertionError|assert got == want, f"the call above every score answered {got!r}, expected {want!r}"
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-unresolved-jsonpath-denies-tool-call|run#32|AssertionError|assert got == want, f"the call whose data path resolves nothing answered {got!r}, expected {want!r}"
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-without-invoke-permission-fails-closed-rejected|run#24|AssertionError|assert "received" not in json.dumps(refused), f"the refused call reached the tool: {refused!r}"
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-suppress-output-withholds-result-of-a-tool-that-ran|_mcp#32|AssertionError|assert reply.status_code == status, (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__bedrock-agentcore-control__lambda: gateway guardrail policies never deny a tool call — every screened call reaches the tool and returns its result instead of the -32002 policy refusal (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
Two independent root causes in the gateway guardrail/policy enforcement path.

Cause 1 of 2: guardrail policy evaluation is not applied to tools/call, so calls that must be denied run the target and return its result.
AWS: recorded behavior only — when a gateway carries a guardrail policy, a tools/call that the policy denies is answered with NO result and a JSON-RPC error object {"code": -32002, "message": "Tool Execution Denied: Tool call not allowed due to policy enforcement [<reason>]"}; the recorded reasons are the policy id for an explicit forbid ("[Policy evaluation denied due to <policyId>]"), "[No policy applies to the request (denied by default).]" when no policy matches (including a confidence threshold above every score), and "[Authorization denied: request missing field(s) required for guardrail evaluation: <jsonPath>.]" when a screened data path resolves nothing. Fixed text is the sentence and the bracket form; the reason's variable parts (policy id, JSON path) come from the policy and the request. A guardrail whose evaluator cannot be invoked must fail CLOSED (denied), not open.
Emulator: the tool runs and the call returns {'content': [...], 'isError': False} with no error object — for an explicit forbid overriding a permit, for a violent/forbidden argument, for an omitted screened argument, for a threshold above every score, for an unresolved JSONPath, and when the guardrail Lambda cannot be invoked at all (fails open).
Why: the gateway's entire authorization boundary is absent: a caller's data reaches a tool AWS would have blocked, and a missing-permission guardrail silently permits instead of denying. This is a security-relevant divergence, not a cosmetic one.
Fix: the gateway tools/call path — evaluate the guardrail policy before dispatch and render the -32002 refusal, including the fail-closed branch when the evaluator is unreachable.
Traces: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-forbid-overrides-gateway-permit, bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-forbid-violent-argument-rejected, bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-permit-omitted-screened-argument-rejected, bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-threshold-above-every-score-denies-tool-call, bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-unresolved-jsonpath-denies-tool-call, bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-without-invoke-permission-fails-closed-rejected.

Cause 2 of 2: a suppress-output policy returns the tool's result with HTTP 200 instead of withholding it.
AWS: recorded behavior only — when the policy suppresses the output of a tool that ran, tools/call answers HTTP 403 and the result is withheld from the caller.
Emulator: HTTP 200 carrying the tool's result payload.
Why: data the policy was written to withhold is handed to the caller.
Fix: the gateway's response path for output-suppressing policies.
Traces: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-suppress-output-withholds-result-of-a-tool-that-ran.

## Evidence
Cause 1 — "the call under the holding forbid answered ({'content': [{'type': 'text', 'text': '{\"marker\":...}'}], 'isError': False}, None), expected (None, {'code': -32002, 'message': 'Tool Execution Denied: Tool call not allowed due to policy enforcement [Policy evaluation denied due to <policyId>]'})"; "the denied call reached the tool: {... 'result': {'content': [{'text': '{\"received\": ...}'}], 'isError': False}}"; "expected (None, {'code': -32002, 'message': '... [No policy applies to the request (denied by default).]'})"; "expected ... '[Authorization denied: request missing field(s) required for guardrail evaluation: $.absentField.]'".
Cause 2 — "tools/call got HTTP 200, expected 403: 'event: message\ndata: {\"jsonrpc\":\"2.0\",...,\"result\":{\"content\":[...],\"isError\":false}}'".

## Steps to Reproduce
1. CreateGateway with a Lambda target and attach a guardrail policy (explicit forbid, confidence threshold, screened JSONPath).
2. tools/call the target with an argument the policy denies — the tool runs and returns a result rather than a -32002 error.
3. Remove the guardrail evaluator's invoke permission and call again — it permits instead of failing closed.
4. Attach a suppress-output policy and call the tool — HTTP 200 with the result instead of 403.
