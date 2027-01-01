Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting|_holds_for#18|Timeout|raise AssertionError(f"{description} stopped holding; observed {val!r}")
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 700f52ad9dc1fa7154cc143014acd3227be33897

# autoscaling: a launch gated by two EC2_INSTANCE_LAUNCHING lifecycle hooks is still never observably held at Pending:Wait, so the consumed-action CompleteLifecycleAction refusal, its inertness and the second hook's admission stay unreachable

> _Note: this issue was identified against the code base at commit `700f52ad9dc1fa7154cc143014acd3227be33897`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteLifecycleAction

## Description
One net-new root cause in the autoscaling crate. It is grounded in the ONLY failing check of this replay that the suite report marks neither "ALREADY FILED" nor "OWNED by" an open issue — every other autoscaling-family failure in this run (24 of the 25 listed failures, across autoscaling, autoscaling__cloudformation__ec2, autoscaling__cloudtrail, autoscaling__codedeploy, autoscaling__ec2, autoscaling__ec2__elbv2, autoscaling__ec2__events__sqs, autoscaling__ec2__sns__sqs, autoscaling__ecs__elbv2, autoscaling__events, autoscaling__lambda) is marked OWNED by an open issue and is skipped.

=== Cause 1 of 1: a group carrying TWO EC2_INSTANCE_LAUNCHING lifecycle hooks never produces an instance that DescribeAutoScalingGroups reports held at Pending:Wait, so neither the already-consumed CompleteLifecycleAction refusal, nor the inertness of that refusal, nor the remaining hook's admission of the SAME instance to InService is ever reachable. Failing check: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting ===

AWS: Smithy (services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01, com.amazonaws.autoscaling#AutoScaling_2011_01_01) models PutLifecycleHook with input PutLifecycleHookType{LifecycleHookName AsciiStringMaxLen255 @length 1..255 @pattern ^[A-Za-z0-9\-_\/]+$ @required, AutoScalingGroupName XmlStringMaxLen255 @length 1..255 @required, LifecycleTransition, RoleARN, NotificationTargetARN, NotificationMetadata, HeartbeatTimeout, DefaultResult LifecycleActionResult}, output PutLifecycleHookAnswer (empty), errors LimitExceededFault (client, httpError 400, awsQueryError LimitExceeded) and ResourceContentionFault (server, 500, ResourceContention); and CompleteLifecycleAction with input CompleteLifecycleActionType{LifecycleHookName @required @length 1..255, AutoScalingGroupName ResourceName @required, LifecycleActionToken @length 36..36, LifecycleActionResult @required, InstanceId XmlStringMaxLen19 @length 1..19}, output CompleteLifecycleActionAnswer (empty), modeled error ResourceContentionFault only. AWS behavior for this scenario: with two launching hooks installed on the group (LifecycleTransition=autoscaling:EC2_INSTANCE_LAUNCHING, HeartbeatTimeout=3600, DefaultResult=CONTINUE), an accepted capacity increase launches an instance that DescribeAutoScalingGroups reports in Instances[] with LifecycleState "Pending:Wait", and it STAYS there while any hook of that transition still has an outstanding action. CompleteLifecycleAction(LifecycleActionResult=CONTINUE, InstanceId=<id>) addressed at hook A answers HTTP 200 and consumes ONLY hook A's action — the instance is still "Pending:Wait" because hook B is unsatisfied. Repeating the identical call on the action it already consumed is refused — recorded behavior only for the status/code, since ValidationError is the service's common query-protocol client refusal and is not modeled on this operation: HTTP 400, Error Code "ValidationError", Message "No active Lifecycle Action found with instance ID <InstanceId> and HookName <LifecycleHookName>". Fixed text of that message: "No active Lifecycle Action found with instance ID " and " and HookName "; its ONLY variable parts are the InstanceId and the LifecycleHookName taken from the request — never an id or name copied from one recorded run. That refusal is INERT: the instance must still be reported at "Pending:Wait" at every later instant (the check holds that for ~120 s). Finally, CompleteLifecycleAction addressed at hook B (CONTINUE, same InstanceId) admits that SAME instance: LifecycleState becomes "InService", the instance id is unchanged (an admission, not a replacement), and ec2.DescribeInstances reports it with State.Name "running".

Emulator: the scenario reaches no verdict at all. The replay reports only "Check timed out after 60.0s" — no traceback, no assertion verdict and no response body. The check's FIRST wait, the poll of DescribeAutoScalingGroups for exactly one Instances[] member in "Pending:Wait" after SetDesiredCapacity(DesiredCapacity=1, HonorCooldown=false), never completes, so nothing after it runs: no 200 from the first CompleteLifecycleAction, no 400/ValidationError body, no post-refusal state read, no InService admission. None of the check's own assertions fired, so the emulator never exposed a held launch at all.

Why: a client that uses launching lifecycle hooks to run its own bootstrap before an instance takes traffic can never observe the hold it depends on. Its waiter for Pending:Wait hangs indefinitely, it cannot learn when to do hook work, and it cannot distinguish "my action was already consumed" (a 400 it must stop retrying) from "the group never parked an instance at all". The absence guarantee is lost too: a client cannot establish that a refused completion did not prematurely release an instance that other hooks still gate.

Fix: the autoscaling crate's group capacity-reconciliation component together with the lifecycle-hook hold bookkeeping and the CompleteLifecycleAction handler/validation. An accepted capacity increase on a group carrying EC2_INSTANCE_LAUNCHING hooks must materialise the launch and park the instance at Pending:Wait where DescribeAutoScalingGroups projects it; each outstanding hook must own its own pending action, so completing one leaves the instance held; a completion addressed at an already-consumed or absent action must be refused 400 ValidationError with the message template above and must leave the instance's LifecycleState and the remaining holds untouched; and the last outstanding hook's completion must drive Pending:Wait -> InService with the same id resolvable as "running" in the EC2 store.

Related issues, none of which covers this check in this run: open 20261215T173520Z-autoscaling-a-launch-held-by-two-ec2-instance.md describes the same scenario but its stored replay key pins a timeout inside the _holds_for frame, and this run was killed earlier (during the first Pending:Wait poll, with no traceback), so the suite did not mark the check as owned by it. FIXED issue 20261221T194913Z-autoscaling-a-launch-gated-by-two-ec2-instance.md (and before it 20261206T004053Z, 20261204T215718Z, 20261204T113224Z) claimed exactly this scenario and it still does not converge — this is NOT a reopened refusal, because the refused call is never reached, so nothing is refused here. Open issue 20261214T093626Z-autoscaling-2-net-new-causes-a-group-s.md covers the same family of non-convergence for SetDesiredCapacity/SuspendProcesses but carries only those two checks' replay keys.

Traces: autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 611/637 checks passed (95.9%), 24 mismatched + 2 errored, 0 skipped, bootstrap_signal false — the emulator is up and answering (autoscaling 331/336, autoscaling__ec2__kms 11/11, autoscaling__cloudwatch__ec2 14/14, autoscaling__iam 5/5, autoscaling__sqs 7/7). Of the 25 listed failing checks, 24 are marked "OWNED by" an open issue and are skipped; the one below is the remainder.

[mismatch] autoscaling.complete-lifecycle-action-reused-on-a-consumed-action-rejected-and-the-instance-stays-waiting
Replay error, verbatim and complete: "Check timed out after 60.0s" — no traceback, no assertion verdict, no response body produced.

Expected (AWS):
  - PutLifecycleHook x2 (LifecycleTransition=autoscaling:EC2_INSTANCE_LAUNCHING, HeartbeatTimeout=3600, DefaultResult=CONTINUE) -> HTTP 200 each; DescribeLifecycleHooks lists both hook names on the group.
  - SetDesiredCapacity(DesiredCapacity=1, HonorCooldown=false) -> HTTP 200, and exactly one Instances[] member reaches LifecycleState "Pending:Wait".
  - CompleteLifecycleAction(LifecycleHookName=<hook A>, LifecycleActionResult=CONTINUE, InstanceId=<that id>) -> HTTP 200; the instance is STILL "Pending:Wait" (hook B outstanding).
  - The identical call repeated -> HTTP 400, Error Code "ValidationError", Message "No active Lifecycle Action found with instance ID <InstanceId> and HookName <hook A>" (fixed text "No active Lifecycle Action found with instance ID " / " and HookName "; variable parts = the request's InstanceId and LifecycleHookName).
  - Over a ~120 s absence window after that refusal the instance's LifecycleState stays exactly {"Pending:Wait"}.
  - CompleteLifecycleAction(LifecycleHookName=<hook B>, CONTINUE, same InstanceId) -> the SAME id reaches "InService" (no replacement) and ec2.DescribeInstances reports State.Name "running".

Actual (emulator): none of those observations is produced. The run is killed at the replay cap during the very first wait — the poll for one instance at "Pending:Wait" — so the emulator never exposed a held launch, never answered the first completion, and never produced the consumed-action refusal or the final admission.

No per-run value (instance id, group name, hook name, timestamp, request id, host/port) is part of the expectation; only the fixed message text plus the request-derived variable parts are.

## Steps to Reproduce
Setup: ssm.GetParameter(Name=/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64) for the AMI; ec2.CreateLaunchTemplate(LaunchTemplateData={ImageId=<that AMI>, InstanceType=t3.micro, TagSpecifications for instance+volume}); two subnets in "available" AZs that offer t3.micro, for VPCZoneIdentifier.

1. autoscaling.CreateAutoScalingGroup(AutoScalingGroupName=<name>, LaunchTemplate={LaunchTemplateName=<template>, Version=$Latest}, MinSize=0, MaxSize=1, DesiredCapacity=0, VPCZoneIdentifier="<subnet-a>,<subnet-b>", HealthCheckGracePeriod=0).
2. autoscaling.PutLifecycleHook twice (hook A, hook B) with LifecycleTransition="autoscaling:EC2_INSTANCE_LAUNCHING", HeartbeatTimeout=3600, DefaultResult="CONTINUE"; confirm both names appear in DescribeLifecycleHooks(AutoScalingGroupName=<name>).
3. autoscaling.SetDesiredCapacity(AutoScalingGroupName=<name>, DesiredCapacity=1, HonorCooldown=false).
4. Poll autoscaling.DescribeAutoScalingGroups(AutoScalingGroupNames=[<name>]) until exactly one Instances[] entry reports LifecycleState "Pending:Wait". Against the emulator this never happens and the check is killed at its 60 s cap — every step below is unreachable.
5. autoscaling.CompleteLifecycleAction(LifecycleHookName=<hook A>, AutoScalingGroupName=<name>, LifecycleActionResult="CONTINUE", InstanceId=<that id>) -> expect HTTP 200 and the instance STILL "Pending:Wait".
6. Repeat the exact call from step 5 -> expect HTTP 400, Error Code "ValidationError", Message "No active Lifecycle Action found with instance ID <InstanceId> and HookName <hook A>".
7. Re-read DescribeAutoScalingGroups repeatedly for ~120 s: the instance's LifecycleState must stay "Pending:Wait".
8. autoscaling.CompleteLifecycleAction(LifecycleHookName=<hook B>, AutoScalingGroupName=<name>, LifecycleActionResult="CONTINUE", InstanceId=<that id>) -> poll until the SAME id reports LifecycleState "InService" and ec2.DescribeInstances(InstanceIds=[<id>]) reports State.Name "running".
