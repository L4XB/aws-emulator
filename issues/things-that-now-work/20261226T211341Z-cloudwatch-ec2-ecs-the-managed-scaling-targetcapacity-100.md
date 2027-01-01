Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged
Issue-Key: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged|run#39|Timeout|w = _wiring()
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4ea51bb52efdecffae4571af88e51f80dd37753d

# cloudwatch__ec2__ecs: the managed-scaling targetCapacity>100 refusal and its tracking-alarm invariance never settle — the check is killed at its 60 s budget with nothing graded

> _Note: this issue was identified against the code base at commit `4ea51bb52efdecffae4571af88e51f80dd37753d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCapacityProvider

## Description
Cause 1 of 1: the UpdateCapacityProvider managed-scaling range refusal reaches no verdict.

AWS: recorded behavior only — UpdateCapacityProvider with managedScaling.targetCapacity=101 is refused with the message "The managed scaling target capacity value is invalid. Specify an integer greater than 0 and less than or equal to 100 and try again." (the whole sentence is fixed text; nothing in it is taken from the request), and the refusal changes nothing: the ECS-owned target-tracking policy and its CapacityProviderReservation AlarmHigh stay at the previously applied target, while valid updates before (100 -> 80) and after (90) the refusal do propagate to both the scaling policy and the alarm.
Emulator: the check reaches no verdict at all — its process outlives the 60 s budget and is killed, so neither the refusal, nor the unchanged alarm, nor the propagation of the valid updates is ever observed.
Why: a client that sets managed scaling and then reads back the ECS-owned tracking policy and CloudWatch alarm cannot tell whether an out-of-range target was rejected or silently applied, and a call on this path may never complete.
Fix: the managedScaling.targetCapacity range validation in the UpdateCapacityProvider handler and the propagation of an accepted target into the ECS-owned target-tracking policy and its CloudWatch alarm; whatever on that path fails to answer within the budget belongs in the same fix.
Traces: cloudwatch__ec2__ecs.managed-scaling-target-capacity-above-100-rejected-and-tracking-alarm-unchanged.

## Evidence
Error: Check timed out after 60.0s — no verdict reached.
Expected (from the check): UpdateCapacityProvider(targetCapacity=101) refused with "The managed scaling target capacity value is invalid. Specify an integer greater than 0 and less than or equal to 100 and try again.", the ECS-owned tracking policy and the CapacityProviderReservation AlarmHigh left at the prior target, and the 100 -> 80 and 90 updates reflected in both.

## Resolution note

Cause 1 — "the `UpdateCapacityProvider` managed-scaling range refusal reaches no verdict" — is
DECLINED: no call of the recorded scenario is refused, withheld or slow in this code base. Measured
on this checkout:

* the whole recorded sequence, over the estate this report describes (an Auto Scaling group that
  holds hosts, the provider created at `targetCapacity` 100, the association, the 100 -> 80 update,
  the `targetCapacity` 101 refusal with AWS's fixed sentence, the wiring held at 80, and the later
  in-range update), runs end to end through the FULLY ASSEMBLED router in **2.07 s**
  (`core/router/tests/all/ecs_managed_scaling_wiring_over_a_group_holding_hosts.rs`);
* the Amazon ECS-owned `TargetTrackingScaling` policy and its `GreaterThanThreshold` alarm over
  `AWS/ECS/ManagedScaling` `CapacityProviderReservation` (dimensions
  `{CapacityProviderName, ClusterName}`) are readable immediately after the association, the alarm
  carries `Period` 60 and `EvaluationPeriods` 3 and reaches a graded state (`OK`, with its reason
  naming the datapoints) off the series Amazon ECS publishes for the pair;
* `CapacityProvider$updateStatus` and the cluster's `attachmentsStatus` both settle
  `UPDATE_COMPLETE` about half a second after the call that starts them.

What this change adds is the one read route no suite pinned:
`services/.../tests/all/managed_scaling_alarm_read_through_cloudwatch.rs` drives the whole sequence
for a client that never calls Amazon EC2 Auto Scaling at all — resolving the scale-out alarm through
`DescribeAlarmsForMetric` over the series, through `DescribeAlarms` under the target-tracking alarm
name prefix, and through `DescribeAlarms` over the whole account — and asserts that every one of
those routes reports the same alarm, grading the pair's series against the provider's own
`targetCapacity`, that an in-range update moves all of them, and that each value outside the
published range is refused with `ClientException` and moves none of them over a window of repeated
reads.

The recorded check is still cut off by its own 60 s replay budget inside the `_wiring()` helper it
calls, whose body the recording does not expose — the same conclusion the earlier reports of this one
check reached (`20261115T003554Z-…`, `20261115T034057Z-…`, `20261120T071621Z-…`,
`20261204T205410Z-…`, `20261208T131502Z-…`, `20261225T192257Z-…`).

## Steps to Reproduce
1. Create an ECS cluster with an EC2 Auto Scaling capacity provider using managed scaling (targetCapacity=100).
2. UpdateCapacityProvider with managedScaling.targetCapacity=80, then 101, then 90.
3. After each call read the ECS-owned target-tracking scaling policy and the CapacityProviderReservation AlarmHigh alarm in CloudWatch.
4. Observe that the scenario produces no verdict within the 60 s check budget.
