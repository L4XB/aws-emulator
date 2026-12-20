Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.shard-configuration-resize-transitions
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 2bb60f2a0fb9d8f785f336dee13333243278d606

# ElastiCache: the cluster-mode shard-resize state machine reaches no verdict — a 2-shard group created, resharded to 3 and polled at 2 s intervals never grades a single assertion inside the per-check ceiling (1 cause)

> _Note: this issue was identified against the code base at commit `2bb60f2a0fb9d8f785f336dee13333243278d606`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyReplicationGroupShardConfiguration

## Description
Cause 1 of 1: the create -> settle -> ModifyReplicationGroupShardConfiguration -> settle walk of a cluster-mode-enabled replication group produces NO gradable observation. The check `elasticache.shard-configuration-resize-transitions` is killed at the 60 s per-check ceiling ("the check timed out: its process outlived its 60s budget and was killed") with not one of its own assertions reported — neither the `Status == 'modifying'` assertion on the mutating call's own response, nor the post-reshard `len(NodeGroups) == 3` assertion.

AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): `ModifyReplicationGroupShardConfiguration` takes required `ReplicationGroupId`, `NodeGroupCount` and `ApplyImmediately` and returns `ModifyReplicationGroupShardConfigurationResult$ReplicationGroup` — "Modifies a replication group's shards (node groups) by allowing you to add shards, remove shards, or rebalance the keyspaces among existing shards." Beyond that, recorded behavior only: against AWS the sequence COMPLETES and every transition a client polls for is reached and observable — `CreateReplicationGroup(Engine='redis', CacheNodeType='cache.m5.large', NumNodeGroups=2, ReplicasPerNodeGroup=0, AutomaticFailoverEnabled=True, CacheSubnetGroupName=…)` settles `available` with 2 entries in `ReplicationGroups[0].NodeGroups`; the reshard to `NodeGroupCount=3` answers 200 with `ReplicationGroup.Status == 'modifying'` in its OWN response; the group then settles back to `available` with 3 entries in `NodeGroups`. The requirement is not a particular duration — it is that each polled transition is reached and observable, so a client driving the documented sequence converges.

Emulator: the walk never converges. No HTTP status, error code or message is involved: the check is cut at the ceiling with no frame of its own, so every assertion above is ungraded. Note that the per-check poll arithmetic does NOT explain it the way it does for the already-open issue `20261212T191622Z-elasticache-two-lifecycle-flows-reach-no-verdict-inside-the-per-check-ceiling.md`: this check has only TWO sequential status waits and polls `describe_replication_groups` every 2 s (`_wait_rg_status(..., time.sleep(2))`), and the emulator's own spans for this path are short — `crate::state::CLUSTER_TRANSITION` is 3 s, `crate::state::shard_configuration::RESHARD_WORK` is 750 ms and `RESHARD_ADMISSION_SPAN` is 250 ms. Two stages at a 2 s poll over 3 s + 750 ms spans should settle in well under 10 s, so the 60 s kill is a STALL, not the cost of the poll interval, and that open issue's cause (a four-stage walk polled at 15-20 s) does not cover it.

Hypothesis (neither the model nor the recording states which): the stall is at one of two points. (a) A cluster-mode-enabled group created with `NumNodeGroups=2` / `ReplicasPerNodeGroup=0` / `AutomaticFailoverEnabled=True` never materialises `available`, so the FIRST `_wait_rg_status` polls forever; or (b) the group never leaves `modifying` after `reshard_replication_group` — `begin_transition_over(STATUS_MODIFYING, now, RESHARD_WORK)` is the only thing that owes it `available`, and if the settled status computed for a resharding cluster-mode group is not `available`, or the owed change is never materialised on a read of a group whose member clusters were just minted/removed by the reshard, the second `_wait_rg_status` polls forever. A third candidate is the check's CLEANUP: `delete_replication_group` followed by `delete_cache_subnet_group` retried every 15 s while `CacheSubnetGroupInUse` — if the member clusters a reshard minted are not removed by the group's deletion, or that removal is only materialised by a read nothing in cleanup performs, the subnet-group delete is refused in-use indefinitely and burns the rest of the process budget. A fixer should state which of the three it found.

Why: a client that drives the documented resharding sequence — add a shard to a cluster-mode group and wait for it to come back — never gets an answer. Autoscaling and capacity-change tooling built on `ModifyReplicationGroupShardConfiguration` hangs on its status poll instead of converging, and the two things the operation is specified to publish (the `modifying` status on its own response, and the new shard count once the group settles) can never be observed at all.

Fix: the replication-group state machine for cluster-mode groups and the shard-reconfiguration slice that drives it, plus the deletion/in-use materialisation the scenario's teardown depends on — the `ModifyReplicationGroupShardConfiguration` handler and the state it writes, not request validation or serialization (the call is accepted; nothing is refused).

Traces: failing check `elasticache.shard-configuration-resize-transitions` (verdict mismatch, "the check timed out: its process outlived its 60s budget and was killed"). Components cited above, all under `services/service-com-amazonaws-elasticache-amazonelasticachev9/`: `src/ops/modify_replication_group_shard_configuration.rs` lines 181-519 (the handler, its admission guard and its answer), `src/state/shard_configuration.rs` lines 44, 79 and 285-423 (`RESHARD_WORK`, `RESHARD_ADMISSION_SPAN`, `reshard_replication_group` and its closing `begin_transition_over`), and `src/state.rs` line 477 (`CLUSTER_TRANSITION`).

## Evidence
Replay of suite simparity-behavioral-aws-v1, service heading `### elasticache`:

[mismatch] elasticache.shard-configuration-resize-transitions
  Error: the check timed out: its process outlived its 60s budget and was killed

The scenario the check drives (GROUP='state-machine', SERVICES=['elasticache']):
  1. CreateCacheSubnetGroup over the run's shared network.
  2. CreateReplicationGroup(ReplicationGroupId=<unique>, ReplicationGroupDescription=…, Engine='redis', CacheNodeType='cache.m5.large', NumNodeGroups=2, ReplicasPerNodeGroup=0, AutomaticFailoverEnabled=True, CacheSubnetGroupName=<subnet group>, Tags=[…]).
  3. _wait_rg_status(available, timeout_s=1200) polling DescribeReplicationGroups every 2 s; asserts the initial creation settles 'available'.
  4. Asserts len(DescribeReplicationGroups(ReplicationGroupId=…)['ReplicationGroups'][0]['NodeGroups']) == 2.
  5. ModifyReplicationGroupShardConfiguration(ReplicationGroupId=…, NodeGroupCount=3, ApplyImmediately=True); asserts the MUTATING call's own response carries ReplicationGroupId == the requested id and Status == 'modifying'.
  6. _wait_rg_status(available, timeout_s=1800), polling every 2 s; asserts resharding converges on 'available'.
  7. Asserts len(NodeGroups) == 3 after resharding.

Expected (AWS): every step above completes; step 5 observes Status 'modifying' on the mutating response and step 7 observes 3 node groups.
Actual (emulator): the process is killed at the 60 s ceiling with no frame of the check's own — none of the assertions in steps 3-7 is graded. No status code, error code or error message is produced: the walk yields no verdict at all.

The emulator's own declared spans for this path make the kill a stall rather than poll-interval cost: CLUSTER_TRANSITION = 3 s (src/state.rs:477), RESHARD_WORK = 750 ms and RESHARD_ADMISSION_SPAN = 250 ms (src/state/shard_configuration.rs:44,79), against two sequential waits polled at 2 s.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay check id `elasticache.shard-configuration-resize-transitions`; observe it killed at the 60 s ceiling with no assertion of its own graded.
2. Drive the same sequence by hand against the booted emulator: CreateCacheSubnetGroup; CreateReplicationGroup(Engine='redis', CacheNodeType='cache.m5.large', NumNodeGroups=2, ReplicasPerNodeGroup=0, AutomaticFailoverEnabled=True, CacheSubnetGroupName=<that group>); then poll DescribeReplicationGroups every 2 s and record how long ReplicationGroups[0].Status takes to reach 'available', or whether it reaches it at all.
3. Once (or if) it is 'available', confirm NodeGroups has 2 entries, then call ModifyReplicationGroupShardConfiguration(NodeGroupCount=3, ApplyImmediately=True) and record (a) the Status on that call's own response and (b) whether a subsequent 2 s poll of DescribeReplicationGroups ever returns 'available' with 3 NodeGroups.
4. Separately time the teardown: DeleteReplicationGroup, then DeleteCacheSubnetGroup retried every 15 s, and record whether the subnet-group delete keeps answering CacheSubnetGroupInUse because member clusters the reshard minted are still held.
5. State which of the three stall points step 2, 3 or 4 exhibits, fix it in the replication-group/shard-configuration state machine, then re-replay the check id and confirm it grades its own assertions ('modifying' on the mutating response, 'available' with 3 NodeGroups after) instead of timing out.
