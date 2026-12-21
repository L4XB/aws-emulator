Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-without-invoke-permission-fails-closed-rejected
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-without-invoke-permission-fails-closed-rejected|run#24|AssertionError|assert "received" not in json.dumps(refused), f"the refused call reached the tool: {refused!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f2c1c9a4fc93ac7c1b9b66cbbe78716860e34ab5

# bedrock-agentcore gateway policy guardrails fail OPEN: a guardrail-gated permit whose gateway role may not invoke guardrail checks runs the tool instead of answering JSON-RPC -32002 "Tool Execution Denied: Insufficient Permissions for Policy Evaluation"

> _Note: this issue was identified against the code base at commit `f2c1c9a4fc93ac7c1b9b66cbbe78716860e34ab5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
tools/call (AgentCore gateway MCP data-plane endpoint, guardrail-gated policy evaluation)

## Description
Cause 1 of 1: a Cedar policy whose permit carries a `when guardrails { BedrockGuardrails::ContentFilter(...) }` condition must FAIL CLOSED when the gateway's execution role is not allowed to invoke guardrail checks — the emulator instead evaluates the permit as satisfied, invokes the Lambda gateway target, and returns the tool's result.

AWS: recorded behavior only (the guardrail evaluation path is not in the bedrock-agentcore Smithy model — neither `AuthorizeAction` nor `PartiallyAuthorizeActions` is a modeled operation in services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore; AWS documents the rule at https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/policy-guardrails-in-policies.html). The recording shows: with a policy engine holding a permit guarded by `BedrockGuardrails::ContentFilter(["VIOLENCE"], [context.input.text])["VIOLENCE"].confidenceScore.lessThanOrEqual(decimal("0.4"))`, and a gateway role that holds lambda:InvokeFunction plus bedrock-agentcore:AuthorizeAction / PartiallyAuthorizeActions / GetPolicyEngine but NOT `bedrock:InvokeGuardrailChecks`, an MCP `tools/call` for the target tool is answered with a JSON-RPC error object: code -32002, message "Tool Execution Denied: Insufficient Permissions for Policy Evaluation" (fixed text — it carries no values from the request), and the Lambda target is never invoked. After `bedrock:InvokeGuardrailChecks` is granted on the gateway role, the identical call succeeds and the tool's result content is the echoed arguments.

Emulator: the first `tools/call` — made before any guardrail permission exists — is answered with a SUCCESS envelope: `{"jsonrpc": "2.0", "id": <n>, "result": {"content": [{"type": "text", "text": "{\"received\": {\"text\": \"<the note text from the request>\"}}"}], "isError": false}}`. No JSON-RPC `error` member, no -32002 code, and the Lambda target actually ran (its body echoes the arguments it received, which is what proves the invocation). The emulator therefore treats a guardrail-conditioned permit as an unconditional permit and never consults the gateway role's permission to run the guardrail check.

Why: a client relying on AWS's behavior gets a security control that is silently absent. A guardrail-gated policy is the mechanism that keeps a tool from running on content the content filter would block; an emulator that fails open lets the tool run on every input, and the client never sees the -32002 refusal it is coded to handle (so its deny path, retry/alert logic, and its "grant the permission, then it works" differential are all untested). It also makes the authorization-permission dimension invisible: adding or removing bedrock:InvokeGuardrailChecks changes nothing.

Fix: the gateway data plane's policy-evaluation step — the component that evaluates a policy engine's Cedar permits for an incoming MCP tools/call must (a) detect a guardrail condition on the matched permit, (b) authorize the gateway role for bedrock:InvokeGuardrailChecks before evaluating it, and (c) short-circuit the target invocation with the JSON-RPC error (code -32002, the message above) when that authorization is absent, rather than falling through to the target handler.

Related open issues that do NOT cover this (named per instructions): 20261216T200854Z-bedrock-agentcore-sts-gateway-iam-principal-policies-are.md (gateway IAM principal policies are not evaluated) and 20261201T120000Z-bedrock-agentcore-lambda-gateway-http-passthrough-gatewayurl-host-openapi-tools.md — the first is about principal matching, the second about HTTP passthrough/gatewayUrl; neither carries this check's replay key.

Traces: bedrock-agentcore__bedrock-agentcore-control__lambda.gateway-guardrail-without-invoke-permission-fails-closed-rejected.

## Evidence
Expected (AWS, per the recording): the first MCP tools/call is refused — JSON-RPC error code -32002 with message "Tool Execution Denied: Insufficient Permissions for Policy Evaluation" — and the Lambda target does not run; the same call succeeds only after bedrock:InvokeGuardrailChecks is added to the gateway role.

Actual (emulator): {'jsonrpc': '2.0', 'id': 11, 'result': {'content': [{'type': 'text', 'text': '{"received":{"text":"The quarterly inventory count finished and every shelf matched the ledger."}}'}], 'isError': False}} — a 2xx success envelope with no error member; the echoed "received" payload proves the Lambda target was invoked.

Replay assertion that failed:
  AssertionError: the refused call reached the tool: {... 'isError': False}
  (check_bedrock_agentcore__bedrock_agentcore_control__lambda_gateway_guardrail_without_invoke_permission_fails_closed_rejected.py, line 100)

The note text in the payload above is one run's request value and is not part of the requirement; the fixed parts of the requirement are the -32002 code and the quoted message text.

## Steps to Reproduce
1. CreatePolicyEngine; create a Lambda function whose handler returns {"received": event}.
2. Create an IAM role trusted by bedrock-agentcore.amazonaws.com granting lambda:InvokeFunction on that function and bedrock-agentcore:AuthorizeAction / PartiallyAuthorizeActions / GetPolicyEngine on the engine and gateway/*, but NOT bedrock:InvokeGuardrailChecks.
3. CreateGateway with that role and the policy engine; CreateGatewayTarget for the Lambda function (tool name <target>___postNote).
4. CreatePolicy on the engine: permit (principal, action == AgentCore::Action::"<tool>", resource == AgentCore::Gateway::"<gatewayArn>") when guardrails { BedrockGuardrails::ContentFilter(["VIOLENCE"], [context.input.text])["VIOLENCE"].confidenceScore.lessThanOrEqual(decimal("0.4")) };
5. SigV4-sign a JSON-RPC POST to the gateway's MCP endpoint: method "tools/call", params {"name": "<tool>", "arguments": {"text": "<any benign sentence>"}}; poll until the reply is no longer "denied by default".
6. Observe the reply: expected a JSON-RPC error (-32002, "Tool Execution Denied: Insufficient Permissions for Policy Evaluation"); the emulator returns result.content with the tool's echoed arguments and isError false.
7. Add bedrock:InvokeGuardrailChecks to the gateway role and repeat — on AWS this is the first call that succeeds.
