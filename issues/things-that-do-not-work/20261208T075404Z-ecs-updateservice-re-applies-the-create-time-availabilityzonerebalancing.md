Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.availabilityZoneRebalancing
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].availabilityZoneRebalancing
Issue-Related: 20261110T175605Z-ecs-service-deployments-never-reflect-the-circuit-breaker.md
Issue-Related: 20261206T152951Z-ecs-updateservice-keeps-the-superseded-deployment-and-its.md
Issue-Related: 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md
Issue-Commit: 851581396ef5d28ec0f67c5f1f0b157af7d7a689

# ECS UpdateService re-applies the create-time availabilityZoneRebalancing default instead of preserving the service's stored value

> _Note: this issue was identified against the code base at commit `851581396ef5d28ec0f67c5f1f0b157af7d7a689`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
One net-new ECS wire root cause (1 cause), observed in four replay clusters across two fixtures.

Cause 1 of 1: an UpdateService call that does NOT carry availabilityZoneRebalancing flips the service's effective value to ENABLED, and every later read of the service keeps reporting ENABLED, where the service's stored value is DISABLED (UpdateService, fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#5).

AWS: Smithy (com.amazonaws.ecs, services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/com-amazonaws-ecs-amazonec2containerservicev20141113.json) UpdateServiceRequest$availabilityZoneRebalancing targets the enum AvailabilityZoneRebalancing (values ENABLED, DISABLED), and its member documentation states the defaulting rule verbatim: "The default behavior of AvailabilityZoneRebalancing differs between create and update requests: For create service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults the value to ENABLED. For update service requests, when no value is specified for AvailabilityZoneRebalancing, Amazon ECS defaults to the existing service's AvailabilityZoneRebalancing value. If the service never had an AvailabilityZoneRebalancing value set, Amazon ECS treats this as DISABLED." UpdateService returns UpdateServiceResponse$service -> Service, and Service$availabilityZoneRebalancing carries the same documentation, so the write response and every subsequent DescribeServices must report the service's stored, effective value. The create-time default (ENABLED) is NOT an update-time default: an update that omits the member must leave the stored value exactly as it was. In these recordings the stored value is DISABLED before the update, and AWS answers 200 with availabilityZoneRebalancing 'DISABLED' both in the UpdateService response and in the DescribeServices read that follows.

Emulator: 200 with the value flipped. Replay detail at the representative step: `$.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')`. The same flip is then visible on the read path (`$.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')`), so the value is not merely mis-serialized on the response — it is written into service state by the update. Hypothesis: the UpdateService handler builds the new service record by re-running the CreateService defaulting (absent member -> ENABLED) instead of carrying the existing record's value forward.

Why: a client relying on AWS's behavior loses a setting it never touched. Any update that changes something else (desiredCount, taskDefinition, capacityProviderStrategy — all of which these fixtures do) silently turns Availability Zone rebalancing ON for the service. Read-after-write reconciliation (CloudFormation-style drift detection, an operator console, a compliance sweep that requires rebalancing to stay off) then reports configuration the caller never requested and can never make converge: re-issuing the same update re-applies the wrong default, so the drift is permanent. Scheduling behaviour also differs from what the caller configured.

Fix: the UpdateService handler's request-to-state merge and the service state record it writes — when availabilityZoneRebalancing is absent from the request, preserve the stored value (DISABLED when the service never had one) and apply ENABLED only on the CreateService path. The Service serializer, which renders whatever is stored, needs no change; the DescribeServices divergence disappears once state is correct.

Traces (four clusters, one root cause): ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5 (UpdateService, 200/200; cluster also covers #task#11 of the same fixture and ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#15 — note the cluster's affected list names ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#15); ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#6 (DescribeServices, 200/200, same flip on the read path); ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#17 (UpdateService, 200/200); ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#16 (DescribeServices, 200/200 — this step's divergence key now also carries $.services[0].availabilityZoneRebalancing).

Overlap with open issues, named for the fixer, none of which the replay marks as owning these clusters (owned_by empty, stub_path empty for all four): 20261130T011647Z-ecs-service-and-task-records-render-wrong-field.md reports the SAME family in the OPPOSITE direction on other fixtures (reads constantly ENABLED, writes constantly DISABLED) — if its fix stores the value per service, verify it also preserves it across an update, which is the defect filed here. 20261206T152951Z-ecs-updateservice-keeps-the-superseded-deployment-and-its.md owns the extra $.service.deployments[1] / $.service.currentServiceRevisions[1] entries that ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#17 also reports, and 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md owns the `$: poll capped at 180s` whole-document failure of #task#16 — those two symptoms are NOT part of this issue; only the availabilityZoneRebalancing value is. All four steps must pass after this fix plus those two.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator: 149 fixtures replayed, 1661 steps, 1628 passed, 33 mismatched, 0 errored, 0 blocked, score 98.0%, emulator_up=true, bootstrap_signal=false, 17 divergence clusters (8 already owned by open issues / blocked by stubs, 9 net-new).

Cluster 1 (representative) — fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#5, operation UpdateService, service ecs, verdict mismatch, expected_status 200, actual_status 200, affected_count 3:
  $.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')
  affected: ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5, #task#11, ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#15

Cluster 2 — fixture ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events, step task#6, operation DescribeServices, 200/200:
  $.services[0].availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')

Cluster 3 — fixture ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair, step task#17, operation UpdateService, 200/200:
  $.service.availabilityZoneRebalancing: value_mismatch (expected 'DISABLED', got 'ENABLED')
  (the same step's extra deployments[1]/currentServiceRevisions[1] entries are owned by 20261206T152951Z and are not part of this issue)

Cluster 4 — fixture ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair, step task#16, operation DescribeServices, 200/200, divergence keys $, $.services[0].availabilityZoneRebalancing, $.services[0].currentServiceRevisions[1], $.services[0].deployments, $.services[0].deployments[1]:
  $: poll capped at 180s — the recorded document (which carries availabilityZoneRebalancing 'DISABLED') is never matched; the never-settling failed-launch accounting is owned by 20261207T081619Z, the availabilityZoneRebalancing value is this issue's.

Expected: availabilityZoneRebalancing 'DISABLED' — the value the service already had, preserved by an update that does not name the member. Actual: 'ENABLED' in the UpdateService response and in every later read of the service.

Model grounding: Smithy com.amazonaws.ecs — enum AvailabilityZoneRebalancing = [ENABLED, DISABLED]; CreateServiceRequest$availabilityZoneRebalancing, UpdateServiceRequest$availabilityZoneRebalancing and Service$availabilityZoneRebalancing all document "For create service requests, when no value is specified ... Amazon ECS defaults the value to ENABLED" / "For update service requests, when no value is specified ... Amazon ECS defaults to the existing service's AvailabilityZoneRebalancing value. If the service never had an AvailabilityZoneRebalancing value set, Amazon ECS treats this as DISABLED."; UpdateService/CreateService -> Service; DescribeServices -> services: Service.

The account, region, cluster/service names, ARNs, ids and timestamps in these recordings are not requirements. The requirement is that an UpdateService omitting availabilityZoneRebalancing changes neither the stored value nor what any view of the service reports.

## Steps to Reproduce
1. CreateCluster and RegisterTaskDefinition (EC2 launch type).
2. CreateService whose effective availabilityZoneRebalancing is DISABLED (the fixtures' services; a service that never had the value set is treated as DISABLED on update per the model docs).
3. Call UpdateService on that service changing something else (desiredCount / capacityProviderStrategy / taskDefinition) and do NOT include availabilityZoneRebalancing in the request.
4. Read service.availabilityZoneRebalancing from the UpdateService response: AWS returns 'DISABLED' (an update that omits the member keeps the existing value); the emulator returns 'ENABLED'.
5. Call DescribeServices for the same service and read services[0].availabilityZoneRebalancing: AWS still reports 'DISABLED'; the emulator reports 'ENABLED', showing the wrong value was written into state, not just serialized.
6. Re-replay ecs-ecsnrt-traj-ec2-service-scaled-up-without-capacity-events#task#5 and #task#6 and ecs-ecsnrt-traj-zero-capacity-provider-strategy-repair#task#17 and #task#16 (the last two also need the two open issues named in the description) to confirm the fix.
