Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-container-instance-attributes-agent-update-deregister
Issue-Step: setup#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-container-instance-attributes-agent-update-deregister
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ec2|RunInstances|2xx->4xx|$.RunInstancesResponse
Issue-Related: 20261029T235636Z-ec2-runinstances-refuses-the-recorded-elb-classic-setup.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa

# EC2 RunInstances refuses the ECS container-instance launch with 400

> _Note: this issue was identified against the code base at commit `fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
One net-new cause found by the wire replay of this checkout.

Cause 1 of 1: RunInstances refuses a launch that AWS accepts, answering HTTP 400 with an error envelope instead of 200 with a reservation.
AWS: Smithy com.amazonaws.ec2#RunInstances -> output shape Reservation, serialized by the ec2Query protocol as <RunInstancesResponse> carrying instancesSet (the xmlName of Reservation.Instances) with one <item> per launched instance, each holding instanceId; MinCount/MaxCount are the only required members. The operation declares no error shapes in the model, and an accepted launch answers HTTP 200 with that document. An ec2Query refusal would instead be HTTP 400 with <Response><Errors><Error><Code>/<Message>.
Emulator: HTTP 400 with a body that contains no RunInstancesResponse element at all (the replay records '$.RunInstancesResponse: missing'); the refusal's Code and Message are not captured by the replay, only that the launch did not happen.
Why: RunInstances is the only way a client obtains EC2 capacity. A caller that launches an instance to register it as ECS container-instance capacity (or for anything else) gets no instanceId and cannot proceed; every later read of that instance, its ENI, its tags or its ECS registration is unreachable. In this corpus the refusal is the setup step of the ECS container-instance fixture, so the whole EC2-backed ECS capacity path behind it is never exercised (see the companion ecs issue 'ECS container-instance registration never materializes').
Fix: the ec2 crate's RunInstances handler and its request validation - accept the launch parameters this request carries (subnet/security-group/IAM-instance-profile/user-data/tag-specification form used to register ECS capacity) and serialize a Reservation with instancesSet.item.instanceId.
Traces: ecs-container-instance-attributes-agent-update-deregister#setup#7.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (1804/1920 steps passed, 45 divergence clusters). This cluster is neither blocked by an unimplemented-operation stub nor owned by an open issue's replay key.

Fixture ecs-container-instance-attributes-agent-update-deregister, step setup#7, operation RunInstances:
  Expected (recorded AWS): status 200, body $.RunInstancesResponse = {"instancesSet": {"item": {"instanceId": <an i-... instance id, shape-asserted only>}}}.
  Actual (emulator): status 400, and $.RunInstancesResponse is absent from the response document.

(The instance id itself is a per-run generated value and is not asserted; the requirement is the 200 and the RunInstancesResponse/instancesSet/item/instanceId document.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture ecs-container-instance-attributes-agent-update-deregister and watch step setup#7: the ec2 RunInstances call that follows the cluster/VPC/subnet/role setup.
3. Observe HTTP 400 with no RunInstancesResponse element, where AWS answers HTTP 200 with RunInstancesResponse.instancesSet.item.instanceId.
4. Re-replay that fixture after the fix: setup#7 must answer 200 and the steps after it must see the instance.
