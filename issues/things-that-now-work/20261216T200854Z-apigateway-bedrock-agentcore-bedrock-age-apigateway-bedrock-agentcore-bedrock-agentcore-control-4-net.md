Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-mcp-and-custom-targets-forward-to-an-iam-stage apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-rest-stage-target-caller-credentials-outbound-rejected apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-rest-stage-wildcard-filter-exposes-each-resource-method apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-path-outside-role-grant-rejected-by-the-stage
Issue-Key: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-mcp-and-custom-targets-forward-to-an-iam-stage|run#28|AssertionError|assert rejected == ("ValidationException", _ENUM_REFUSAL), (
Issue-Key: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-rest-stage-target-caller-credentials-outbound-rejected|run#14|AssertionError|raise AssertionError(f"CALLER_IAM_CREDENTIALS was accepted: status {accepted['status']!r}")
Issue-Key: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-rest-stage-wildcard-filter-exposes-each-resource-method|run#21|AssertionError|assert sorted(listed) == expected, f"tools/list advertised {listed!r}, expected {expected!r}"
Issue-Key: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-path-outside-role-grant-rejected-by-the-stage|_post_until#34|Timeout|time.sleep(min(2 ** attempt, 15))
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# apigateway__bedrock-agentcore__bedrock-agentcore-control: 4 net-new gateway causes — enum-refusal value set is unsorted, CALLER_IAM_CREDENTIALS outbound is accepted, a wildcard method filter over-advertises tools, and the role-grant path check never settles

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
Four independent root causes in the bedrock-agentcore gateway surface exercised through an API Gateway REST stage.

Cause 1 of 4: the ValidationException for an out-of-set enum lists the enum value set in model declaration order instead of AWS's sorted order.
AWS: Smithy — CreateGatewayTarget targetConfiguration.http.passthrough.protocolType is an enum; a value outside the set draws ValidationException (400) whose message is the standard constraint sentence "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]", and AWS renders <values> sorted (recorded: [A2A, CUSTOM, INFERENCE, MCP]). Fixed text is everything but <value>, <member path> and the value list; <value> and <member path> come from the request, the list from the model.
Emulator: same code and sentence but the list is "[MCP, A2A, INFERENCE, CUSTOM]" — declaration order.
Why: a client that asserts on, logs or diffs the refusal message (and any test that pins AWS's wording) sees a different message for the same rejected input.
Fix: the shared enum-constraint message formatter used by the gateway-target validation layer — sort the value set before rendering.
Traces: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-mcp-and-custom-targets-forward-to-an-iam-stage.

Cause 2 of 4: an outbound passthrough target configured with CALLER_IAM_CREDENTIALS is created instead of refused.
AWS: recorded behavior only — a gateway target whose outbound credential provider is CALLER_IAM_CREDENTIALS is refused by CreateGatewayTarget; the recording shows the create never produces a target.
Emulator: the create is accepted and the target reports status 'CREATING'.
Why: a caller believes the gateway will forward the caller's own IAM credentials outbound; the target then exists and is invoked with a credential mode AWS never grants, so the behavior cannot be reproduced against real AWS.
Fix: CreateGatewayTarget's credential-provider validation.
Traces: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-rest-stage-target-caller-credentials-outbound-rejected.

Cause 3 of 4: a REST-API target with a wildcard method filter advertises a tool for a resource/method pair the filter does not expose.
AWS: recorded behavior only — tools/list for the target exposes exactly one tool per resource+method the filter selects (recorded: dropCrate, readCrate, readLid).
Emulator: tools/list also advertises 'crates___listCrates'.
Why: an MCP client discovers and calls an operation the gateway filter was written to exclude.
Fix: the wildcard-filter expansion in the gateway's REST/API-Gateway target tool-spec builder.
Traces: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-rest-stage-wildcard-filter-exposes-each-resource-method.

Cause 4 of 4: the path-outside-role-grant scenario never reaches a verdict.
AWS: recorded behavior only — the recorded run completes: a passthrough call to a path outside the gateway role's grant is refused by the stage.
Emulator: the check is killed at its 60 s budget with nothing graded, so the gateway/stage bring-up or the call never settles.
Why: the whole authorization boundary between a gateway passthrough target and an IAM-authorized stage is unverifiable, and a client polling for readiness hangs.
Fix: whichever step of gateway/target readiness does not settle (gateway target status progression and the passthrough request path).
Traces: apigateway__bedrock-agentcore__bedrock-agentcore-control.gateway-passthrough-path-outside-role-grant-rejected-by-the-stage.

## Evidence
Cause 1 — expected ('ValidationException', "1 validation error detected: Value 'GRPC' at 'targetConfiguration.http.passthrough.protocolType' failed to satisfy constraint: Member must satisfy enum value set: [A2A, CUSTOM, INFERENCE, MCP]"); got the same code/sentence with "[MCP, A2A, INFERENCE, CUSTOM]".
Cause 2 — AssertionError: CALLER_IAM_CREDENTIALS was accepted: status 'CREATING' (a refusal was expected).
Cause 3 — AssertionError: tools/list advertised {'crates___listCrates', 'crates___dropCrate', 'crates___readCrate', 'crates___readLid'}, expected ['crates___dropCrate', 'crates___readCrate', 'crates___readLid'].
Cause 4 — Error: Check timed out after 60.0s.

## Steps to Reproduce
1. CreateGateway + CreateGatewayTarget with targetConfiguration.http.passthrough.protocolType='GRPC' and read the ValidationException message (cause 1).
2. CreateGatewayTarget whose outbound credential provider is CALLER_IAM_CREDENTIALS (cause 2).
3. Create an API Gateway REST API with several methods, front it with a gateway target using a wildcard method filter, then call tools/list (cause 3).
4. Replay gateway-passthrough-path-outside-role-grant-rejected-by-the-stage end to end (cause 4).
