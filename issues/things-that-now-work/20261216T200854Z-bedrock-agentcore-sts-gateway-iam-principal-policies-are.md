Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__sts.gateway-iam-policy-naming-session-arn-rejected bedrock-agentcore__sts.gateway-iam-principal-policy-matches-role-across-session-names
Issue-Key: bedrock-agentcore__sts.gateway-iam-policy-naming-session-arn-rejected|run#38|AssertionError|assert got == want, f"the session-named policy's tool answered {got!r}, expected {want!r}"
Issue-Key: bedrock-agentcore__sts.gateway-iam-principal-policy-matches-role-across-session-names|run#44|AssertionError|assert got == want, f"the role the policy does not name got {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__sts: gateway IAM principal policies are not evaluated — a tool call by a principal the policy does not name succeeds instead of being denied (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
Two independent root causes in how a gateway matches the calling principal against its IAM policy.

Cause 1 of 1 (first): a policy naming an assumed-role SESSION ARN does not deny a call from a different session.
AWS: recorded behavior only — an IAM principal policy that names a session ARN matches only that session; a tools/call from any other principal is answered with no result and the JSON-RPC error {"code": -32002, "message": "Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]"} — the whole sentence and the bracketed default-deny reason are fixed text.
Emulator: the tool runs and the call returns {'content': [{'type': 'text', 'text': '{"marker":...,"digest":...}'}], 'isError': False} with no error.
Why: the gateway's principal-matching authorization is absent, so a caller the policy excludes executes the tool. Security-relevant.
Fix: the gateway tools/call principal evaluation against the target's IAM policy.
Traces: bedrock-agentcore__sts.gateway-iam-policy-naming-session-arn-rejected.

Cause 2 of 2: a policy scoped to one role does not deny a different role across session names.
AWS: recorded behavior only — the same default-deny refusal (-32002, "[No policy applies to the request (denied by default).]") is returned for a role the policy does not name, regardless of the session name it assumed.
Emulator: the call succeeds with the tool's result.
Why: role scoping on a gateway target is unenforced, so any caller that can reach the endpoint can invoke the tool. Security-relevant.
Fix: the same principal evaluation path, for role-ARN scoping across session names.
Traces: bedrock-agentcore__sts.gateway-iam-principal-policy-matches-role-across-session-names.

## Evidence
Cause 1 — "the session-named policy's tool answered ({'content': [{'type': 'text', 'text': '{\"marker\":...,\"digest\":...}'}], 'isError': False}, None), expected (None, {'code': -32002, 'message': 'Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]'})".
Cause 2 — "the role the policy does not name got ({'content': [...], 'isError': False}, None), expected (None, {'code': -32002, 'message': 'Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]'})".

## Steps to Reproduce
1. CreateGateway with a target whose IAM policy names one assumed-role session ARN; AssumeRole into a different session and tools/call the target (cause 1).
2. Scope the policy to one role ARN and call from a different role (any session name) (cause 2).
