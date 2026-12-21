Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-suspended-scale-in-holds-while-scale-out-still-fires
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 89e7ae535ab64a06c01b32aac3343303780c75dc

# application-autoscaling__cloudwatch__ec2__ecs__elbv2: the step-scaling continuing-alarm cooldown scenario still reaches no verdict — the check is killed at its 600 s budget

> _Note: this issue was identified against the code base at commit `89e7ae535ab64a06c01b32aac3343303780c75dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1 — a step policy driven by an alarm that only STAYS in ALARM never produces an observable post-cooldown step, and the scenario never settles.
AWS: a StepScaling policy whose CloudWatch alarm enters ALARM applies its ChangeInCapacity once, then adds nothing while the alarm merely stays in ALARM inside the policy's Cooldown, and applies the whole next step once the Cooldown has elapsed — each movement recorded as a Successful scaling activity against the ECS service's desiredCount (recorded behavior).
Emulator: the check's process outlived its 600 s budget and was killed, so no capacity movement or activity was ever observed — the scenario reaches no verdict at all.
Why: a client wiring an alarm to a step policy sees neither the first step, nor the cooldown suppression, nor the post-cooldown step; any code polling DescribeScalingActivities or the service's desiredCount waits forever.
Fix: the alarm-evaluation -> scaling-policy execution path (the step-scaling engine and its cooldown bookkeeping) and whichever call in the chain does not settle. The open issue 20261216T201249Z-application-autoscaling-cloudwatch-ec2-e-application-autoscaling-cloudwatch-ec2-ecs-elbv2-a-step-a6c673.md describes the same scenario and is still open; this replay confirms it remains failing on the same check.
Traces: the failing check below.

## Evidence
Error: the check timed out: its process outlived its 600s budget and was killed. Expected: one step applied on the alarm's transition into ALARM, no further movement inside the Cooldown while the alarm stays in ALARM, and the full next step after the Cooldown elapses, each a Successful activity.

## Steps to Reproduce
Replay check application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends: create the ECS service behind an ELBv2 target group, register the ecs:service:DesiredCount target, put a StepScaling policy with a Cooldown, wire a CloudWatch alarm to it, drive the metric so the alarm enters and stays in ALARM, and poll DescribeScalingActivities/desiredCount across the cooldown boundary.
