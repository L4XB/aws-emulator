Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-register-task-definition-health-check-bounds
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-register-task-definition-health-check-bounds ecs-register-task-definition-refuses-success-dependency-on-essential-container ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes ecs-register-task-definition-restart-attempt-period-bounds ecs-register-task-definition-restart-policy-ignored-exit-codes-limit ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected ecs-task-definition-fault-injection-network-mode
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.29"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.29"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.containerDefinitions[*].essential
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.24"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.containerDefinitions[*].systemControls[*].namespace
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.containerDefinitions[*].systemControls[*].value
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.24"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.container-restart-policy"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.containerDefinitions[*].restartPolicy.restartAttemptPeriod
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.container-restart-policy"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.fault-injection"]
Issue-Related: 20261213T144959Z-ecs-task-definition-responses-render-requiresattributes-with-docker.md
Issue-Related: 20261216T235015Z-ecs-registertaskdefinition-accepts-container-definitions-aws-refuses-so.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECS task-definition responses omit the derived requiresAttributes capability entries

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
TEN net-new causes. In every one the emulator serves a task definition whose requiresAttributes list is missing the capability attributes AWS derives from the submitted containerDefinitions, and several of the same responses additionally serve a different revision's content. All ten must replay clean before this is closed; the nine beyond the representative are in trace_ids.

NOTE on the nearest open issue: 20261213T144959Z-ecs-task-definition-responses-render-requiresattributes-with-docker.md reports the OPPOSITE direction — the emulator emitting 'com.amazonaws.ecs.capability.docker-remote-api.1.21' where AWS emits 1.18 — and replay reports owned_by empty for every cluster below. These clusters are the under-emission side of the same derivation: AWS DOES emit 1.21 (and 1.24, 1.29, ecs.capability.container-restart-policy, ecs.capability.fault-injection) for the features these definitions use, and the emulator emits nothing. Fixing only the 1.21 over-emission will not close these.

AWS (applies to all ten): Smithy: TaskDefinition.requiresAttributes -> RequiresAttributes (list of Attribute, Attribute.name required). The model documents it as 'the container instance attributes required by your task ... used when determining task placement' but does not enumerate the names, so the concrete name set is recorded behavior only. The recordings show AWS deriving one entry per feature actually used: 'com.amazonaws.ecs.capability.docker-remote-api.<minimum agent API version>' (1.17/1.18/1.21/1.24/1.29 depending on the fields present — health checks raise it to 1.29, systemControls to 1.24), plus feature attributes 'ecs.capability.container-restart-policy' when a containerDefinition carries restartPolicy and 'ecs.capability.fault-injection' when enableFaultInjection is set. Status is 200 on both sides in every cluster; only the body diverges.

Emulator (applies to all ten): the derived list is absent (serialized as null) or missing the feature entries, on both the write path (RegisterTaskDefinition) and the read path (DescribeTaskDefinition), which serves the stored list back.

Why (applies to all ten): requiresAttributes is the contract a scheduler or client uses to decide which container instances can run the task. An empty or short list makes every instance look like a valid placement candidate, so a client's placement pre-flight, CDK/CFN diffing and golden-response assertions all disagree with AWS for any definition using health checks, systemControls, restartPolicy or fault injection.

Fix (applies to all ten): the requiresAttributes derivation in the ecs service crate's RegisterTaskDefinition handler — the mapping from containerDefinitions/networkMode/healthCheck/systemControls/restartPolicy/enableFaultInjection to capability attribute names — and the task-definition state it writes, which DescribeTaskDefinition replays.

Cause 1 of 10: RegisterTaskDefinition omits docker-remote-api.1.21 and 1.29 for a definition with a container healthCheck (fixture ecs-register-task-definition-health-check-bounds, step task#8).
Cause 2 of 10: DescribeTaskDefinition serves the same short list back for that revision (fixture ecs-register-task-definition-health-check-bounds, step task#10).
Cause 3 of 10: DescribeTaskDefinition omits docker-remote-api.1.21 AND serves essential=true where AWS records essential=false (fixture ecs-register-task-definition-refuses-success-dependency-on-essential-container, step task#4) — the essential value belongs to the registration AWS refused, so this read also exposes the revision drift.
Cause 4 of 10: RegisterTaskDefinition omits docker-remote-api.1.21 and 1.24 for a systemControls definition, and returns revision 2/ARN ':2' where AWS records revision 1/':1' (fixture ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes, step task#3).
Cause 5 of 10: DescribeTaskDefinition for that family serves systemControls[0] namespace 'vm.swappiness' value '10' where AWS records 'kernel.shmmax'/'68719476736', plus the same two missing capability entries (fixture ecs-register-task-definition-refuses-system-control-outside-namespaced-prefixes, step task#4).
Cause 6 of 10: RegisterTaskDefinition omits 'ecs.capability.container-restart-policy' and docker-remote-api.1.21 and returns revision 3 where AWS records 1 (fixture ecs-register-task-definition-restart-attempt-period-bounds, step task#4).
Cause 7 of 10: DescribeTaskDefinition serves restartPolicy.restartAttemptPeriod 59 where AWS records 60 and omits the same two entries (fixture ecs-register-task-definition-restart-attempt-period-bounds, step task#6).
Cause 8 of 10: DescribeTaskDefinition omits the same two entries and serves revision 4 where AWS records 2 (fixture ecs-register-task-definition-restart-attempt-period-bounds, step task#7).
Cause 9 of 10: RegisterTaskDefinition serves requiresAttributes as null where AWS records [docker-remote-api.1.21] (fixture ecs-register-task-definition-ten-placement-constraints-accepted-eleven-rejected, step task#2).
Cause 10 of 10: RegisterTaskDefinition omits docker-remote-api.1.21 and 'ecs.capability.fault-injection' for an enableFaultInjection definition (fixture ecs-task-definition-fault-injection-network-mode, step task#1).

## Evidence
Representative (ecs-register-task-definition-health-check-bounds#task#8, RegisterTaskDefinition, status 200 both sides):
  Expected: taskDefinition.requiresAttributes contains {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'} and {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.29'}.
  Actual: both entries absent — replay: '$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.21"]: missing (expected {...}, got None)' and the same for 1.29.
  Also affected by this cluster: ecs-register-task-definition-health-check-bounds#task#9.

Per-cause replay detail, verbatim:
- health-check-bounds#task#10 (DescribeTaskDefinition): 1.21 and 1.29 missing (also #task#11).
- refuses-success-dependency-on-essential-container#task#4: '$.taskDefinition.containerDefinitions[0].essential: value_mismatch (expected False, got True)'; 1.21 missing.
- refuses-system-control-outside-namespaced-prefixes#task#3: 1.24 and 1.21 missing; 'revision: expected 1, got 2'; ARN ':1' vs ':2'.
- refuses-system-control-outside-namespaced-prefixes#task#4: 'systemControls[0].namespace: expected kernel.shmmax, got vm.swappiness'; 'systemControls[0].value: expected 68719476736, got 10'; 1.24 and 1.21 missing.
- restart-attempt-period-bounds#task#4: 'ecs.capability.container-restart-policy' missing, 1.21 missing, 'revision: expected 1, got 3', ARN ':1' vs ':3' (also #task#5 and ecs-register-task-definition-restart-policy-ignored-exit-codes-limit#task#3).
- restart-attempt-period-bounds#task#6: 'restartPolicy.restartAttemptPeriod: value_mismatch (expected 60, got 59)'; container-restart-policy and 1.21 missing; ARN ':3' vs ':1'.
- restart-attempt-period-bounds#task#7: container-restart-policy and 1.21 missing; 'revision: expected 2, got 4' (also ecs-register-task-definition-restart-policy-ignored-exit-codes-limit#task#4).
- ten-placement-constraints...#task#2: '$.taskDefinition.requiresAttributes: missing (expected [{"name": "com.amazonaws.ecs.capability.docker-remote-api.1.21"}], got None)'.
- task-definition-fault-injection-network-mode#task#1: 1.21 and 'ecs.capability.fault-injection' missing.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture ecs-register-task-definition-health-check-bounds, step task#8: RegisterTaskDefinition for a containerDefinition that carries a healthCheck. Read taskDefinition.requiresAttributes in the 200 response — the docker-remote-api.1.21 and 1.29 entries AWS derives are absent.
4. Step task#10 calls DescribeTaskDefinition on the same revision: the same short list comes back, confirming the stored list is wrong rather than the serializer.
5. Repeat for each fixture#step in trace_ids: restart-policy definitions lose 'ecs.capability.container-restart-policy', systemControls definitions lose docker-remote-api.1.24, enableFaultInjection definitions lose 'ecs.capability.fault-injection', and several of the same reads serve another revision's field values (essential, systemControls, restartAttemptPeriod).

## Resolution

Two gaps in the one derivation behind `TaskDefinition$requiresAttributes`, which both the write
and the read path report off the stored revision:

1. The container-runtime API version the CONTAINER-CREATE call Amazon ECS makes for a task's
   containers is served at was derived from two single features only (a container's `extraHosts`
   and a revision that accepts fault-injection requests), so every other revision reported it for
   nothing. Recorded revisions carry it whatever they declare and whichever mode they run in — the
   minimal revision of the ten-placement-constraints family carries it alone — so it is now derived
   for every revision, once, after the containers' own features and before the capabilities the
   revision as a whole needs.
2. A container the agent PROBES contributed only the probing capability; the API version that
   carries the probe it is created with was derived for the startup-ordering feature alone. Both
   features now derive that one version, reported last as a recorded list carries it.

The revision drift the same reads exposed (`essential`, `systemControls`, `restartPolicy.restart
AttemptPeriod` belonging to a registration AWS refused) was closed on mainline by
20261216T235015Z-ecs-registertaskdefinition-accepts-container-definitions-aws-refuses-so.md and
replays `fixed` here.

All ten causes replay clean: three of the seven fixtures replay with no divergence at all, and the
other four diverge only at one 400 `ClientException` whose message tail differs — a refusal wording
this report carries no key for and this fix did not touch (the recorded wording past its first 200
characters is withheld by the replay; two reconstructions of the tail were tried and reverted).

The clusters of the earlier, closed report
20261213T144959Z-ecs-task-definition-responses-render-requiresattributes-with-docker.md recorded
`awsvpc`/Fargate revisions WITHOUT this version, while the clusters here record `awsvpc` and Fargate
revisions WITH it (`ecs-register-task-definition-refuses-success-dependency-on-essential-container`
#task#3 is both). No feature of the definitions separates the two sets, so the derivation follows
the recordings this report is derived from.
