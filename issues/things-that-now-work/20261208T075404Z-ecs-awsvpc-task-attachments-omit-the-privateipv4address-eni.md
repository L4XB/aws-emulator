Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record ecs-fargate-run-task-reports-container-exit-code
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeTasks|2xx->2xx|$.tasks[*].attachments[*].details[*]
Issue-Commit: 851581396ef5d28ec0f67c5f1f0b157af7d7a689

# ECS awsvpc task attachments omit the privateIPv4Address ENI detail, emitting a fixed privateDnsName entry in its place

> _Note: this issue was identified against the code base at commit `851581396ef5d28ec0f67c5f1f0b157af7d7a689`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
One net-new ECS wire root cause (1 cause).

Cause 1 of 1: the ElasticNetworkInterface attachment DescribeTasks returns for an awsvpc task carries no privateIPv4Address detail — the emulator fills that position of the detail list with a fixed privateDnsName entry instead (DescribeTasks, fixture ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record, step task#11).

AWS: Smithy (com.amazonaws.ecs) Task$attachments -> Attachment, whose `details` member is documented "Details of the attachment. For elastic network interfaces, this includes the network interface ID, the MAC address, the subnet ID, and the private IPv4 address." The private IPv4 address of the task's ENI is therefore part of every elastic-network-interface attachment's detail set; the detail list is built from what the task's ENI actually has, not from a fixed template. The recorded responses for these Fargate awsvpc tasks carry a detail named 'privateIPv4Address' in the position in question (its value is shaped-not-asserted in the corpus, i.e. the address itself is environment-specific and not a requirement — the detail's presence and name are).

Emulator: 200, with that detail replaced. Replay detail: `$.tasks[0].attachments[0].details[3]: extra (expected {'name': 'privateIPv4Address', 'value': '<shaped-not-asserted>'}, got {'name': 'privateDnsName', 'value': '<ip-a-b-c-d.<region>.compute.internal>'})`. No further index is reported as missing, so the served list simply has no privateIPv4Address entry at all: the attachment advertises a DNS name where the IPv4 address belongs. Hypothesis: the attachment-detail list is assembled from a fixed sequence of names with one slot for an address-ish detail, and that slot currently always emits privateDnsName, rather than being derived from the ENI allocation (which has both a private IPv4 address and, when assigned, a private DNS name).

Why: a client relying on AWS's behavior cannot find the task's IP. Reading attachments[0].details for 'privateIPv4Address' is the documented and universal way to reach an awsvpc task (registering it as an ELBv2 `ip` target, wiring Service Discovery/Service Connect records, probing it directly, or correlating it with VPC flow logs). Against this emulator that lookup returns nothing, so the caller has no address to use and typically fails with a null/KeyError or registers no target at all — while a DNS name it did not ask for occupies the slot.

Fix: the ENI attachment-detail construction in ECS task state (used by the DescribeTasks / RunTask / StartTask task serializer) — emit the detail set from the task's actual ENI allocation so that privateIPv4Address is always present for an ElasticNetworkInterface attachment alongside networkInterfaceId, macAddress and subnetId, and emit privateDnsName as its own detail only where the ENI has one, rather than substituting it for the address. IMPORTANT for whoever fixes this: do not fix it by swapping the fixed name back. Open issue 20261130T011647Z-ecs-service-and-task-records-render-wrong-field.md recorded the exact OPPOSITE direction on another fixture (ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7, where the recording expects privateDnsName and the emulator then served privateIPv4Address); that fixture now passes on this field while the three steps below fail, which is what a single-slot template produces. Both names must be able to appear, driven by state.

Traces: ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record#task#11 (DescribeTasks, expected 200 / actual 200); same cluster also covers ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record#task#16 and ecs-fargate-run-task-reports-container-exit-code#task#12 — one cluster, so one cause, and all three steps must pass after the fix.

Other open issues named for context, none of which the replay marks as owning this cluster (owned_by empty, stub_path empty): 20261105T143800Z-ec2-ecs-an-awsvpc-task-s-attachment-names.md (the attachment's synthetic networkInterfaceId is unknown to EC2 — a different detail of the same attachment) and 20261104T062603Z-ecs-logs-the-awslogs-driver-never-delivers-awsvpc.md (a behavioral check that awsvpc tasks have no private IP in-guest). Neither carries this replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator: 149 fixtures, 1661 steps, 1628 passed, 33 mismatched, 0 errored, 0 blocked, score 98.0%, emulator_up=true, bootstrap_signal=false, 17 divergence clusters (8 owned/stubbed, 9 net-new).

Fixture ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record, step task#11, operation DescribeTasks, service ecs, verdict mismatch, expected_status 200, actual_status 200, affected_count 3:
  $.tasks[0].attachments[0].details[3]: extra (expected {'name': 'privateIPv4Address', 'value': '<shaped-not-asserted>'}, got {'name': 'privateDnsName', 'value': 'ip-10-92-0-4.us-west-2.compute.internal'})
  affected: ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record#task#11, ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record#task#16, ecs-fargate-run-task-reports-container-exit-code#task#12

Expected: the ElasticNetworkInterface attachment's details include an entry named 'privateIPv4Address' (the corpus does not assert the address value itself). Actual: that entry is absent and a 'privateDnsName' entry stands in its place; no privateIPv4Address detail appears anywhere in the list (no other index is reported missing or extra).

Model grounding: Smithy com.amazonaws.ecs — Attachment.details documentation: "Details of the attachment. For elastic network interfaces, this includes the network interface ID, the MAC address, the subnet ID, and the private IPv4 address. For Service Connect services, this includes portName, clientAliases, discoveryName, and ingressPortOverride. For Elastic Block Storage, this includes roleArn, deleteOnTermination, volumeName, volumeId, and statusReason..."; Attachment.type documentation names ElasticNetworkInterface; Task$attachments -> Attachment.

The host name, IP address, subnet, region and account in the served value are environment-specific and are not requirements (the corpus marks the expected value shaped-not-asserted). The requirement is that an ElasticNetworkInterface attachment's details carry a privateIPv4Address entry for the task's ENI.

## Steps to Reproduce
1. CreateCluster and RegisterTaskDefinition with networkMode awsvpc (FARGATE compatible).
2. RunTask with networkConfiguration.awsvpcConfiguration (subnets, assignPublicIp ENABLED), as the fixtures do — including the unpullable-image case, which still gets an ENI attachment.
3. Call DescribeTasks for the task and read tasks[0].attachments[0] (type ElasticNetworkInterface) .details.
4. AWS's detail set includes the network interface id, the MAC address, the subnet id and the private IPv4 address — i.e. an entry named 'privateIPv4Address' is present.
5. The emulator's list contains no 'privateIPv4Address' entry; the position holds {'name': 'privateDnsName', 'value': 'ip-<a-b-c-d>.<region>.compute.internal'}, so a client looking the address up finds nothing.
6. Re-replay ecs-ecsnrt-traj-fargate-unpullable-tag-stopped-record#task#11 and #task#16 and ecs-fargate-run-task-reports-container-exit-code#task#12 to confirm the fix, and re-replay ecs-run-task-started-by-accepts-long-and-mixed-charset-values#task#7 to confirm the privateDnsName-expecting recording did not regress.
