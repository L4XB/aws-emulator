Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role ecs-fargate-awsvpc-task-definition-rendered-defaults ecs-fargate-linux-parameters-unsupported-fields ecs-fargate-task-definition-rejects-awslogs-without-stream-prefix ecs-fargate-task-definition-round-trips-awslogs-and-omits-entry-point ecs-register-task-definition-healthy-dependency-without-health-check-rejected
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8771d35588552b2c1c703eca19741b5ee651f961

# ECS task-definition responses render requiresAttributes with docker-remote-api.1.21

> _Note: this issue was identified against the code base at commit `8771d35588552b2c1c703eca19741b5ee651f961`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
ONE root cause, observed in 8 divergence clusters across two operations (all 8 bindings are listed under Traces and in trace_ids; every one of them must replay clean before this is closed).

Cause 1 of 1: the requiresAttributes list the emulator derives for a registered task definition contains the capability name 'com.amazonaws.ecs.capability.docker-remote-api.1.21', which AWS does not emit for these task definitions. Because the entry is produced in place of (and in addition to) the correct minimum-agent-API attribute, it both introduces an element AWS never returns and shifts every later element of the list, so the divergence surfaces either as an 'extra' attribute or as a positional mismatch against 'com.amazonaws.ecs.capability.docker-remote-api.1.18' / 'ecs.capability.task-eni' depending on where in the list the comparison lands.

AWS: Smithy: TaskDefinition.requiresAttributes -> RequiresAttributes (list of Attribute; Attribute.name required). The model documents the member as 'the container instance attributes required by your task' that ECS derives from the definition's features; it does not enumerate the capability names, so the concrete name set is recorded behavior only. The recordings show AWS deriving the minimum Docker-remote-API capability the definition's features actually need — 'com.amazonaws.ecs.capability.docker-remote-api.1.18' — alongside the feature attributes (e.g. 'ecs.capability.task-eni' for awsvpc, awslogs/execution-role capabilities), and never 'com.amazonaws.ecs.capability.docker-remote-api.1.21' for any of these definitions. The attribute name set is a function of the submitted containerDefinitions, networkMode, requiresCompatibilities and log configuration, not of the probe's generated family names.

Emulator: RegisterTaskDefinition returns 200 with requiresAttributes containing 'com.amazonaws.ecs.capability.docker-remote-api.1.21'. DescribeTaskDefinition serves the same stored list back, so the defect is visible on both the write and the read path. Replay reports, per cluster: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: extra (expected None, got {name: com.amazonaws.ecs.capability.docker-remote-api.1.21})', and positionally '$.taskDefinition.requiresAttributes[0|1|2|4]: extra (expected {name: com.amazonaws.ecs.capability.docker-remote-api.1.18} / {name: ecs.capability.task-eni}, got {name: com.amazonaws.ecs.capability.docker-remote-api.1.21})'.

Why: requiresAttributes is the contract a client or scheduler uses to decide whether a container instance can run the task. A client that reads the list sees a required agent capability (docker-remote-api 1.21) the task does not actually need, so it will exclude container instances AWS would accept as placement candidates, and any client that asserts the derived attribute set (CDK/CFN diffing, placement pre-flight checks, golden-response tests) mismatches AWS on every Fargate and awslogs task definition. The induced index shift additionally breaks positional reads of the list.

Fix: the RegisterTaskDefinition handler's requiresAttributes derivation (the code that maps containerDefinitions/networkMode/logConfiguration features to capability attribute names) in the ecs service crate, plus whatever the task-definition state stores so DescribeTaskDefinition serves the corrected list. The read path needs no separate fix once the derivation is right; only the stored list is replayed back.

Traces: ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#6 (RegisterTaskDefinition, representative), ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#7 (DescribeTaskDefinition), ecs-fargate-awsvpc-task-definition-rendered-defaults#task#2 (RegisterTaskDefinition), ecs-fargate-awsvpc-task-definition-rendered-defaults#task#3 (DescribeTaskDefinition), ecs-fargate-linux-parameters-unsupported-fields#task#1 (RegisterTaskDefinition), ecs-fargate-task-definition-rejects-awslogs-without-stream-prefix#task#3 (RegisterTaskDefinition), ecs-fargate-task-definition-round-trips-awslogs-and-omits-entry-point#task#4 (DescribeTaskDefinition), ecs-register-task-definition-healthy-dependency-without-health-check-rejected#task#3 (RegisterTaskDefinition). No open issue owns these clusters (replay reported owned_by empty for all eight); the nearest open ECS task-definition issues concern container runtime behaviour, not the derived attribute list.

## Evidence
Expected (AWS, recorded): taskDefinition.requiresAttributes contains 'com.amazonaws.ecs.capability.docker-remote-api.1.18' plus the feature attributes (e.g. 'ecs.capability.task-eni'), and contains NO 'com.amazonaws.ecs.capability.docker-remote-api.1.21'.
Actual (emulator): status 200, but requiresAttributes carries 'com.amazonaws.ecs.capability.docker-remote-api.1.21'.
Replay details, verbatim:
- ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role#task#6 / #task#7: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: extra (expected None, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'})'
- ecs-fargate-awsvpc-task-definition-rendered-defaults#task#2 / #task#3: '$.taskDefinition.requiresAttributes[0]: extra (expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.18'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'})'
- ecs-fargate-linux-parameters-unsupported-fields#task#1: same at requiresAttributes[1]
- ecs-register-task-definition-healthy-dependency-without-health-check-rejected#task#3: same at requiresAttributes[2]
- ecs-fargate-task-definition-rejects-awslogs-without-stream-prefix#task#3 and ecs-fargate-task-definition-round-trips-awslogs-and-omits-entry-point#task#4: '$.taskDefinition.requiresAttributes[4]: extra (expected {'name': 'ecs.capability.task-eni'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'})'
Status is 200 on both sides in every cluster; only the attribute list diverges.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Inspect fixture ecs-ecracc-fargate-ecr-image-execution-role-vs-task-role step task#6: RegisterTaskDefinition for a Fargate/awsvpc definition with an awslogs log configuration.
4. Read taskDefinition.requiresAttributes in the 200 response: it contains 'com.amazonaws.ecs.capability.docker-remote-api.1.21'; AWS's recorded response contains 'com.amazonaws.ecs.capability.docker-remote-api.1.18' and no 1.21 entry.
5. Call DescribeTaskDefinition on the same revision (step task#7) — the same wrong list is served back.
6. Repeat with the other seven fixture#step bindings listed in trace_ids to see the same attribute appear at other list positions.

## Resolution

The spurious entry came from the derivation treating the NETWORK MODE a task's containers are
created with as a feature that needs the container runtime's API: a revision running in any
mode but `awsvpc` required `com.amazonaws.ecs.capability.docker-remote-api.1.21` for the mode
alone. The mode asks for no API version of its own, so the derivation now contributes nothing
for it; the attributes a revision requires are the ones its containers' and its own features
need, plus the EC2 network stack `host` and `awsvpc` attach a task to (the API floor, and the
agent capability that allocates an `awsvpc` task its own elastic network interface). A feature
that really does need that API version still requires it — a container's `extraHosts`, and a
revision that accepts fault-injection requests.

All four replay keys report `fixed` and all 50 steps of the six fixtures this issue names
replay clean. The UNDER-emission of the same attribute for other definitions' features is a
separate open issue
(20261216T235015Z-ecs-task-definition-responses-omit-the-derived-requiresattributes.md), which
owns which features derive it.
