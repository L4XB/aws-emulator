Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__stepfunctions.gateway-target-pinning-one-operation-to-two-state-machines-rejected
Issue-Key: bedrock-agentcore__stepfunctions.gateway-target-pinning-one-operation-to-two-state-machines-rejected|_refusal#16|AssertionError|raise AssertionError(f"a target pinning StartExecution twice was accepted: {made.get('status')!r}")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__stepfunctions: a gateway target pinning one operation to two state machines is created instead of refused

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGatewayTarget

## Description
Cause 1 of 1: a Step Functions gateway target that pins the same operation (StartExecution) to two different state machines is accepted.
AWS: recorded behavior only — the operation-to-state-machine pinning must be unambiguous; a target configuration naming StartExecution twice is refused and no target is created.
Emulator: CreateGatewayTarget is accepted and the target reports status 'CREATING'.
Why: the gateway ends up with an ambiguous routing table; a tools/call for that operation reaches an arbitrary state machine, and the caller never sees the refusal AWS gives at configuration time.
Fix: CreateGatewayTarget's Step Functions target configuration validation (duplicate operation pinning).
Traces: bedrock-agentcore__stepfunctions.gateway-target-pinning-one-operation-to-two-state-machines-rejected.

## Evidence
AssertionError: a target pinning StartExecution twice was accepted: 'CREATING' (a refusal was expected).

## Steps to Reproduce
1. Create two Step Functions state machines.
2. CreateGateway, then CreateGatewayTarget whose Step Functions configuration pins StartExecution to both state machines.
3. The create is accepted with status 'CREATING' instead of being refused.
