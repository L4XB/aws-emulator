Issue-Source: trace-sweep-divergence
Issue-Trace: pipes-ecs-target-placement-expression-length-bound
Issue-Step: setup#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipes-ecs-target-placement-expression-length-bound
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: da04ed667b589e488d9c588cacdbb30c2ce7ce31

# ECS RegisterTaskDefinition omits the derived docker-remote-api requiresAttributes entry

> _Note: this issue was identified against the code base at commit `da04ed667b589e488d9c588cacdbb30c2ce7ce31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
ONE net-new cause. RegisterTaskDefinition answers 200 with a task definition whose requiresAttributes list is absent entirely, where AWS derives and returns the container-instance capability attribute implied by the submitted containerDefinitions.

Cause 1 of 1: RegisterTaskDefinition serves no requiresAttributes at all for a plain bridge/EC2 container definition, where AWS records the single derived entry com.amazonaws.ecs.capability.docker-remote-api.<minimum agent API version> (fixture pipes-ecs-target-placement-expression-length-bound, step setup#5).

AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): TaskDefinition.requiresAttributes -> RequiresAttributes, a list of Attribute (Attribute.name required). The model documents it as 'The container instance attributes required by your task ... These attributes are used when determining task placement for tasks hosted on Amazon EC2 instances' but does not enumerate the derived names, so the concrete name set is recorded behavior only. The recording shows AWS deriving, for every EC2/bridge task definition, exactly one docker-remote-api entry naming the minimum container-agent Docker Remote API version the submitted fields require, as a one-element list of {"name": "com.amazonaws.ecs.capability.docker-remote-api.<version>"} (the recording's version string is one instance of that template, not part of it). Status is 200 on both sides; only the body diverges, and there is no error code or message in play for this divergence.

Emulator: the member is omitted/serialized as null. Replay detail, verbatim: '$.taskDefinition.requiresAttributes: missing (expected [{\'name\': \'com.amazonaws.ecs.capability.docker-remote-api.1.21\'}], got None)'.

Why: requiresAttributes is the contract a scheduler or client reads to decide which container instances can run the task. With the list absent, every container instance looks like a valid placement candidate, and clients that pre-flight placement, diff task-definition revisions (CDK/CloudFormation drift detection) or assert on golden RegisterTaskDefinition responses disagree with AWS for every EC2-hosted definition — including, as here, definitions registered only as the target of an EventBridge Pipes ECS task target.

Fix: the requiresAttributes derivation in the ecs service crate's RegisterTaskDefinition handler — the mapping from containerDefinitions/networkMode and the per-feature fields to capability attribute names — and the task-definition state it writes, which DescribeTaskDefinition replays.

NOTE on the nearest open issues: 20261216T235015Z-ecs-task-definition-responses-omit-the-derived-requiresattributes.md reports the same derivation gap, and 20261213T144959Z-ecs-task-definition-responses-render-requiresattributes-with-docker.md reports the opposite (over-emission) direction. Replay reports owned_by EMPTY for this cluster, so neither open issue carries its replay key and neither closing them will exercise this fixture step; it is filed here so this registration path is re-replayed.

Traces: pipes-ecs-target-placement-expression-length-bound#setup#5.

## Evidence
Fixture pipes-ecs-target-placement-expression-length-bound, step setup#5, operation RegisterTaskDefinition, status 200 expected and 200 actual (body-only divergence).
  Expected: taskDefinition.requiresAttributes = a one-element list whose single Attribute.name is the derived 'com.amazonaws.ecs.capability.docker-remote-api.<minimum agent API version>' (recorded instance: 'com.amazonaws.ecs.capability.docker-remote-api.1.21').
  Actual: the member is absent (null).
  Replay detail verbatim: '$.taskDefinition.requiresAttributes: missing (expected [{'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}], got None)'.
  Divergence key: service=ecs|RegisterTaskDefinition|status=200->200|keys=$.taskDefinition.requiresAttributes; affected_count 1 (no further members).
  Fixed vs variable: the attribute-name prefix 'com.amazonaws.ecs.capability.docker-remote-api.' is fixed text; the trailing version is derived from the fields present in the submitted containerDefinitions and is not a literal requirement.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture pipes-ecs-target-placement-expression-length-bound, step setup#5: RegisterTaskDefinition for the plain EC2/bridge container definition used as the Pipes ECS task target.
4. Read taskDefinition.requiresAttributes in the 200 response — AWS returns the derived one-element docker-remote-api capability list; the emulator returns nothing for the member.
5. Call DescribeTaskDefinition on the returned revision to confirm the stored definition carries no requiresAttributes either, i.e. the gap is in the derivation/state rather than the serializer.
