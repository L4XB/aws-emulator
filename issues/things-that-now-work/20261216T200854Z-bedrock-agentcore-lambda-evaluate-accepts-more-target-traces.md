Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.evaluate-eleven-target-traces-rejected-ten-reach-the-lambda bedrock-agentcore__lambda.harness-before-invocation-message-count-survives-context-truncation
Issue-Key: bedrock-agentcore__lambda.evaluate-eleven-target-traces-rejected-ten-reach-the-lambda|_refusal#14|AssertionError|raise AssertionError(f"expected Evaluate to be refused, it answered {answer!r}")
Issue-Key: bedrock-agentcore__lambda.harness-before-invocation-message-count-survives-context-truncation|run#38|AssertionError|assert small == {"count": 3, "kept": [f"user:alpha{tag}", f"assistant:bravo{tag}",
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__lambda: Evaluate accepts more target traces than the cap and the pre-invocation harness hook receives no message count (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Evaluate

## Description
Two independent root causes in the Lambda-backed evaluator/harness surface. (The other 18 failures under this service heading are owned by 20261201T120000Z-bedrock-agentcore-lambda-gateway-http-passthrough-gatewayurl-host-openapi-tools.md and are not re-filed here.)

Cause 1 of 2: Evaluate accepts eleven target traces instead of refusing past the ten-trace cap.
AWS: recorded behavior only — ten target traces reach the evaluator Lambda and an eleventh-trace request is refused; the recorded run shows exactly ten scored results and a refusal for the over-cap call. (The Smithy model caps evaluators and insights at 10 per request; the target-trace cap is the recorded service rule.)
Emulator: the eleven-trace Evaluate is accepted with HTTP 200 and returns an evaluationResults entry per trace.
Why: a caller exceeds the per-request trace quota silently here and is refused in production; its batching logic is never exercised.
Fix: Evaluate's target-trace count validation.
Traces: bedrock-agentcore__lambda.evaluate-eleven-target-traces-rejected-ten-reach-the-lambda.

Cause 2 of 2: the before-invocation harness hook receives no message count.
AWS: recorded behavior only — the hook payload carries the request's message count alongside the kept messages and the truncation flag, and the count survives context truncation.
Emulator: the hook saw {'count': None, 'kept': [...3 messages...], 'truncated': False} — the count member is absent/null.
Why: a harness that sizes or logs the conversation from the hook payload gets nothing, and the truncation contract it is meant to observe cannot be checked.
Fix: the before-invocation hook payload builder in the harness invocation path.
Traces: bedrock-agentcore__lambda.harness-before-invocation-message-count-survives-context-truncation.

## Evidence
Cause 1 — "expected Evaluate to be refused, it answered {'HTTPStatusCode': 200, 'evaluationResults': [ ... one entry per trace ... ]}".
Cause 2 — "a three-message request reached the hook as {'count': None, 'kept': ['user:...', 'assistant:...', 'user:...'], 'truncated': False}".

## Steps to Reproduce
1. Create a code-based evaluator backed by a Lambda function and call Evaluate with eleven target traces (cause 1).
2. Invoke an agent runtime with a before-invocation harness hook and a three-message conversation; read the payload the hook received (cause 2).
