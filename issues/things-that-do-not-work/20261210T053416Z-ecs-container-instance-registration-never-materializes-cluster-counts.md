Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-container-instance-attributes-agent-update-deregister
Issue-Step: setup#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-container-instance-attributes-agent-update-deregister
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeClusters|2xx->2xx|$
Issue-Key: ecs|DescribeClusters|2xx->2xx|$.clusters[*].registeredContainerInstancesCount
Issue-Key: ecs|ListContainerInstances|2xx->2xx|$.containerInstanceArns[*]
Issue-Key: ecs|ListAttributes|2xx->2xx|$.attributes[*]
Issue-Key: ecs|ListAttributes|2xx->2xx|$.attributes[*].value
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa

# ECS container-instance registration never materializes: cluster counts, listings and attributes stay empty

> _Note: this issue was identified against the code base at commit `fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusters

## Description
Three net-new ECS causes found by the wire replay of this checkout. They are bundled because they are the same container-instance registration surface of the ecs crate, but they are THREE independent read paths and all three must be closed before this issue is submitted.

Cause 1 of 3: DescribeClusters never counts a registered container instance.
AWS: Smithy com.amazonaws.ecs#DescribeClusters -> Cluster.registeredContainerInstancesCount is the number of container instances registered into the cluster, including those in ACTIVE and DRAINING status. Once an EC2 instance running the agent registers into the cluster, that count becomes the number of registered instances (1 here) and stays there until the instance is deregistered.
Emulator: the cluster is returned ACTIVE with registeredContainerInstancesCount 0 forever - the replay polled 31 times over the fixture's 180s budget and the value never left 0.
Why: registeredContainerInstancesCount is the signal every client uses to decide a cluster has capacity before it places EC2-launch-type work. A caller waiting for capacity waits forever and then reports the cluster as having no instances.
Fix: ECS container-instance registration in the ecs crate's state - registering a container instance must be recorded against its cluster and counted by the DescribeClusters reader.
Traces: ecs-container-instance-attributes-agent-update-deregister#setup#8.

Cause 2 of 3: ListContainerInstances lists nothing for a cluster that has a registered instance.
AWS: Smithy com.amazonaws.ecs#ListContainerInstances is @paginated (items containerInstanceArns) and returns the ARN of every container instance in the named cluster that matches the optional status/filter; a cluster with one registered instance returns one ARN.
Emulator: answers 200 with containerInstanceArns absent/empty ($.containerInstanceArns[0] missing), so the instance is invisible.
Why: the container-instance ARN is the handle for DescribeContainerInstances, UpdateContainerInstancesState, PutAttributes and DeregisterContainerInstance. With an empty listing a client cannot address the instance at all and the whole agent-update/drain/deregister lifecycle is unreachable.
Fix: the ListContainerInstances handler and the container-instance registry it reads in the ecs crate's state.
Traces: ecs-container-instance-attributes-agent-update-deregister#setup#9.

Cause 3 of 3: ListAttributes returns no attributes for a container instance whose attribute was set.
AWS: Smithy com.amazonaws.ecs#ListAttributes takes a required targetType (container-instance) plus optional attributeName/attributeValue and returns the matching Attribute entries, each with name, targetId (the container-instance ARN) and value; an attribute written with PutAttributes is readable there immediately and a changed value replaces the old one.
Emulator: answers 200 with attributes absent/empty - the replay polled 20 times for the attribute named 'stack' with value 'blue' on the container instance and $.attributes[0] stayed missing.
Why: custom attributes are what placement constraints (attribute:stack==blue) are evaluated against; a client that writes an attribute and reads it back to confirm placement eligibility sees nothing and cannot drive attribute-based placement.
Fix: attribute storage for container-instance targets in the ecs crate's state and the ListAttributes reader over it.
Traces: ecs-container-instance-attributes-agent-update-deregister#task#12 (and #task#14, the same cluster).

Hypothesis: all three reads are downstream of the ec2 RunInstances refusal in the same fixture's setup#7 (filed separately as 'EC2 RunInstances refuses the ECS container-instance launch with 400'): with no EC2 instance there is nothing to register. Even so, the ECS-side registration/listing/attribute paths are the ones observed diverging here and must be confirmed against these steps after the EC2 refusal is fixed.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (1804/1920 steps passed, 45 divergence clusters). None of the three clusters below is blocked by an unimplemented-operation stub or owned by an open issue's replay key.

Cause 1 - ecs-container-instance-attributes-agent-update-deregister#setup#8, DescribeClusters, status 200 both sides:
  Expected: $.clusters[0].registeredContainerInstancesCount in [1].
  Actual: 0 after 31 poll attempts (poll capped at 180s); the cluster body is otherwise ACTIVE with all counts zero.

Cause 2 - ...#setup#9, ListContainerInstances, status 200 both sides:
  Expected: $.containerInstanceArns[0] present (a container-instance ARN, shape-asserted only).
  Actual: missing.

Cause 3 - ...#task#12 (and #task#14), ListAttributes, status 200 both sides:
  Expected: $.attributes[0] = {'name': 'stack', 'targetId': <container-instance ARN>, 'value': 'blue'}.
  Actual: missing; $.attributes[0].value never became 'blue' after 20 poll attempts.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture ecs-container-instance-attributes-agent-update-deregister.
3. Cause 1: after the cluster and the EC2 instance are created, poll ecs DescribeClusters(clusters=[<cluster>]) for registeredContainerInstancesCount >= 1 (step setup#8) - the emulator stays at 0.
4. Cause 2: call ecs ListContainerInstances(cluster=<cluster>) (step setup#9) - the emulator returns no containerInstanceArns.
5. Cause 3: call ecs PutAttributes(cluster=<cluster>, attributes=[{name:'stack', value:'blue', targetType:'container-instance', targetId:<ci ARN>}]) and then ecs ListAttributes(cluster=<cluster>, targetType='container-instance', attributeName='stack') (step task#12) - the emulator returns no attributes.
6. Re-replay the fixture after the fix; setup#8, setup#9, task#12 and task#14 must all pass.
