Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__eks.spot-node-group-auto-scaling-group-enables-capacity-rebalance autoscaling__eks.update-nodegroup-config-desired-above-max-rejected-and-auto-scaling-group-unchanged
Issue-Key: autoscaling__eks.spot-node-group-auto-scaling-group-enables-capacity-rebalance|run#27|AssertionError|assert observed == expected, (
Issue-Key: autoscaling__eks.update-nodegroup-config-desired-above-max-rejected-and-auto-scaling-group-unchanged|_wait#23|AssertionError|raise AssertionError(f"{what}: not reached; last read {last!r}")
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# autoscaling__eks: an EKS managed node group's Auto Scaling group carries no MixedInstancesPolicy/CapacityRebalance for SPOT capacity, and never follows UpdateNodegroupConfig scaling changes (2 causes)

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
TWO net-new root causes in the EKS -> EC2 Auto Scaling projection of a managed node group. Both are about the Auto Scaling group EKS provisions on a node group's behalf: it exists (its Min/Max/Desired are readable) but it is a bare shell that neither carries the node group's capacity type nor tracks the node group's later configuration.

Cause 1 of 2: a node group created with capacityType SPOT gets an Auto Scaling group with no MixedInstancesPolicy and no CapacityRebalance.
AWS:      recorded behavior only for the projection itself (EKS's Smithy model describes CreateNodegroup's capacityType/instanceTypes, not the ASG it mints; the EKS User Guide "Managed node groups" / "Capacity Rebalancing" sections state the rule). A SPOT managed node group's Auto Scaling group is created with CapacityRebalance=true, and with a MixedInstancesPolicy whose InstancesDistribution has SpotAllocationStrategy 'price-capacity-optimized', OnDemandBaseCapacity 0 and OnDemandPercentageAboveBaseCapacity 0, and whose LaunchTemplate Overrides list one entry per instance type the node group was created with. An ON_DEMAND node group's Auto Scaling group likewise reports CapacityRebalance (true). DescribeAutoScalingGroups is the operation that must surface all of this.
Emulator: for the same node group DescribeAutoScalingGroups answers CapacityRebalance=None for BOTH the spot and the on-demand group, SpotAllocationStrategy=None, OnDemandBaseCapacity=None, OnDemandPercentageAboveBaseCapacity=None and an EMPTY instance-type override list — i.e. no MixedInstancesPolicy and no CapacityRebalance field at all. Only the sizes (0,1,0) come back, and those are the creation-time values.
Why:      a client that reads the node group's Auto Scaling group to confirm Spot interruption handling (Capacity Rebalancing) or to confirm which instance types the group may diversify over sees an unconfigured on-demand-looking group. Tooling that asserts or edits the MixedInstancesPolicy (Karpenter-adjacent tooling, cost tooling, and any CloudFormation/Terraform drift check over the group) reads drift that is not there, or concludes Spot is not configured.
Fix:      the EKS node-group creation handler's projection into Auto Scaling state — the ASG record a managed node group mints must be populated from the node group's capacityType, instanceTypes and scalingConfig (CapacityRebalance, MixedInstancesPolicy.InstancesDistribution, MixedInstancesPolicy.LaunchTemplate.Overrides) rather than left at defaults, and the autoscaling serializer must emit those members.
Traces:   autoscaling__eks.spot-node-group-auto-scaling-group-enables-capacity-rebalance.

Cause 2 of 2: UpdateNodegroupConfig scaling changes are never propagated to the node group's Auto Scaling group.
AWS:      recorded behavior only (Smithy: UpdateNodegroupConfig takes NodegroupScalingConfig {minSize, maxSize, desiredSize} and returns an Update; EKS rejects a desiredSize above maxSize with InvalidParameterException). An ACCEPTED scaling change is applied to the managed Auto Scaling group, so DescribeAutoScalingGroups reports MinSize/MaxSize/DesiredCapacity equal to the node group's new minSize/maxSize/desiredSize once the Update settles; a REFUSED change leaves the group exactly as it was.
Emulator: after the accepted scaling change the group is still at its creation sizes; the check's wait for "Auto Scaling group sizes follow" is never satisfied and the last read is {'MinSize': 0, 'MaxSize': 1, 'DesiredCapacity': 0}. Because the group never moves at all, the second half of the check (that a REFUSED desired>max update leaves the group unchanged) is also unverifiable: an unchanged group proves nothing when it never changes.
Why:      scaling an EKS managed node group is done through UpdateNodegroupConfig, and every consumer of that scale (the ASG itself, the instances it launches, CloudWatch on the group) reads the Auto Scaling group. Against the emulator a client scales a node group, sees EKS report the new scalingConfig, and finds the group — and therefore the capacity — frozen at creation.
Fix:      the UpdateNodegroupConfig handler (and the node-group Update settlement path) in the EKS crate: applying the node group's new scalingConfig to the linked Auto Scaling group's MinSize/MaxSize/DesiredCapacity in autoscaling state when the update is accepted.
Traces:   autoscaling__eks.update-nodegroup-config-desired-above-max-rejected-and-auto-scaling-group-unchanged.

## Evidence
Suite simparity-behavioral-aws-v1: 365/441 passed; autoscaling__eks 0/2 (0%), both failures net-new (the report marks neither "ALREADY FILED" nor "OWNED by").

[mismatch] autoscaling__eks.spot-node-group-auto-scaling-group-enables-capacity-rebalance
  AssertionError: node group Auto Scaling groups: expected {'spot_capacity_rebalance': True, 'spot_allocation': 'price-capacity-optimized', 'spot_on_demand_base': 0, 'spot_on_demand_above_base': 0, 'spot_types': ['t3.small', 't3a.small'], 'ondemand_capacity_rebalance': True, 'sizes': [(0, 1, 0), (0, 1, 0)]}; got {'spot_capacity_rebalance': None, 'spot_allocation': None, 'spot_on_demand_base': None, 'spot_on_demand_above_base': None, 'spot_types': [], 'ondemand_capacity_rebalance': None, 'sizes': [(0, 1, 0), (0, 1, 0)]}
  Expected (AWS): CapacityRebalance true on BOTH groups; the SPOT group carries MixedInstancesPolicy.InstancesDistribution {SpotAllocationStrategy 'price-capacity-optimized', OnDemandBaseCapacity 0, OnDemandPercentageAboveBaseCapacity 0} and one LaunchTemplate Override per instance type the node group names.
  Actual (emulator): every one of those members is absent/None and the override list is empty; only the sizes match, and those are the creation values.

[mismatch] autoscaling__eks.update-nodegroup-config-desired-above-max-rejected-and-auto-scaling-group-unchanged
  File "check_autoscaling__eks_update_nodegroup_config_desired_above_max_rejected_and_auto_scaling_group_unchanged.py", line 82, in run
  AssertionError: Auto Scaling group sizes follow: not reached; last read {'MinSize': 0, 'MaxSize': 1, 'DesiredCapacity': 0}
  Expected (AWS): after an accepted UpdateNodegroupConfig the group's MinSize/MaxSize/DesiredCapacity equal the node group's new minSize/maxSize/desiredSize.
  Actual (emulator): the group stays at its creation sizes for the whole wait.

## Steps to Reproduce
Boot the emulator and point boto3 eks, autoscaling, ec2 and iam clients at it.
1. Create a VPC with two subnets in two distinct AZs, a cluster role (trust eks.amazonaws.com + AmazonEKSClusterPolicy) and a node role; eks.create_cluster and wait for ACTIVE.
2. Cause 1: eks.create_nodegroup(..., capacityType='SPOT', instanceTypes=['t3.small','t3a.small'], scalingConfig={'minSize':0,'maxSize':1,'desiredSize':0}) and a second node group with capacityType='ON_DEMAND'. Resolve each node group's Auto Scaling group name from DescribeNodegroup resources.autoScalingGroups and call autoscaling.describe_auto_scaling_groups on it.
   Expect: CapacityRebalance True on both; the SPOT group's MixedInstancesPolicy.InstancesDistribution = SpotAllocationStrategy 'price-capacity-optimized', OnDemandBaseCapacity 0, OnDemandPercentageAboveBaseCapacity 0, and MixedInstancesPolicy.LaunchTemplate.Overrides listing t3.small and t3a.small.
   Observed: no MixedInstancesPolicy, CapacityRebalance absent, no overrides.
3. Cause 2: eks.update_nodegroup_config(clusterName=..., nodegroupName=..., scalingConfig={'minSize':0,'maxSize':2,'desiredSize':1}); poll autoscaling.describe_auto_scaling_groups for the group.
   Expect: MinSize/MaxSize/DesiredCapacity follow to 0/2/1. Observed: frozen at 0/1/0.
4. Also confirm eks.update_nodegroup_config with desiredSize > maxSize is refused with InvalidParameterException and leaves the group untouched.
Replay autoscaling__eks.spot-node-group-auto-scaling-group-enables-capacity-rebalance and autoscaling__eks.update-nodegroup-config-desired-above-max-rejected-and-auto-scaling-group-unchanged to confirm.
