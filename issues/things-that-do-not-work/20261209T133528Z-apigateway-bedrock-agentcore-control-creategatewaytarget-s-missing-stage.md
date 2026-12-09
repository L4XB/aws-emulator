Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__bedrock-agentcore-control.gateway-target-for-rest-api-without-stage-rejected apigateway__bedrock-agentcore-control.rest-stage-target-without-stage-rejected
Issue-Key: apigateway__bedrock-agentcore-control.gateway-target-for-rest-api-without-stage-rejected|run#34|AssertionError|assert got == want, f"a REST API target without a stage was answered {got!r}, expected {want!r}"
Issue-Key: apigateway__bedrock-agentcore-control.rest-stage-target-without-stage-rejected|run#33|AssertionError|assert got == expected, (
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway__bedrock-agentcore-control: CreateGatewayTarget's missing-stage ValidationException names 'targetConfiguration.stage' instead of the nested 'targetConfiguration.mcp.apiGateway.stage' path

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
Cause 1 of 1: the ValidationException raised when a REST-API gateway target omits its stage names the wrong member path.
AWS: CreateGatewayTarget refuses a target configuration whose API Gateway stage is absent with ValidationException and AWS's standard constraint message: '1 validation error detected: Value null at '<member path>' failed to satisfy constraint: Member must not be null'. The member path is the FULL path of the offending member inside the input shape — here 'targetConfiguration.mcp.apiGateway.stage' — with the fixed text around it; the count ('1 validation error detected') and the 'Member must not be null' clause are fixed.
Emulator: answers ValidationException with the path truncated to 'targetConfiguration.stage', so the message points at a member that does not exist in the request shape.
Why: the member path is the only machine-usable part of AWS's validation message — SDK users, form validators and CI assertions read it to locate the offending field. A truncated path sends a caller looking for a 'stage' member at the top of targetConfiguration, which has none, and tests matching AWS's message fail.
Fix: the CreateGatewayTarget input validation's error rendering — build the member path from the full traversal of the input shape (targetConfiguration -> mcp -> apiGateway -> stage) rather than from the top-level member alone.
Traces: apigateway__bedrock-agentcore-control.gateway-target-for-rest-api-without-stage-rejected, apigateway__bedrock-agentcore-control.rest-stage-target-without-stage-rejected.

## Evidence
Behavioral suite, both under '### apigateway__bedrock-agentcore-control', verdict [mismatch], neither 'ALREADY FILED' nor 'OWNED by'.

  gateway-target-for-rest-api-without-stage-rejected — AssertionError: a REST API target without a stage was answered ('ValidationException', "1 validation error detected: Value null at 'targetConfiguration.stage' failed to satisfy constraint: Member must not be null"), expected ('ValidationException', "1 validation error detected: Value null at 'targetConfiguration.mcp.apiGateway.stage' failed to satisfy constraint: Member must not be null")
  rest-stage-target-without-stage-rejected — AssertionError: CreateGatewayTarget naming no stage answered ('ValidationException', "1 validation error detected: Value null at 'targetConfiguration.stage' failed to satisfy constraint: Member must not be null")

Gateway/target ids and the REST API id in these runs are per-run values; the member path inside the message is the requirement.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Create a REST API with a method and a deployed stage, create a bedrock-agentcore-control Gateway, then CreateGatewayTarget whose targetConfiguration.mcp.apiGateway names the REST API but omits 'stage'.
3. Expect ValidationException "1 validation error detected: Value null at 'targetConfiguration.mcp.apiGateway.stage' failed to satisfy constraint: Member must not be null"; actual the same sentence with the path 'targetConfiguration.stage'.
