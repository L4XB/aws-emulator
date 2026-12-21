Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance
Issue-Key: bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance|_wait#15|Timeout|raise AssertionError(f"{what}: condition not reached; last read {value!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.ec2#AmazonEC2
Issue-Commit: eb0a2f3eaf0f609a4b34653a099fcd687f49721c

# bedrock-agentcore__ec2: the DeleteCapacityProviderSession flow never settles — the deprovisioning answer and the instance termination never arrive

> _Note: this issue was identified against the code base at commit `eb0a2f3eaf0f609a4b34653a099fcd687f49721c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCapacityProviderSession

## Description
Cause 1 of 1: the capacity-provider session lifecycle (create provider -> READY, create runtime on it -> READY, invoke, DeleteCapacityProviderSession, instance terminates) never completes.
AWS: recorded behavior only — every call in the flow is answered promptly: CreateCapacityProvider returns an id of `<name>-<10 chars>` and an ARN `arn:<partition>:bedrock-agentcore:<region>:<account>:capacity-provider/<id>`, the provider leaves CREATING for READY, CreateAgentRuntime on that provider leaves CREATING for READY, InvokeAgentRuntime answers once the session is provisioned (answering RetryableConflictException while it provisions), and DeleteCapacityProviderSession answers a deprovisioning state after which the provider's tagged EC2 instance reaches `terminated`.
Emulator: the check never reaches an assertion — `Error: Check timed out after 60.0s`, so one of those states never converges: the provider never leaves CREATING, the runtime never leaves CREATING/UPDATING, InvokeAgentRuntime keeps answering RetryableConflictException, or the session delete never terminates the managed instance. The suite's sibling checks on the same surface fail as mismatches (they reach assertions), so the hang is specific to this positive delete path.
Why: a client that ends a runtime session blocks forever instead of seeing the session move to deprovisioning and its managed instance released, so it can neither reclaim the capacity nor detect that the session is gone.
Fix: the DeleteCapacityProviderSession handler and the session/instance state machine behind it (and whichever of the CreateCapacityProvider / CreateAgentRuntime status transitions does not settle); identify the non-settling call from the hang and make it reach a terminal state.
Traces: bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance. The open issue 20261220T153922Z-bedrock-agentcore-ec2-a-capacity-provider-backed-runtime.md owns the sibling checks (unknown-session-id refusal, hidden managed instance) but does not carry this check's replay key.

## Evidence
bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance:
  'Error: Check timed out after 60.0s' (no assertion reached)
  The check's waits are: capacity provider leaves CREATING (expects READY), agent runtime leaves CREATING/UPDATING (expects READY), invoke retries past RetryableConflictException, then DeleteCapacityProviderSession followed by every provider-tagged instance reaching 'terminated'.

## Steps to Reproduce
Replay the behavioral suite and re-run the check id in trace_ids.

1. CreateCapacityProvider (m5.large, own subnet, operator role) and poll GetCapacityProvider until it leaves CREATING — expect READY.
2. CreateAgentRuntime with capacityProviderConfiguration naming that provider and poll GetAgentRuntime until it leaves CREATING/UPDATING — expect READY.
3. InvokeAgentRuntime with a fresh runtimeSessionId until it answers (RetryableConflictException while provisioning).
4. DeleteCapacityProviderSession(capacityProviderId=<id>, sessionId=<session>) and poll DescribeInstances (IncludeManagedResources=true, filtered on the provider-id tag) until every instance reads 'terminated'. Observe that the flow never completes inside the budget.
