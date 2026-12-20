Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance bedrock-agentcore__ec2.delete-capacity-provider-session-unknown-id-rejected-and-instance-kept
Issue-Key: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet|_wait#17|Timeout|raise AssertionError(f"{what}: condition not reached; last read {value!r}")
Issue-Key: bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance|_wait#15|AssertionError|raise AssertionError(f"{what}: condition not reached; last read {value!r}")
Issue-Key: bedrock-agentcore__ec2.delete-capacity-provider-session-unknown-id-rejected-and-instance-kept|_wait#15|Timeout|raise AssertionError(f"{what}: condition not reached; last read {value!r}")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.ec2#AmazonEC2
Issue-Commit: b1d148647e2d46ea7c4a6d96b1008c9ffd301a67

# bedrock-agentcore__ec2: an invoked capacity-provider-backed agent runtime launches no managed EC2 instance, so DescribeInstances(IncludeManagedResources=true) never lists the session's host

> _Note: this issue was identified against the code base at commit `b1d148647e2d46ea7c4a6d96b1008c9ffd301a67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntime

## Description
One root cause behind three failing checks.

Cause 1 of 1: the first InvokeAgentRuntime against an agent runtime bound to an AgentCore capacity provider does not provision the session's hidden managed EC2 instance, so nothing is ever listed for the provider and every assertion about that instance (its id form, its PrivateDnsName, its termination on session delete) is unreachable.

AWS: recorded behavior only (the bedrock-agentcore Smithy model describes the capacity-provider and session operations but not the EC2 side effect). The recording shows that invoking a runtime whose agentRuntimeArn is backed by a capacity provider provisions, in the provider's own subnet, one managed EC2 instance per runtime session; the instance is tagged `bedrock-agentcore:capacity-provider-id` = the provider id and `bedrock-agentcore:runtime-session-id` = the runtime session id, and is returned by ec2 DescribeInstances only when `IncludeManagedResources=true` is set (it is hidden from an ordinary DescribeInstances). The instance id has the `i-` form (`i-[0-9a-f]{8,17}`), its PrivateDnsName is the host name the deployed agent answers with, and exactly one live instance exists per session. DeleteCapacityProviderSession then answers `status` = "Deprovisioning" with `sessionId` echoing the request and `capacityProviderArn` naming the provider, a repeated delete of the same session answers "Deprovisioning" again, and the instance reaches State.Name "terminated".

Emulator: InvokeAgentRuntime answers (the agent reply is returned and `runtimeSessionId` echoes the request), but no instance is ever created: ec2 DescribeInstances with `Filters=[{Name: 'tag:bedrock-agentcore:capacity-provider-id', Values: [<providerId>]}]` and `IncludeManagedResources=True`, paged to the end, returns an empty instance set for the whole wait budget — the replay reports `managed instance listed: condition not reached; last read []`. The two sibling checks that wait on the same instance never get past that wait and end as `Check timed out after 60.0s`.

Why: a client that provisions AgentCore capacity providers cannot observe or operate the compute it is paying for. The session's host is invisible, so nothing can be described, tagged, drained or terminated; DeleteCapacityProviderSession's "Deprovisioning" contract and the instance's transition to "terminated" are unobservable, and a caller's own cleanup ("terminate every instance tagged with my provider") silently finds nothing and leaks or mis-reports capacity.

Note: the open issue 20261216T200854Z-bedrock-agentcore-ec2-a-deployed-agent-runtime-has.md lists these three check ids in its Issue-Trace-Ids, but its causes and replay keys are a different and earlier failure mode (InvokeAgentRuntime answering RuntimeClientError because the agent sandbox has no host network / no host filesystem). Here the invoke succeeds and the divergence is that no managed instance is ever provisioned or listed, which that issue does not key or describe.

Fix: the bedrock-agentcore InvokeAgentRuntime/capacity-provider session path that is supposed to materialise a session's managed instance, and the ec2 DescribeInstances handling of `IncludeManagedResources` so such an instance is returned when (and only when) that flag is set, together with DeleteCapacityProviderSession's teardown that must move it to `terminated`.

Traces: bedrock-agentcore__ec2.first-invoke-provisions-hidden-managed-instance-in-own-subnet, bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance, bedrock-agentcore__ec2.delete-capacity-provider-session-unknown-id-rejected-and-instance-kept.

## Evidence
Expected (recorded AWS run): after `_invoke(...)` of a capacity-provider-backed runtime, `DescribeInstances(Filters=[tag:bedrock-agentcore:capacity-provider-id=<providerId>], IncludeManagedResources=True)` lists exactly one live instance, with an `i-...` id and a PrivateDnsName equal to the host the agent reports; DeleteCapacityProviderSession answers status "Deprovisioning" (and "Deprovisioning" again on a repeat) and the instance reaches State.Name "terminated".

Actual (emulator): `AssertionError: managed instance listed: condition not reached; last read []` (bedrock-agentcore__ec2.delete-capacity-provider-session-answers-deprovisioning-and-terminates-instance, at the `_wait(..., lambda found: len(found) >= 1, 120.0, "managed instance listed")` after the invoke). The two sibling checks waiting on the same instance report `Check timed out after 60.0s` without ever observing one.

## Steps to Reproduce
1. Build and boot the emulator and replay simparity-behavioral-aws-v1.
2. Create a VPC/subnet/security group, an S3-hosted agent bundle, an operator role (BedrockAgentCoreRuntimeInstancesOperatorRolePolicy) and an execution role.
3. bedrock-agentcore-control: CreateCapacityProvider over that subnet/group with instance type m5.large, then CreateAgentRuntime referencing the provider.
4. bedrock-agentcore: InvokeAgentRuntime with a fresh runtimeSessionId (retrying the 409 answered while the session provisions).
5. ec2: DescribeInstances with Filters=[{'Name': 'tag:bedrock-agentcore:capacity-provider-id', 'Values': [<providerId>]}] and IncludeManagedResources=True. The emulator returns no instances; AWS returns the one managed instance hosting the session.
6. bedrock-agentcore: DeleteCapacityProviderSession(capacityProviderId, sessionId) and re-describe — AWS answers status 'Deprovisioning' and the instance becomes 'terminated'.
