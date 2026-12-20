Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__ecs.high-resolution-cpu-policy-rejected-until-the-service-publishes-20-second-metrics application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it application-autoscaling__ecs.step-scaling-exact-bound-picks-the-step-farther-from-the-threshold-on-both-sides application-autoscaling__ecs.step-scaling-percent-change-with-min-adjustment-magnitude
Issue-Key: application-autoscaling__ecs.high-resolution-cpu-policy-rejected-until-the-service-publishes-20-second-metrics|run#17|AssertionError|assert fast_rev.get("monitoring") == _TWENTY, (
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 89e7ae535ab64a06c01b32aac3343303780c75dc

# application-autoscaling__ecs: 2 net-new causes — a service revision never reports its high-resolution `monitoring` configuration, and the step-scaling cooldown-netting scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `89e7ae535ab64a06c01b32aac3343303780c75dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServiceRevisions

## Description
Two distinct root causes on the ECS-backed Application Auto Scaling path. Both must be closed before this issue is submitted.

Cause 1 of 2 — the ECS service revision omits the `monitoring` member, so the high-resolution scaling precondition can never be satisfied (check: application-autoscaling__ecs.high-resolution-cpu-policy-rejected-until-the-service-publishes-20-second-metrics).
AWS: CreateService accepts a monitoring configuration — {"metricConfigurations":[{"metricNames":["CPUUtilization"],"resolutionSeconds":20}]} — and does NOT echo it in the CreateService response; the configuration surfaces only on the deployed service revision returned by DescribeServiceRevisions, which carries `monitoring` exactly as submitted, while a service created without it has no `monitoring` member on its revision. UpdateService with the same configuration likewise does not echo it and produces a new revision that carries it. Once the 20-second resolution has deployed, PutScalingPolicy accepts a target-tracking policy on PredefinedMetricType ECSServiceAverageCPUUtilizationHighResolution (minting 2 alarms); on a service still on the default 60-second metrics the same policy is refused with HTTP 400 ValidationException "High-resolution metrics are not fully enabled on the ECS service." (whole message fixed text) and no policy is attached (recorded behavior).
Emulator: the settled revision of the 20-second service reads `monitoring` as absent (None), so the configuration submitted on CreateService is lost between CreateService and DescribeServiceRevisions and the high-resolution precondition can never be observed as satisfied.
Why: a client that enables 20-second metrics and then reads DescribeServiceRevisions to confirm the resolution deployed never sees it, and cannot distinguish a service eligible for a high-resolution policy from one that is not.
Fix: ECS CreateService/UpdateService state (persist the monitoring configuration) and the DescribeServiceRevisions serializer that must report it; the Application Auto Scaling high-resolution precondition reads the same state.

Cause 2 of 2 — the step-scaling cooldown-netting scenario reaches no verdict (check: application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it).
AWS: a step-scaling action taken inside a prior action's Cooldown adds only the difference between the new adjustment and the step already applied, and an action after the Cooldown window has elapsed adds the whole adjustment, each recorded as a Successful scaling activity that moves the ECS service's desiredCount (recorded behavior).
Emulator: the check's process outlived its 600 s budget and was killed — neither the in-window netting nor the post-window full step is ever observable.
Why: a client cannot predict the capacity a second breach inside a cooldown produces, and code polling DescribeScalingActivities or desiredCount for either movement never completes.
Fix: the step-scaling engine's cooldown netting and activity recording, plus whichever call in the scenario does not settle. The open issue 20261216T201249Z-application-autoscaling-ecs-the-step-scaling-cooldown-netting.md describes the same scenario and is still open; this replay confirms it remains failing on the same check.

## Evidence
Cause 1: AssertionError "the 20 s service's revision reads monitoring None" at the assertion fast_rev.get('monitoring') == {'metricConfigurations': [{'metricNames': ['CPUUtilization'], 'resolutionSeconds': 20}]}; the later legs (policy accepted on the 20 s service, refused with ValidationException 'High-resolution metrics are not fully enabled on the ECS service.' on the 60 s one, accepted after UpdateService) were never reached.
Cause 2: Error: the check timed out: its process outlived its 600s budget and was killed — no verdict; expected the in-cooldown step to add only the difference and the post-cooldown step to add the whole adjustment.

## Steps to Reproduce
Cause 1: create an ECS cluster and FARGATE task definition, CreateService with monitoring={'metricConfigurations':[{'metricNames':['CPUUtilization'],'resolutionSeconds':20}]} and a sibling service without it, register both on ecs:service:DesiredCount, then read DescribeServiceRevisions for the deployed revision of each and PutScalingPolicy with PredefinedMetricType ECSServiceAverageCPUUtilizationHighResolution on each. Cause 2: replay application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it.
