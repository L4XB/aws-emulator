Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__sts.gateway-iam-policy-naming-session-arn-rejected bedrock-agentcore__sts.gateway-iam-principal-policy-matches-role-across-session-names
Issue-Key: bedrock-agentcore__sts.gateway-iam-policy-naming-session-arn-rejected|_call_until_served#32|AssertionError|raise AssertionError(f"session {creds['session']!r} was never served; last reply {last!r}")
Issue-Key: bedrock-agentcore__sts.gateway-iam-principal-policy-matches-role-across-session-names|_call_until_served#38|AssertionError|raise AssertionError(f"session {creds['session']!r} was never served; last reply {last!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 118d619859ac4b339da8dd0e5d653807ece2f6d0

# bedrock-agentcore__sts: a gateway IAM permit naming an assumed-role ARN never matches the calling session, so every policy-enforced tools/call is denied by default

> _Note: this issue was identified against the code base at commit `118d619859ac4b339da8dd0e5d653807ece2f6d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeGateway

## Description
Cause 1 of 1: the gateway's policy engine never matches an `AgentCore::IamEntity` principal against the SigV4 caller, so a permit that AWS would apply is ignored and the call falls through to the engine's default deny.

AWS: recorded behavior only — the MCP gateway data plane (tools/call on the gateway URL, authorizerType AWS_IAM, policyEngineConfiguration mode ENFORCE) is not a modelled operation; there is no `AuthorizeAction`/`InvokeGateway` shape in the bedrock-agentcore Smithy model, so the requirement is the recording. The recording shows the engine resolves the caller of a SigV4-signed tools/call to its assumed-role session principal and matches it against each ACTIVE permit's principal: a permit whose principal is the assumed-role ARN WITHOUT a session name, `AgentCore::IamEntity::"arn:<partition>:sts::<account>:assumed-role/<roleName>"`, matches EVERY session of that role, so the call is served and the reply relays the Lambda target's own answer (HTTP 200, JSON-RPC `result.content[0].text` holding the target's JSON body, `result.isError` false, no `error` member). A permit whose principal is the FULL session ARN `.../assumed-role/<roleName>/<sessionName>` matches only that one session. Any caller no permit names is refused with no `result` and the JSON-RPC error `{"code": -32002, "message": "Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]"}` — code -32002 and that whole sentence, including the bracketed `[No policy applies to the request (denied by default).]` reason, are fixed text with no variable part.

Emulator: EVERY policy-enforced tools/call is answered with that default-deny error, including the call the role-named permit admits. Both checks fail at the positive control: the session of the very role the permit names is refused ten times with `{'jsonrpc': '2.0', 'id': 7, 'error': {'code': -32002, 'message': 'Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]'}}`, and the target is never invoked. The refusal text itself is correct; what is wrong is that no principal ever matches, so the permitted branch is unreachable and the per-session vs per-role distinction cannot be observed at all. (The engine formerly failed OPEN here, which is what the still-open issue 20261216T200854Z-bedrock-agentcore-sts-gateway-iam-principal-policies-are.md describes — a caller the policy does NOT name was served. That issue does not cover this one: enforcement is now present but the IamEntity principal matcher resolves/compares nothing, so the polarity has flipped to deny-everything. No resolved issue covers it either.)

Why: a client that grants a role access to a gateway tool through an AgentCore policy gets no access at all. The whole AWS_IAM + policy-engine gateway path is dead for every caller — a permitted agent session receives a policy-denial it cannot clear by any grant, and because authorization never distinguishes principals, an operator cannot tell a correctly scoped policy from a broken one.

Fix: the gateway tools/call authorization path — the resolution of the SigV4 caller to its `AgentCore::IamEntity` principal and the comparison of that principal against each ACTIVE permit's `principal ==` term, which must treat a session-name-less assumed-role ARN as matching every session of that role and a full session ARN as matching only that session.

Traces: bedrock-agentcore__sts.gateway-iam-policy-naming-session-arn-rejected (the role-named permit's tool is never served), bedrock-agentcore__sts.gateway-iam-principal-policy-matches-role-across-session-names (the named role's first session is never served).

## Evidence
Expected (AWS, recorded): a tools/call signed by a session of the role a permit names returns HTTP 200 with `result.content[0].text` = the target's JSON body and `result.isError` = false; only a principal no permit names gets `error = {"code": -32002, "message": "Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]"}`.

Actual (emulator), bedrock-agentcore__sts.gateway-iam-policy-naming-session-arn-rejected: `AssertionError: session 'ledger<...>' was never served; last reply {'jsonrpc': '2.0', 'id': 7, 'error': {'code': -32002, 'message': 'Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]'}}` — raised after ten retries of the call whose permit is `permit (principal == AgentCore::IamEntity::"arn:<partition>:sts::<account>:assumed-role/<callerRole>", action == AgentCore::Action::"<target>___stampLedger", resource == AgentCore::Gateway::"<gatewayArn>");`.

Actual (emulator), bedrock-agentcore__sts.gateway-iam-principal-policy-matches-role-across-session-names: `AssertionError: session 'first<...>' was never served; last reply {'jsonrpc': '2.0', 'id': 7, 'error': {'code': -32002, 'message': 'Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]'}}` — the single permit in the engine names exactly the role that session assumed.

In both cases the Lambda target records each served call as a tag on itself and no `hit-<marker>` tag ever appears, confirming the call was stopped at authorization rather than mis-relayed. Session names, role names, markers, gateway ids and ARNs in these excerpts are per-run values; the requirement is the match semantics and the fixed refusal text.

## Steps to Reproduce
1. Create a Lambda function that echoes its `marker` argument, and an IAM role for the gateway allowing lambda:InvokeFunction on it plus bedrock-agentcore:AuthorizeAction / PartiallyAuthorizeActions / GetPolicyEngine on the engine.
2. CreatePolicyEngine and wait for ACTIVE.
3. CreateGateway with protocolType=MCP, authorizerType=AWS_IAM and policyEngineConfiguration={arn: <engineArn>, mode: ENFORCE}; wait READY. CreateGatewayTarget with the Lambda target and an inline tool schema exposing `stampLedger`; wait READY.
4. Create a caller role whose only grant is bedrock-agentcore:InvokeGateway on the gateway ARN, and AssumeRole into it with session name S.
5. CreatePolicy on the engine with `permit (principal == AgentCore::IamEntity::"arn:<partition>:sts::<account>:assumed-role/<callerRole>", action == AgentCore::Action::"<target>___stampLedger", resource == AgentCore::Gateway::"<gatewayArn>");` (no session name); wait ACTIVE.
6. POST a SigV4-signed (service bedrock-agentcore) JSON-RPC `tools/call` for `<target>___stampLedger` to `<gatewayUrl>/mcp` with those session credentials.
   Expected: HTTP 200 with `result.content[0].text` = the target's answer and `result.isError` false, for this session and for any other session of the same role.
   Actual: HTTP 200 with `error = {"code": -32002, "message": "Tool Execution Denied: Tool call not allowed due to policy enforcement [No policy applies to the request (denied by default).]"}` on every attempt, and the Lambda target is never invoked.
7. Repeat with a permit naming the FULL session ARN `.../assumed-role/<callerRole>/<S>`: AWS serves that session and denies others; the emulator denies all of them.
