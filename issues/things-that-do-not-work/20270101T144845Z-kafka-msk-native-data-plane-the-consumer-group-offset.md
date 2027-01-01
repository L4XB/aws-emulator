Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.kafka-consumer-group-offsets-survive-a-rebalance-and-no-record-is-redelivered
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.kafka-consumer-group-offsets-survive-a-rebalance-and-no-record-is-redelivered|_invoke#14|Timeout|return out
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 4cafc1b5b8d7bea581a8e7c76730058a60954461

# MSK native data plane: the consumer-group offset handover still reaches no verdict — a second consumer joining a group that already holds a committed offset never completes its resume

> _Note: this issue was identified against the code base at commit `4cafc1b5b8d7bea581a8e7c76730058a60954461`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBootstrapBrokers

## Description
Cause 1 of 1: a consumer that resumes an existing consumer group at its committed offset never completes, so the offset-durability contract of the MSK SASL/IAM native data plane cannot be observed at all.

This is the one cause of the open issue 20261201T090000Z-kafka-msk-consumer-group-offset-handover-and-iam-group-scope-denial.md (its Cause 1) that is still failing; the replay report did not mark this check as owned, so it is re-filed here with its own replay key so it is not recorded as working. Its sibling cause (the IAM group-scope denial) is separately carried by 20261227T034943Z-kafka-msk-iam-group-scope-authorization-reaches-no-verdict.md and is NOT part of this issue.

AWS: recorded behavior only — the Smithy model for com.amazonaws.kafka#Kafka has no member for a committed consumer-group offset; the contract is Apache Kafka's group-coordinator protocol, which MSK serves on the listener GetBootstrapBrokers publishes as BootstrapBrokerStringSaslIam (SASL_SSL / AWS_MSK_IAM). On real MSK: consumer A subscribes to a single-partition topic in group G, reads the first N records and commits through them; the coordinator then answers OffsetFetch for G with next-offset = N for that topic:partition. Consumer A closes (leaves the group). A second consumer B, in the SAME group G and a fresh session, performs FindCoordinator, JoinGroup, SyncGroup, then OffsetFetch, and its first Fetch starts AT N — it is delivered exactly the records from N to the log end, none of the records A committed past are redelivered, and none are lost. A committed read does not mutate the log, so ListOffsets still reports the full end offset (the number of records produced). Every one of these legs is a successful (non-error) Kafka protocol response; no refusal is part of the contract.

Emulator: the bring-up, the TLS handshake, the AWS_MSK_IAM/OAUTHBEARER exchange, the wire CreateTopics and its DescribeTopics verification, the produce of all records, consumer A's FindCoordinator/JoinGroup/SyncGroup/Fetch and its OffsetCommit are all served — the check's own barrier that the coordinator reports exactly the committed next-offset is reached — and then consumer B's session never returns a result. The check is killed on the harness's per-check ceiling with the complete error text `Check timed out after 60.0s`, and nothing after B's JoinGroup is ever asserted. The stall is in what B does after joining: its SyncGroup, its own OffsetFetch for the group, the Fetch that must start at the committed offset, or the end-offset (ListOffsets) read. No status code or error code is involved — the emulator returns neither a response nor a refusal for those legs.

Why: offset durability across a handover is the whole basis of at-least-once consumption on MSK. Against this emulator a client cannot distinguish a correct coordinator from one that restarts a replacement consumer at the log end (silently losing every uncommitted record) or at the log start (redelivering everything already committed), because the second consumer never produces an answer of any kind. Consumer-group failover, scale-out and rebalance logic developed against the emulator carries no evidence that it works.

Fix: the native broker plane's group coordinator in services/service-com-amazonaws-kafka-kafka/src/state/broker_plane — the group/offset path (groups.rs's offset fetch and sync handling) and wire.rs's Fetch/ListOffsets handling — for a member that joins a group whose offsets a previous, now-departed member committed. Cited files are locations, not a patch.

Not claimed as requirements: the 60.0 s figure is the runner's per-check ceiling, and no literal duration, host, port, generated topic/group name or record count is part of the contract.

Traces: kafka.kafka-consumer-group-offsets-survive-a-rebalance-and-no-record-is-redelivered.

## Evidence
Failing check (verbatim, complete error detail):
  [mismatch] kafka.kafka-consumer-group-offsets-survive-a-rebalance-and-no-record-is-redelivered
  Error: Check timed out after 60.0s

Expected (real MSK): the check's assertions all evaluate —
  - consumer A reads ordinals 0..9 and commits through offset 10;
  - the group coordinator reports {"<topic>:0": 10} for the group (next-offset exactly equals what A committed);
  - consumer B, same group, fresh session, reads ordinals 10..19 and only those;
  - the two consumers' record sets are disjoint and their union is everything produced;
  - the partition's end offsets are unchanged by the committed read (one partition, 20 records produced -> end offset 20).

Actual (emulator): no verdict is ever produced. The legs up to and including consumer B's JoinGroup are served (cluster reaches ACTIVE, BootstrapBrokerStringSaslIam is published, TCP+TLS+SASL/IAM succeed, CreateTopics/DescribeTopics report the 1-partition topic ready with a leader, 20 records are produced, consumer A's subscribe/join/fetch/commit complete and the coordinator's committed-offset read succeeds). Consumer B's session after its join returns nothing, so the check is killed at the per-check ceiling with no assertion after the committed-offset barrier ever evaluated.

This is the still-unfixed Cause 1 of open issue 20261201T090000Z-kafka-msk-consumer-group-offset-handover-and-iam-group-scope-denial.md; the fixed ancestor 20261127T020725Z-kafka-msk-bring-up-outlasts-a-client-sized-budget.md attributed it to bring-up timing, which is no longer what stops it — sibling checks crossing the same control-plane spans (e.g. the topic/partition bring-up legs of this very check) complete well inside the budget.

## Steps to Reproduce
1. Boot the emulator with kafka, ec2, iam, sts, kms and secretsmanager mounted.
2. CreateClusterV2 with a Serverless configuration (VpcConfigs over the run's private subnets/security group) and ClientAuthentication.Sasl.Iam.Enabled=true; poll DescribeClusterV2 until State=ACTIVE.
3. GetBootstrapBrokers and take BootstrapBrokerStringSaslIam; connect from inside the cluster's VPC over SASL_SSL with sasl_mechanism AWS_MSK_IAM.
4. Over the native admin protocol create a 1-partition topic and wait until DescribeTopics reports error_code 0 with a leader for the partition.
5. Produce 20 records to that single partition.
6. Consumer A: subscribe in group G, read exactly the first 10 records, commit through offset 10, close.
7. Read the group's committed offsets over the admin protocol and assert the coordinator reports next-offset 10 for <topic>:0.
8. Consumer B: join the SAME group G in a fresh session and poll. Expect records 10..19 only, disjoint from A's, their union the full 20, and the partition end offset still 20. Observed: B never returns and the check is killed at its ceiling.
9. Re-replay kafka.kafka-consumer-group-offsets-survive-a-rebalance-and-no-record-is-redelivered and confirm it reaches a verdict and passes.
