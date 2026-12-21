Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-container-instance-attributes-agent-update-deregister
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-container-instance-attributes-agent-update-deregister
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].registeredResources[*]
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].registeredResources[*].stringSetValue[*]
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].remainingResources[*]
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].remainingResources[*].stringSetValue[*]
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].tags
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].versionInfo.agentHash
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].versionInfo.agentVersion
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].versionInfo.dockerVersion
Issue-Key: ecs|UpdateContainerAgent|2xx->4xx|$.containerInstance
Issue-Key: ecs|UpdateContainerAgent|2xx->4xx|status
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$
Issue-Key: ecs|DescribeContainerInstances|2xx->2xx|$.containerInstances[*].agentUpdateStatus
Issue-Key: ecs|UpdateContainerAgent|4xx->4xx|$.message
Issue-Key: ecs|DeregisterContainerInstance|2xx->2xx|$.containerInstance.agentUpdateStatus
Issue-Key: ecs|DeregisterContainerInstance|2xx->2xx|$.containerInstance.registeredResources[*]
Issue-Key: ecs|DeregisterContainerInstance|2xx->2xx|$.containerInstance.registeredResources[*].stringSetValue[*]
Issue-Key: ecs|DeregisterContainerInstance|2xx->2xx|$.containerInstance.remainingResources[*]
Issue-Key: ecs|DeregisterContainerInstance|2xx->2xx|$.containerInstance.remainingResources[*].stringSetValue[*]
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 39f670ffd7a7d5f0e814e82ef18effc9e9292957

# ECS container-instance agent update and instance resource reporting diverge from AWS

> _Note: this issue was identified against the code base at commit `39f670ffd7a7d5f0e814e82ef18effc9e9292957`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContainerAgent

## Description
SEVEN net-new causes in the container-instance lifecycle: the emulator does not model the container agent update (UpdateContainerAgent refuses the request AWS accepts, agentUpdateStatus is never set, versionInfo never advances), its NoUpdateAvailableException message is emulator-authored, and every ContainerInstance body it serves carries a wrong registered/remaining resource set and an incomplete versionInfo.

AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113). ContainerInstance.versionInfo -> VersionInfo{agentVersion, agentHash, dockerVersion} — the version information reported for the agent and Docker daemon on the instance, i.e. what the registration supplied. ContainerInstance.registeredResources/remainingResources -> list of Resource{name,type,doubleValue,longValue,integerValue,stringSetValue}, with name documented as 'CPU, MEMORY, PORTS, PORTS_UDP, or a user-defined resource' — so an instance reports a PORTS_UDP resource alongside PORTS. ContainerInstance.agentUpdateStatus -> AgentUpdateStatus, documented 'The status of the most recent agent update. If an update wasn't ever requested, this value is NULL.' ContainerInstance.tags -> Tags (returned as an empty list when none are set). UpdateContainerAgent returns 200 with the ContainerInstance when an update is available, and models NoUpdateAvailableException (client, HTTP 400) documented as "There's no update available for this Amazon ECS container agent"; the wire message text for that error class is recorded behavior only. Status/body expectations below are taken from the recorded responses.

Cause 1 of 7: DescribeContainerInstances serves a wrong instance body on every describe: the PORTS resource's stringSetValue has two reserved ports transposed and carries an extra reserved port AWS does not report, the PORTS_UDP Resource entry is absent entirely, tags is absent where AWS returns an empty list, and versionInfo omits agentHash and dockerVersion while agentVersion is a hard-coded emulator value instead of the version the instance registered with. Emulator detail verbatim: "$.containerInstances[0].registeredResources[2].stringSetValue[1]: value_mismatch (expected '2376', got '2375')", "...stringSetValue[5]: extra (expected None, got '51680')", "$.containerInstances[0].registeredResources[3]: missing (expected {'doubleValue': 0.0, 'integerValue': 0, 'longValue': 0, 'name': 'PORTS_UDP', 'stringSetValue': [], 'type': 'STRINGSET'}, got None)", "$.containerInstances[0].tags: missing (expected [], got None)", "$.containerInstances[0].versionInfo.agentHash: missing (... got None)", "$.containerInstances[0].versionInfo.dockerVersion: missing (expected 'DockerVersion: 25.0.8', got None)", "$.containerInstances[0].versionInfo.agentVersion: value_mismatch (expected '1.95.0', got '1.89.3')" — the same defects on remainingResources. The port numbers, agent version/hash and Docker version strings are values the instance's registration supplied, not literals; the requirement is that the response echo the registered versionInfo in full and report the documented resource names (CPU, MEMORY, PORTS, PORTS_UDP) with exactly the reserved-port set the agent registered. Fixture ecs-container-instance-attributes-agent-update-deregister, step task#10.

Cause 2 of 7: UpdateContainerAgent REFUSES an instance for which an update is available. AWS answers 200 with containerInstance.agentUpdateStatus = 'PENDING'; the emulator answers 400. Emulator detail: 'status: expected 200, got 400' and '$.containerInstance: missing (expected {...agentUpdateStatus: PENDING...}, got None)'. Fixture ecs-container-instance-attributes-agent-update-deregister, step task#18.

Cause 3 of 7: because the update is never accepted, the subsequent poll for agentUpdateStatus = 'UPDATED' never converges — replay reports '$: poll capped at 180s'. AWS transitions the instance PENDING -> STAGING -> UPDATED and reports the new agent version. Fixture ecs-container-instance-attributes-agent-update-deregister, step task#19.

Cause 4 of 7: DescribeContainerInstances after the update window still reports no agentUpdateStatus at all and the pre-update versionInfo. Emulator: "$.containerInstances[0].agentUpdateStatus: missing (expected 'UPDATED', got None)" plus "versionInfo.agentVersion: value_mismatch (expected '1.108.3', got '1.89.3')" and the missing agentHash/dockerVersion. Fixture ecs-container-instance-attributes-agent-update-deregister, step task#20.

Cause 5 of 7: when no update IS available the emulator answers the right status and error class but an emulator-authored message. AWS: 'There is no update available for your container agent.' Emulator: 'There is no update available for this Amazon ECS container agent.' The whole sentence is fixed text for this error class — it has no variable part — so any rewording is a divergence. Fixture ecs-container-instance-attributes-agent-update-deregister, step task#21.

Cause 6 of 7: DeregisterContainerInstance returns a containerInstance that likewise lacks agentUpdateStatus ('UPDATED' expected) and carries the Cause-1 resource defects (transposed/extra reserved ports, no PORTS_UDP entry). Fixture ecs-container-instance-attributes-agent-update-deregister, step task#22.

Cause 7 of 7: DescribeContainerInstances after deregistration repeats the same body defects, so the instance's stored state — not one handler's serializer — is wrong. Fixture ecs-container-instance-attributes-agent-update-deregister, step task#23.

Why: a client that drives an agent upgrade gets a 400 where AWS accepts the call, so the upgrade can never be initiated and any workflow that waits for agentUpdateStatus to reach UPDATED hangs forever; a client that reads versionInfo to decide whether an instance needs upgrading sees a fabricated agent version with no hash or Docker version; and a scheduler that reads registeredResources/remainingResources to reserve host ports sees the wrong reserved-port set and no UDP port resource at all, so it will either double-book a UDP port or refuse a placement AWS allows. Error handling is also mis-driven: code matching on the NoUpdateAvailableException message text does not match.

Fix: the ecs crate's container-instance state (the registration path that records versionInfo and builds the registered/remaining Resource list, including the PORTS_UDP entry and the reserved-port set) and the UpdateContainerAgent handler plus its agent-update state machine (accept the update, set agentUpdateStatus PENDING -> UPDATED, advance versionInfo, and raise NoUpdateAvailableException with AWS's sentence only when no update is available); DescribeContainerInstances and DeregisterContainerInstance just replay that state.

Nearest open issue, which does NOT own these clusters: 20261217T071158Z-ecs-6-net-new-causes-awsvpc-placement-ignores.md mentions container instances registering without capability attributes. Replay reports owned_by EMPTY for all seven clusters here, so no open issue carries their replay keys.

Traces: ecs-container-instance-attributes-agent-update-deregister#task#10, #task#18, #task#19, #task#20, #task#21, #task#22, #task#23.

## Evidence
All seven causes are in fixture ecs-container-instance-attributes-agent-update-deregister.

Cause 1 — step task#10, DescribeContainerInstances, 200 expected / 200 actual. Detail verbatim: "$.containerInstances[0].registeredResources[2].stringSetValue[1]: value_mismatch (expected '2376', got '2375')\n$.containerInstances[0].registeredResources[2].stringSetValue[2]: value_mismatch (expected '2375', got '2376')\n$.containerInstances[0].registeredResources[2].stringSetValue[5]: extra (expected None, got '51680')\n$.containerInstances[0].registeredResources[3]: missing (expected {'doubleValue': 0.0, 'integerValue': 0, 'longValue': 0, 'name': 'PORTS_UDP', 'stringSetValue': [], 'type': 'STRINGSET'}, got None)" — repeated identically for remainingResources — "\n$.containerInstances[0].tags: missing (expected [], got None)\n$.containerInstances[0].versionInfo.agentHash: missing (expected '90742cd6', got None)\n$.containerInstances[0].versionInfo.agentVersion: value_mismatch (expected '1.95.0', got '1.89.3')\n$.containerInstances[0].versionInfo.dockerVersion: missing (expected 'DockerVersion: 25.0.8', got None)".

Cause 2 — step task#18, UpdateContainerAgent. Expected status 200, actual 400. Detail: 'status: expected 200, got 400' and "$.containerInstance: missing (expected {'agentConnected': True, 'agentUpdateStatus': 'PENDING', 'attachments': [], 'attributes': [...]}, got None)". Key: service=ecs|UpdateContainerAgent|status=200->400|keys=$.containerInstance,status.

Cause 3 — step task#19, DescribeContainerInstances, 200/200. Detail: "$: poll capped at 180s (expected {'containerInstances': [{'agentConnected': True, 'agentUpdateStatus': 'UPDATED', ...}]})" — the agentUpdateStatus=UPDATED condition never becomes true.

Cause 4 — step task#20, DescribeContainerInstances, 200/200. Detail: "$.containerInstances[0].agentUpdateStatus: missing (expected 'UPDATED', got None)" plus "versionInfo.agentHash: missing (expected '51cd882c', got None)", "versionInfo.agentVersion: value_mismatch (expected '1.108.3', got '1.89.3')", "versionInfo.dockerVersion: missing (expected 'DockerVersion: 25.0.8', got None)" and the Cause-1 resource defects.

Cause 5 — step task#21, UpdateContainerAgent, 400 expected / 400 actual, error class correct. Detail: "$.message: value_mismatch (expected 'There is no update available for your container agent.', got 'There is no update available for this Amazon ECS container agent.')". The sentence is entirely fixed text for NoUpdateAvailableException; there are no request- or state-derived parts.

Cause 6 — step task#22, DeregisterContainerInstance, 200/200. Detail: "$.containerInstance.agentUpdateStatus: missing (expected 'UPDATED', got None)" plus the transposed reserved ports, the extra reserved port and the absent PORTS_UDP Resource on both registeredResources and remainingResources.

Cause 7 — step task#23, DescribeContainerInstances, 200/200. Same agentUpdateStatus, resource-list and tags defects.

Fixed vs variable: 'PORTS'/'PORTS_UDP'/'CPU'/'MEMORY' and Resource.type 'STRINGSET' are fixed; the reserved-port strings, agentVersion, agentHash and dockerVersion are values the instance's registration supplied and are quoted only as this recording's instances. The NoUpdateAvailableException sentence is fixed in full.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture ecs-container-instance-attributes-agent-update-deregister, step task#10: DescribeContainerInstances on the registered instance and compare registeredResources/remainingResources (reserved-port set, presence of a PORTS_UDP entry), tags and versionInfo (agentVersion/agentHash/dockerVersion) with the registration input.
4. Step task#18: call UpdateContainerAgent for that instance — AWS answers 200 with agentUpdateStatus 'PENDING'; the emulator answers 400 with no containerInstance.
5. Steps task#19/task#20: poll DescribeContainerInstances for agentUpdateStatus 'UPDATED' — it never appears (poll capped at 180s) and versionInfo never advances to the updated agent version.
6. Step task#21: call UpdateContainerAgent when no update is available — the 400/NoUpdateAvailableException class is right but the message sentence differs from AWS's.
7. Steps task#22/task#23: DeregisterContainerInstance and describe again — the returned containerInstance repeats the missing agentUpdateStatus and the wrong resource lists.
