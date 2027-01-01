Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__cloudformation.deploy-instance-refresh-update-replaces-the-instance-once-its-successor-is-healthy
Issue-Key: autoscaling__cloudformation.deploy-instance-refresh-update-replaces-the-instance-once-its-successor-is-healthy|run#17|Timeout|serving = _in_service(_group(autoscaling, group_name))
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: b1c8962fd87851ece5209e1ce8c274fc9b8b78a3
Issue-Resolution: FIXED — an instance refresh waited its `InstanceWarmup` after its LAST
 replacement too, where there is no next instance to move on to, so a stack update held open for
 the refresh of a single-instance group reported no terminal status for that whole period. The
 warmup is now owed only where the refresh still has an instance to replace; this branch carries
 the clause for a ROLLBACK of a group that has a WARM POOL (a rollback takes no warm-pool step, so
 the pool's pending instances are not instances IT moves on to), mainline having landed the
 group's own half while this was in review. The replay key is `fixed`; see "Resolution" below.

# autoscaling__cloudformation: an AutoScalingInstanceRefresh stack update never settles — the check's poll of DescribeStacks/DescribeAutoScalingGroups never reaches a terminal state and the scenario times out

## Resolution — FIXED

* The difference: the group served one instance, the refresh replaced it, and then the refresh
  stayed `InProgress` for the whole `InstanceWarmup` the update policy stated before reporting
  `Successful`, so `DescribeStacks` reported no terminal status inside a client's poll loop.
* The rule: `InstanceWarmup` is "a time period, in seconds, during which an instance refresh waits
  before moving on to replacing the next instance after a new instance enters the `InService`
  state", so the wait paces one replacement against the NEXT and a refresh with none left owes it
  nothing; the wait at the END of a refresh is the separate member the model states for that end,
  `BakeTime`. The instances a refresh moves on to are the members of its group it has left and,
  after them, its warm pool's own — except for a rollback, which replaces back what the refresh
  added to the group and takes no warm-pool step at all.
* The code: `state/refresh_plan.rs` added the warmup to every step's due instant, the one after
  the last replacement included. It is now gated on `has_a_replacement_left()`, whose warm-pool
  half this branch excluded for a rolling-back refresh.
* Covered by `tests/all/instance_refresh_warmup_paces_the_next_instance.rs` (the refresh DOES hold
  for the warmup before the warm pool it moves on to) and
  `tests/all/refresh_warmup_with_a_warm_pool.rs` (the rollback of such a refresh does not), beside
  mainline's `tests/all/refresh_instance_warmup_between_replacements.rs` for a group with no pool.

> _Note: this issue was identified against the code base at commit `b1c8962fd87851ece5209e1ce8c274fc9b8b78a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: a CloudFormation stack update that moves an AWS::AutoScaling::AutoScalingGroup to a new launch template version under UpdatePolicy.AutoScalingInstanceRefresh (Strategy Rolling, Preferences MinHealthyPercentage 100 / MaxHealthyPercentage 200 / InstanceWarmup <n>) never reaches an observable terminal outcome, so a client polling the stack and the group gets stuck.

AWS: recorded behavior only (reference https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-attribute-updatepolicy.html). A stack carrying this UpdatePolicy creates (CREATE_COMPLETE), the group launches its one instance and reports it InService/Healthy on the launch template version the stack output names; UpdateStack with a new launch template version starts exactly one instance refresh, the original instance stays InService/Healthy until its successor is InService/Healthy (MinHealthyPercentage 100 / MaxHealthyPercentage 200 surge), the stack reaches UPDATE_COMPLETE, DescribeInstanceRefreshes reports exactly one refresh with Status "Successful", and the group then runs one new instance on the new version. Every one of those reads reaches a terminal/settled value promptly — a client never waits indefinitely on them.

Emulator: the scenario does not complete at all — the check is cut off with "Check timed out after 60.0s" while still polling. No step produces a terminal stack status / settled group reading inside the replay budget, so the refresh scenario cannot be observed end to end. The loops involved are DescribeStacks(StackName=<stack id>).Stacks[0].StackStatus read until it is in a terminal set, and DescribeAutoScalingGroups(AutoScalingGroupNames=[<group>]).Instances read until an InService/Healthy instance appears; one of these never settles.

Why: a client that deploys an instance-refresh-governed Auto Scaling group and waits for the deployment (every CLI/CDK/CloudFormation waiter does) hangs instead of observing CREATE_COMPLETE/UPDATE_COMPLETE and a healthy instance. The deployment is neither reported successful nor reported failed, so automation blocks rather than proceeding or rolling back.

NOTE: open issue 20261229T122724Z-autoscaling-cloudformation-5-net-new-causes-a-stack.md names this same check under its Cause 3 ("no read during the refresh found the original InService and Healthy beside a successor"), but that issue's replay key for this check is the `assert overlaps` AssertionError at run#19; the failure replayed here is a different mode — the scenario never gets as far as that assertion, it times out while polling — so it is filed here and not treated as covered.

Fix: the AWS::AutoScaling::AutoScalingGroup resource handler's create/update path in CloudFormation plus the Auto Scaling instance-refresh engine: the stack must progress to a terminal status after an UpdatePolicy-driven refresh, the group must bring its instance to InService/Healthy after create, and the refresh must advance to a terminal Status rather than leaving both the stack and the group in a non-settling state.

Traces: autoscaling__cloudformation.deploy-instance-refresh-update-replaces-the-instance-once-its-successor-is-healthy

## Evidence
Replay verdict [mismatch] for check autoscaling__cloudformation.deploy-instance-refresh-update-replaces-the-instance-once-its-successor-is-healthy, error detail: "Check timed out after 60.0s".

Expected (AWS): the sequence CreateStack -> DescribeStacks reaches CREATE_COMPLETE; DescribeAutoScalingGroups shows one instance InService/Healthy on the stack's launch template version; UpdateStack -> DescribeStacks reaches UPDATE_COMPLETE with reads during the refresh finding the original instance InService/Healthy beside a new instance id; DescribeInstanceRefreshes returns exactly one entry with Status "Successful"; the group finally runs one new instance on the new launch template version.

Actual (emulator): no terminal/settled value is ever read — the scenario is still polling when the replay budget expires, so the stack status and/or the group's instance state never advances. (The 60 s figure is this run's budget, not a requirement; the requirement is that the stack status and group state settle rather than never settling.)

## Steps to Reproduce
1. Pick an available zone offering t3.micro (ec2 DescribeInstanceTypeOfferings / DescribeAvailabilityZones).
2. CreateStack with a template containing AWS::EC2::VPC + AWS::EC2::Subnet, an AWS::EC2::LaunchTemplate, and an AWS::AutoScaling::AutoScalingGroup (MinSize 1, MaxSize 2, DesiredCapacity 1, HealthCheckType EC2, VPCZoneIdentifier the subnet, LaunchTemplate pinned to Fn::GetAtt Template.LatestVersionNumber) with UpdatePolicy {"AutoScalingInstanceRefresh": {"Strategy": "Rolling", "Preferences": {"MinHealthyPercentage": 100, "MaxHealthyPercentage": 200, "InstanceWarmup": 60}}}.
3. Poll DescribeStacks(StackName=<stack id>) until a terminal status; expect CREATE_COMPLETE.
4. Poll DescribeAutoScalingGroups(AutoScalingGroupNames=[<group>]) until one instance is InService and Healthy.
5. UpdateStack with the same template but a changed launch template data (new version), polling DescribeStacks and DescribeAutoScalingGroups every 2 s.
6. Observe that the polls never reach a terminal stack status / settled group state, instead of UPDATE_COMPLETE with a Successful refresh from DescribeInstanceRefreshes(AutoScalingGroupName=<group>).
