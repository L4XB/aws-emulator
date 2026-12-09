Issue-Source: trace-sweep-divergence
Issue-Trace: emr-instance-fleet-cluster-list-and-resize
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-instance-fleet-cluster-list-and-resize emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster emr-instance-group-cluster-scaling-and-termination-policies
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|ListInstances|2xx->2xx|$.Instances[*].PublicDnsName
Issue-Key: elasticmapreduce|ListInstances|2xx->2xx|$.Instances[*]
Issue-Key: elasticmapreduce|ListInstances|2xx->2xx|$.Instances[*].PublicIpAddress
Issue-Key: elasticmapreduce|ListInstances|2xx->2xx|$.Instances[*].Status.StateChangeReason
Issue-Key: elasticmapreduce|ListInstanceFleets|2xx->2xx|$.InstanceFleets[Name="core"].ResizeSpecifications.SpotResizeSpecification.TimeoutAction
Issue-Key: elasticmapreduce|ListInstanceFleets|2xx->2xx|$.InstanceFleets[Name="core"].Status.StateChangeReason
Issue-Key: elasticmapreduce|ListInstanceFleets|2xx->2xx|$.InstanceFleets[Name="primary"].Status.StateChangeReason
Issue-Key: elasticmapreduce|ListInstanceGroups|2xx->2xx|$.InstanceGroups[Name="core"].LastSuccessfullyAppliedConfigurations
Issue-Key: elasticmapreduce|ListInstanceGroups|2xx->2xx|$.InstanceGroups[Name="core"].LastSuccessfullyAppliedConfigurationsVersion
Issue-Key: elasticmapreduce|ListInstanceGroups|2xx->2xx|$.InstanceGroups[Name="primary"].LastSuccessfullyAppliedConfigurations
Issue-Key: elasticmapreduce|ListInstanceGroups|2xx->2xx|$.InstanceGroups[Name="primary"].LastSuccessfullyAppliedConfigurationsVersion
Issue-Key: elasticmapreduce|ListInstanceGroups|2xx->2xx|$.InstanceGroups[Name="task"].AutoScalingPolicy.Rules[*].Trigger.CloudWatchAlarmDefinition.Dimensions[*].Value
Issue-Key: elasticmapreduce|PutAutoScalingPolicy|2xx->2xx|$.AutoScalingPolicy.Rules[*].Trigger.CloudWatchAlarmDefinition.Dimensions[*].Value
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR instance, fleet and group reads omit modeled members and echo an unresolved placeholder

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstances

## Description
This issue bundles 5 net-new root causes in the EMR crate (service token `elasticmapreduce`), observed across 7 divergence clusters on the cluster-member read plane (ListInstances, ListInstanceFleets, ListInstanceGroups) and on PutAutoScalingPolicy's echo. They share ONE fault: the projections drop members AWS always serializes for a running cluster, and the auto-scaling policy is stored and echoed with EMR's cluster-id placeholder unsubstituted. Statuses all matched (200->200); only body members diverge.

Cause 1 of 5: ListInstances omits the public-endpoint members and the instance status reason.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) ListInstances -> Instances: InstanceList of Instance{Id, Ec2InstanceId, PublicDnsName, PublicIpAddress, PrivateDnsName, PrivateIpAddress, Status: InstanceStatus{State, StateChangeReason, Timeline}, InstanceGroupId, InstanceFleetId, Market, InstanceType, EbsVolumes}. Recorded behavior: every instance entry carries `PublicDnsName` — empty string (`""`) for an instance with no public address, and a DNS-name-shaped value where one exists — and, on the instance-group fixture, `PublicIpAddress` and `Status.StateChangeReason` (an empty structure `{}` while no reason applies) as well.
Emulator: those members are absent (None) from every instance entry.
Why: a client that reads `PublicDnsName`/`PublicIpAddress` to reach a node gets null instead of a definitive "no public address" (""), and strict deserializers and diffing tools break on the absent members; `Status.StateChangeReason` missing removes the per-instance explanation surface.
Fix: ListInstances' instance projection in the EMR crate — serialize `PublicDnsName` (empty string when none), `PublicIpAddress` and `Status.StateChangeReason` rather than eliding them.
Traces: emr-instance-fleet-cluster-list-and-resize#task#19, emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#18.

Cause 2 of 5: the same omission makes whole ListInstances entries unmatchable after a fleet resize.
AWS: recorded behavior — after a fleet resize the operation lists the fleet's instances each carrying `InstanceFleetId`, `InstanceType`, `Market`, `PublicDnsName` ("") and `Status.State` RUNNING.
Emulator: the entries it returns cannot be matched to the recorded ones because they carry no `PublicDnsName`, so the whole list element is reported missing/extra rather than one field.
Why: the post-resize instance inventory is what a client polls to confirm a resize took effect; an entry that does not conform to the recorded instance shape fails any strict assertion on the resize outcome. Listed separately from cause 1 because a fixer must re-replay this step too — it exercises the fleet-resize path, not the steady-state read.
Fix: as cause 1, applied to the fleet-sourced instance projection.
Traces: emr-instance-fleet-cluster-list-and-resize#task#24.

Cause 3 of 5: ListInstanceFleets omits the fleet status reason and the Spot resize timeout action.
AWS: Smithy: ListInstanceFleets -> InstanceFleets: InstanceFleetList of InstanceFleet{..., Status: InstanceFleetStatus{State, StateChangeReason: InstanceFleetStateChangeReason, Timeline}, ResizeSpecifications: InstanceFleetResizingSpecifications}. Recorded behavior: each fleet carries `Status.StateChangeReason` = `{"Message": ""}` (present with an empty message while no reason applies) and, for a fleet created with a Spot resize specification, `ResizeSpecifications.SpotResizeSpecification.TimeoutAction` = `STOP_RESIZING` — the value supplied at creation, echoed back.
Emulator: `Status.StateChangeReason` absent on every fleet, and `ResizeSpecifications.SpotResizeSpecification.TimeoutAction` absent — the configured timeout action is not retained or not projected.
Why: `TimeoutAction` governs what the service does when a Spot resize cannot be satisfied; a client that reads it back to verify its configuration sees nothing configured, and an IaC tool reconciling desired vs actual state reports permanent drift.
Fix: ListInstanceFleets' projection and the instance-fleet record in the EMR crate (retain the resize specification supplied at creation; serialize the status reason).
Traces: emr-instance-fleet-cluster-list-and-resize#task#20.

Cause 4 of 5: ListInstanceGroups omits the last-successfully-applied configuration members.
AWS: Smithy: InstanceGroup{..., Configurations, ConfigurationsVersion, LastSuccessfullyAppliedConfigurations: ConfigurationList ("A list of configurations that were successfully applied for an instance group last time"), LastSuccessfullyAppliedConfigurationsVersion: Long}. Recorded behavior: an instance group that has had no configuration applied still reports `LastSuccessfullyAppliedConfigurations` = `[]` and `LastSuccessfullyAppliedConfigurationsVersion` = `0` — present with their zero values.
Emulator: both members are absent (None) on every instance group.
Why: clients compare `ConfigurationsVersion` against `LastSuccessfullyAppliedConfigurationsVersion` to decide whether a reconfiguration has landed; with the latter absent that comparison has no operand and reconfiguration progress cannot be determined.
Fix: ListInstanceGroups' projection in the EMR crate — serialize both members, defaulting to `[]` and `0`.
Traces: emr-instance-group-cluster-scaling-and-termination-policies#task#23, emr-instance-group-cluster-scaling-and-termination-policies#task#25.

Cause 5 of 5: the auto-scaling policy's CloudWatch dimension keeps the literal `${emr.clusterId}` placeholder.
AWS: Smithy: PutAutoScalingPolicy(ClusterId, InstanceGroupId, AutoScalingPolicy required) -> output {ClusterId, InstanceGroupId, AutoScalingPolicy: AutoScalingPolicyDescription, ClusterArn}. AWS documents `${emr.clusterId}` as a substitution token for a CloudWatch alarm dimension value in an EMR auto-scaling policy: EMR replaces it with the cluster's id when it stores the policy. Recorded behavior confirms it: the echoed policy's `Rules[0].Trigger.CloudWatchAlarmDefinition.Dimensions[0].Value` is the cluster's own id (`j-...`), not the token.
Emulator: echoes `${emr.clusterId}` verbatim, both from PutAutoScalingPolicy and from the policy embedded in ListInstanceGroups' `InstanceGroups[...].AutoScalingPolicy`.
Why: the dimension value is what binds the policy's alarm to this cluster's metrics; an unsubstituted token means the stored policy references a metric dimension that matches nothing, so the scaling rule could never fire, and a client reading the policy back cannot tell which cluster it is scoped to.
Fix: PutAutoScalingPolicy's handler in the EMR crate — substitute `${emr.clusterId}` (and any sibling tokens) with the resolved cluster id before storing the policy, so both the echo and ListInstanceGroups' embedded copy carry the resolved value.
Traces: emr-instance-group-cluster-scaling-and-termination-policies#task#22 (PutAutoScalingPolicy echo) and #task#23 (the same unresolved value inside ListInstanceGroups).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). All 7 clusters are net-new: empty `stub_path`, empty `owned_by`; all are 200->200 body divergences.

1. emr-instance-fleet-cluster-list-and-resize#task#19 ListInstances: `$.Instances[0].PublicDnsName: missing (expected '', got None)`.
2. emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#18 ListInstances: `$.Instances[0].PublicDnsName: missing (expected '<shaped-not-asserted>', got None)`, `$.Instances[0].PublicIpAddress: missing (expected '<shaped-not-asserted>', got None)`, `$.Instances[0].Status.StateChangeReason: missing (expected {}, got None)`.
3. emr-instance-fleet-cluster-list-and-resize#task#24 ListInstances: `$.Instances[0]: missing (expected {'InstanceFleetId': 'if-0000000000002', 'InstanceType': 'm5.xlarge', 'Market': 'ON_DEMAND', 'PublicDnsName': '', 'Status': {'State': 'RUNNING'}}, got {...no PublicDnsName...})` and the same for `$.Instances[1]`; the generated ids, private DNS names, volume ids and timestamps in the actual entries are per-run values and are not the requirement — the absent `PublicDnsName` is.
4. emr-instance-fleet-cluster-list-and-resize#task#20 (cluster also covers #task#25) ListInstanceFleets: `$.InstanceFleets[Name="primary"].Status.StateChangeReason: missing (expected {'Message': ''}, got None)`, `$.InstanceFleets[Name="core"].ResizeSpecifications.SpotResizeSpecification.TimeoutAction: missing (expected 'STOP_RESIZING', got None)`, `$.InstanceFleets[Name="core"].Status.StateChangeReason: missing (expected {'Message': ''}, got None)`.
5. emr-instance-group-cluster-scaling-and-termination-policies#task#23 ListInstanceGroups: `$.InstanceGroups[Name="primary"].LastSuccessfullyAppliedConfigurations: missing (expected [], got None)`, `...Version: missing (expected 0, got None)`, same for `core`, plus `$.InstanceGroups[Name="task"].AutoScalingPolicy.Rules[0].Trigger.CloudWatchAlarmDefinition.Dimensions[0].Value: value_mismatch (expected 'j-0000000000001', got '${emr.clusterId}')`.
6. emr-instance-group-cluster-scaling-and-termination-policies#task#25 (cluster also covers #task#26, #task#27) ListInstanceGroups: the LastSuccessfullyAppliedConfigurations/Version omissions on both groups.
7. emr-instance-group-cluster-scaling-and-termination-policies#task#22 PutAutoScalingPolicy: `$.AutoScalingPolicy.Rules[0].Trigger.CloudWatchAlarmDefinition.Dimensions[0].Value: value_mismatch (expected 'j-0000000000001', got '${emr.clusterId}')`. `j-0000000000001` is this run's cluster id filling the template; the requirement is that the token is replaced by the request's resolved cluster id.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`). All seven must pass:
1. emr-instance-fleet-cluster-list-and-resize#task#19 — ListInstances; assert each entry carries `PublicDnsName` (empty string when the node has no public address).
2. emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#18 — ListInstances; assert `PublicDnsName`, `PublicIpAddress` and `Status.StateChangeReason` are present.
3. emr-instance-fleet-cluster-list-and-resize#task#24 — ListInstances after a fleet resize; assert the entries conform to the recorded instance shape (including `PublicDnsName`).
4. emr-instance-fleet-cluster-list-and-resize#task#20 — ListInstanceFleets; assert each fleet carries `Status.StateChangeReason` and that a fleet created with a Spot resize specification echoes `ResizeSpecifications.SpotResizeSpecification.TimeoutAction`.
5. emr-instance-group-cluster-scaling-and-termination-policies#task#23 and #task#25 — ListInstanceGroups; assert `LastSuccessfullyAppliedConfigurations` == [] and `LastSuccessfullyAppliedConfigurationsVersion` == 0 for groups with no applied configuration.
6. emr-instance-group-cluster-scaling-and-termination-policies#task#22 — PutAutoScalingPolicy whose CloudWatch alarm dimension value is `${emr.clusterId}`; assert the echoed (and later listed) dimension value is the cluster's id, not the token.
