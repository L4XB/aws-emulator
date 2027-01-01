Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-container-instance-attributes-agent-update-deregister
Issue-Step: task#18
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-container-instance-attributes-agent-update-deregister
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateContainerAgent|2xx->4xx|$.containerInstance
Issue-Key: ecs|UpdateContainerAgent|2xx->4xx|status
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].agentUpdateStatus
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].versionInfo.agentVersion
Issue-Key: ecs|DeregisterContainerInstance|2xx->2xx|$.containerInstance.agentUpdateStatus
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b188f4a1b0954c29a40a760987f25eefe41e28f9

# ecs: container agent update lifecycle diverges - UpdateContainerAgent refuses and agentUpdateStatus is never recorded

> _Note: this issue was identified against the code base at commit `b188f4a1b0954c29a40a760987f25eefe41e28f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContainerAgent

## Description
4 causes. The emulator does not model the ECS container-agent update at all: the UpdateContainerAgent call itself is refused, and the ContainerInstance.agentUpdateStatus member is never populated by any operation that returns a container instance, so the whole agent-update lifecycle is unobservable. All four causes are net-new: the replay marks none of these clusters with a stub_path or an owned_by.

Cause 1 of 4: UpdateContainerAgent on a registered, agent-connected container instance answers HTTP 400 instead of 200 with the updated container instance.
  AWS: Smithy (ecs, AmazonEC2ContainerServiceV20141113): UpdateContainerAgent input {cluster: String, containerInstance: String (required)}, output {containerInstance: ContainerInstance}; modelled errors ClientException, ClusterNotFoundException, InvalidParameterException, MissingVersionException, NoUpdateAvailableException, UpdateInProgressException (all client, httpError 400), AccessDeniedException (403), ServerException (500). Recorded behavior: against a container instance that is registered, agentConnected true, and running an agent version behind the recommended one, UpdateContainerAgent answers HTTP 200 and returns the container instance with agentUpdateStatus 'PENDING' (ContainerInstance.agentUpdateStatus targets the AgentUpdateStatus enum = PENDING | STAGING | STAGED | UPDATING | UPDATED | FAILED), agentConnected true, attachments [], and the host's full attribute set. The specific attribute values, ami-id and availability zone in the recording are environment values, not requirements; the requirement is a 200 carrying the containerInstance with agentUpdateStatus set to the first state of the update.
  Emulator: HTTP 400, with no containerInstance member in the body at all ('status: expected 200, got 400' and '$.containerInstance: missing'). The replay detail does not carry the refusal's __type, so the exact error class the emulator chose is not recorded here. Hypothesis: the handler never evaluates the update and falls through to a blanket refusal - the open behavioral issue 20270101T022308Z-ecs-5-net-new-causes-awsvpctrunking-hosts-register.md (cause 2 of 5) reports the same handler answering NoUpdateAvailableException on an arm64 host where ClientException 'Update not supported on Arm architecture.' is required, i.e. the version comparison is the only branch that exists. That issue carries a behavioral check key, not this fixture step, so this wire cluster is not covered by it.
  Why: a client that triggers an agent upgrade across its fleet gets a hard refusal instead of an accepted update, so fleet-maintenance automation cannot roll the agent forward and cannot distinguish 'refused' from 'nothing to do'.
  Fix: the UpdateContainerAgent handler and the container-instance state it must mutate (the agent-update state machine that sets agentUpdateStatus and later advances versionInfo.agentVersion).
  Traces: ecs-container-instance-attributes-agent-update-deregister#task#18.

Cause 2 of 4: DescribeContainerInstances omits agentUpdateStatus and never advances versionInfo.agentVersion after an agent update was requested.
  AWS: Smithy: ContainerInstance.agentUpdateStatus (AgentUpdateStatus enum), documented 'The status of the most recent agent update. If an update wasn't ever requested, this value is NULL.' - so once an update HAS been requested the member must be present, and ContainerInstance.versionInfo (VersionInfo.agentVersion) is 'The version number of the Amazon ECS container agent.' Recorded behavior: after the agent update completes, DescribeContainerInstances reports containerInstances[0].agentUpdateStatus 'UPDATED' and versionInfo.agentVersion advanced to the recommended agent version the update installed. The recording's literal version string is the agent version of that recorded environment and is not itself a requirement; the requirement is that the member is present with the terminal AgentUpdateStatus value and that agentVersion is the post-update version rather than the version the instance registered with.
  Emulator: '$.containerInstances[0].agentUpdateStatus: missing (expected UPDATED, got None)' and '$.containerInstances[0].versionInfo.agentVersion: value_mismatch' - the agentVersion is still the one the instance registered with, unchanged by the update.
  Why: a client polling DescribeContainerInstances to learn whether an agent upgrade landed can never observe the transition; the member it is documented to read is absent and the version never moves, so the instance looks permanently un-upgraded.
  Fix: the container-instance state and the DescribeContainerInstances serializer - agentUpdateStatus must be stored and emitted once an update has been requested, and versionInfo.agentVersion must be advanced when the update reaches its terminal state.
  Traces: ecs-container-instance-attributes-agent-update-deregister#task#20.

Cause 3 of 4: DeregisterContainerInstance's returned containerInstance omits agentUpdateStatus.
  AWS: Smithy: DeregisterContainerInstance input {cluster, containerInstance (required), force}, output {containerInstance: ContainerInstance}. Recorded behavior: the container instance returned by the deregistration carries the same agentUpdateStatus the instance held at deregistration time ('UPDATED' after a completed update) - the response is a snapshot of the instance, so every member the instance carries must appear on it.
  Emulator: HTTP 200 but '$.containerInstance.agentUpdateStatus: missing (expected UPDATED, got None)'.
  Why: a client that captures the deregistration response as the final record of a retired host loses the agent-update state of that host.
  Fix: the DeregisterContainerInstance response serializer, over the same container-instance state cause 2 names. Listed as its own cause because it is a distinct operation and a distinct replay step a fixer must re-run.
  Traces: ecs-container-instance-attributes-agent-update-deregister#task#22.

Cause 4 of 4: DescribeContainerInstances on the deregistered instance still omits agentUpdateStatus.
  AWS: Smithy/recorded behavior as in cause 2 - describing the instance after deregistration still reports containerInstances[0].agentUpdateStatus 'UPDATED'; deregistration does not clear the agent-update record.
  Emulator: '$.containerInstances[0].agentUpdateStatus: missing (expected UPDATED, got None)'.
  Why: the post-deregistration read a client uses to confirm the retired host's final state is missing the agent-update field.
  Fix: same component as cause 2 (the container-instance state and the DescribeContainerInstances serializer) on the post-deregistration read path. Listed separately because it is a separate replay step; a fixer must re-run it to confirm the field survives deregistration.
  Traces: ecs-container-instance-attributes-agent-update-deregister#task#23.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up true, score 96.0%, 91/2308 steps mismatched, 39 divergence clusters). All four clusters below report owned_by [] and stub_path "" - none is already filed.

[mismatch] UpdateContainerAgent - fixture ecs-container-instance-attributes-agent-update-deregister, step task#18, expected 200 / actual 400:
  status: expected 200, got 400
  $.containerInstance: missing (expected the container instance with agentConnected True, agentUpdateStatus 'PENDING', attachments [] and the host attribute list, got None)

[mismatch] DescribeContainerInstances - same fixture, step task#20, 200 -> 200:
  $.containerInstances[0].agentUpdateStatus: missing (expected 'UPDATED', got None)
  $.containerInstances[0].versionInfo.agentVersion: value_mismatch (expected the post-update agent version, got the version the instance registered with)

[mismatch] DeregisterContainerInstance - same fixture, step task#22, 200 -> 200:
  $.containerInstance.agentUpdateStatus: missing (expected 'UPDATED', got None)

[mismatch] DescribeContainerInstances - same fixture, step task#23, 200 -> 200:
  $.containerInstances[0].agentUpdateStatus: missing (expected 'UPDATED', got None)

Model basis: smithy_query on the ECS model - UpdateContainerAgent {cluster, containerInstance(required)} -> {containerInstance}; ContainerInstance.agentUpdateStatus -> AgentUpdateStatus enum [PENDING, STAGING, STAGED, UPDATING, UPDATED, FAILED] documented 'The status of the most recent agent update. If an update wasn't ever requested, this value is NULL.'; ContainerInstance.versionInfo -> VersionInfo.agentVersion.

## Steps to Reproduce
1. Replay fixture ecs-container-instance-attributes-agent-update-deregister.
2. Step task#18 - UpdateContainerAgent(cluster, containerInstance=<registered instance ARN>): the emulator answers HTTP 400 with no containerInstance; the recording is HTTP 200 returning the instance with agentUpdateStatus 'PENDING'.
3. Step task#20 - DescribeContainerInstances on that instance: agentUpdateStatus is absent (expected 'UPDATED') and versionInfo.agentVersion is still the registration-time version instead of the post-update version.
4. Step task#22 - DeregisterContainerInstance on that instance: the returned containerInstance omits agentUpdateStatus (expected 'UPDATED').
5. Step task#23 - DescribeContainerInstances again: containerInstances[0].agentUpdateStatus is still absent (expected 'UPDATED').
Equivalently by hand: register a container instance, call UpdateContainerAgent on it, then DescribeContainerInstances / DeregisterContainerInstance and read agentUpdateStatus and versionInfo.agentVersion.
