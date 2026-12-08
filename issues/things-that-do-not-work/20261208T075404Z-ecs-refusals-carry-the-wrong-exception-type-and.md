Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-task-calls-on-inactive-and-missing-clusters
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-task-calls-on-inactive-and-missing-clusters ecs-service-awsvpc-subnet-count-limit
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RunTask|4xx->4xx|$.__type
Issue-Key: ecs|RunTask|4xx->4xx|$.message
Issue-Key: ecs|StartTask|4xx->4xx|$.__type
Issue-Key: ecs|StartTask|4xx->4xx|$.message
Issue-Key: ecs|CreateService|4xx->4xx|$.message
Issue-Commit: 851581396ef5d28ec0f67c5f1f0b157af7d7a689

# ECS refusals carry the wrong exception type and message: inactive-cluster task launches and subnet-lookup failures

> _Note: this issue was identified against the code base at commit `851581396ef5d28ec0f67c5f1f0b157af7d7a689`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Two net-new ECS wire root causes in the error responses ECS serves (2 causes). Both must be closed before submitting.

Cause 1 of 2: launching a task against an INACTIVE (deleted) cluster is refused with the wrong exception type AND the wrong message, on both RunTask and StartTask (RunTask, fixture ecs-task-calls-on-inactive-and-missing-clusters, step task#9; StartTask, same fixture, step task#11).
AWS: Smithy (com.amazonaws.ecs) binds ClusterNotFoundException to both RunTask and StartTask (errorKind client, httpError 400), documented as "The specified cluster wasn't found. You can view your available clusters with ListClusters. Amazon ECS clusters are Region specific." A deleted cluster lingers in INACTIVE state, and ECS answers a task-launch call naming it as a cluster that is not available: HTTP 400 with __type 'ClusterNotFoundException' and message 'The referenced cluster was inactive.' — the whole message is fixed text for this error class, with no variable part (it does not name the cluster). ClientException is also bound to both operations but is the envelope for a client-side request error, not for a cluster that is not available; the recorded response for this case is ClusterNotFoundException.
Emulator: HTTP 400 with __type 'ClientException' and message 'Cluster was not ACTIVE.' on both operations. The status matches; the error code and the message do not — and the error code is the field SDKs model, so a caller cannot even catch the condition. Hypothesis: the shared cluster-state precondition in the task-launch path raises its own generic "not ACTIVE" client error rather than the modeled ClusterNotFoundException with AWS's wording.
Why: every SDK and CLI dispatches on the error code. A client that catches ClusterNotFoundException to recreate the cluster, fall back to another cluster, or distinguish "cluster gone" from "bad request" sees ClientException instead, so its handler never runs and a recoverable condition surfaces as an unexpected generic failure; retry logic that treats ClientException as non-cluster-related loops or aborts. Error-message assertions and operator runbooks keyed on 'The referenced cluster was inactive.' also fail.
Fix: the cluster-resolution/precondition check shared by the RunTask and StartTask handlers — when the resolved cluster exists but is not ACTIVE, return ClusterNotFoundException (HTTP 400) with the fixed message 'The referenced cluster was inactive.' instead of ClientException 'Cluster was not ACTIVE.'
Traces: ecs-task-calls-on-inactive-and-missing-clusters#task#9 (RunTask, expected 400 / actual 400) and ecs-task-calls-on-inactive-and-missing-clusters#task#11 (StartTask, expected 400 / actual 400).

Cause 2 of 2: the CreateService subnet-lookup refusal names the WRONG subnet id — it reports the first subnet in the request instead of the subnet that does not exist (CreateService, fixture ecs-service-awsvpc-subnet-count-limit, step task#4).
AWS: recorded behavior only for the message text — this checkout's Smithy model declares the error (CreateService binds InvalidParameterException, errorKind client, httpError 400, which is the __type both the recording and the emulator return) but not its wording. The recording shows HTTP 400, __type 'InvalidParameterException', message 'Error retrieving subnet information for [<every subnet id from the request, comma-separated in request order>]: The subnet ID '<the one id EC2 does not have>' does not exist (ErrorCode: InvalidSubnetID.NotFound)'. Fixed text: "Error retrieving subnet information for [", "]: The subnet ID '", "' does not exist (ErrorCode: InvalidSubnetID.NotFound)". Variable parts: the bracketed list is the awsvpcConfiguration.subnets of the request, and the quoted id is the subnet the EC2 lookup actually failed on — the missing one, taken from state, not the first one in the list.
Emulator: same status and same __type, but it substitutes the first requested subnet id into the quoted slot: replay detail `$.message: value_mismatch (expected "... The subnet ID 'subnet-...009' does not exist ...", got "... The subnet ID 'subnet-...001' does not exist ...")`, with the bracketed list identical in both. In this recording the 9th of 16 requested subnets is the absent one; the emulator reports the 1st, which does exist. Hypothesis: the error is formatted from subnets[0] rather than from the id whose lookup missed.
Why: the quoted id is the only actionable content in the message — it tells the caller which subnet to create or correct. A client (or an operator, or a CFN failure-reason parser) that reads it is sent to fix a subnet that is perfectly fine, while the broken one stays unidentified, so the repair loop cannot terminate. The failure is also indistinguishable from a genuinely missing first subnet.
Fix: the CreateService awsvpc network-configuration validation — carry the id of the subnet whose EC2 lookup failed into the message template instead of the first element of the request's subnet list. The bracketed request list and the surrounding fixed text are already correct.
Traces: ecs-service-awsvpc-subnet-count-limit#task#4 (CreateService, expected 400 / actual 400, $.message only).

Overlap with open issues, named for the fixer; the replay marks none of these three clusters as owned (owned_by empty, stub_path empty): 20261207T231356Z-ecs-createservice-against-an-inactive-deleted-cluster-is.md reports cause 1's exact fault on CreateService — same wrong pair (ClientException 'Cluster was not ACTIVE.' for ClusterNotFoundException 'The referenced cluster was inactive.') — so if the precondition is shared, these steps can be closed with it, but neither RunTask nor StartTask carries its replay key. 20261125T070016Z-cloudwatch-ecs-logs-listtasks-refuses-a-live-never.md is the inverse over-application (ListTasks raising that exception for a LIVE cluster): do not fix cause 1 by raising ClusterNotFoundException for ACTIVE clusters. 20261118T095322Z-ec2-ecs-elasticache-ecs-createservice-subnets-spanning-two-vpcs-are-refused.md concerns a different CreateService subnet refusal (subnets spanning two VPCs) and not the missing-subnet message's id.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator: 149 fixtures, 1661 steps, 1628 passed, 33 mismatched, 0 errored, 0 blocked, score 98.0%, emulator_up=true, bootstrap_signal=false, 17 divergence clusters (8 owned/stubbed, 9 net-new).

Cause 1 — fixture ecs-task-calls-on-inactive-and-missing-clusters, step task#9, operation RunTask, service ecs, verdict mismatch, expected_status 400, actual_status 400:
  $.__type: value_mismatch (expected 'ClusterNotFoundException', got 'ClientException')
  $.message: value_mismatch (expected 'The referenced cluster was inactive.', got 'Cluster was not ACTIVE.')
Cause 1 — fixture ecs-task-calls-on-inactive-and-missing-clusters, step task#11, operation StartTask, 400/400:
  $.__type: value_mismatch (expected 'ClusterNotFoundException', got 'ClientException')
  $.message: value_mismatch (expected 'The referenced cluster was inactive.', got 'Cluster was not ACTIVE.')

Cause 2 — fixture ecs-service-awsvpc-subnet-count-limit, step task#4, operation CreateService, 400/400 (__type matches: InvalidParameterException):
  $.message: value_mismatch (expected "Error retrieving subnet information for [subnet-...001, ..., subnet-...010]: The subnet ID 'subnet-00000000000000009' does not exist (ErrorCode: InvalidSubnetID.NotFound)", got "Error retrieving subnet information for [subnet-...001, ..., subnet-...010]: The subnet ID 'subnet-00000000000000001' does not exist (ErrorCode: InvalidSubnetID.NotFound)")
The bracketed list (all 16 requested subnet ids, in request order) is identical on both sides; only the quoted id differs — expected the subnet that does not exist, served the first subnet of the request.

Model grounding: Smithy com.amazonaws.ecs — RunTask errors include ClusterNotFoundException (client, httpError 400 defaulted) and ClientException; StartTask errors include ClusterNotFoundException (client, 400) and ClientException; CreateService errors include InvalidParameterException (client, 400). ClusterNotFoundException documentation: "The specified cluster wasn't found. You can view your available clusters with ListClusters. Amazon ECS clusters are Region specific." The message texts themselves are not modeled — recorded behavior only, as described per cause above.

The specific subnet ids, cluster and service names, account and region in these recordings fill the message templates; they are not requirements. The requirements are: HTTP 400 + __type ClusterNotFoundException + the fixed message 'The referenced cluster was inactive.' for a task launch against a non-ACTIVE cluster; and, for the subnet refusal, the quoted id being the subnet whose lookup failed.

## Steps to Reproduce
Cause 1:
1. CreateCluster, then DeleteCluster it (or otherwise leave it INACTIVE), and RegisterTaskDefinition.
2. Call RunTask with cluster set to that INACTIVE cluster. AWS answers HTTP 400 with __type 'ClusterNotFoundException' and message 'The referenced cluster was inactive.'; the emulator answers HTTP 400 with __type 'ClientException' and message 'Cluster was not ACTIVE.'
3. Call StartTask against the same INACTIVE cluster (with containerInstances): same expected/actual divergence.

Cause 2:
4. Create a VPC with some subnets and call CreateService with networkConfiguration.awsvpcConfiguration.subnets listing many subnet ids where exactly one of them (not the first) does not exist.
5. Read the 400 response's message. AWS names the non-existent subnet in "The subnet ID '<id>' does not exist (ErrorCode: InvalidSubnetID.NotFound)"; the emulator names the first id of the request instead, which does exist.

6. Re-replay ecs-task-calls-on-inactive-and-missing-clusters#task#9 and #task#11 and ecs-service-awsvpc-subnet-count-limit#task#4 to confirm both causes are closed.
