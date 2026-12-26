Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity
Issue-Key: application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity|run#39|AssertionError|assert repaired[0]['StatusCode'] == 'InProgress', (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 82e6fd0e95b4fe234caf1a0e9ac8523eff4d3e93

# application-autoscaling__ecs: a step-scaling activity is reported Successful the moment desiredCount is written, instead of staying InProgress until ECS fulfills the new count

> _Note: this issue was identified against the code base at commit `82e6fd0e95b4fe234caf1a0e9ac8523eff4d3e93`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingActivities

## Description
One root cause, grounded in the single failing behavioral check the suite lists under '### application-autoscaling__ecs' that it marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: Application Auto Scaling closes a scaling activity as terminal-Successful at the instant it writes the ECS service's desiredCount, rather than holding it at InProgress until the underlying ECS service has actually fulfilled that count. Failing check id for this cause: application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity.

AWS:      a ScalingActivity's StatusCode is a lifecycle field. Smithy (application-autoscaling): ScalingActivity.StatusCode -> ScalingActivityStatusCode @required, an enum whose values are Pending | InProgress | Successful | Overridden | Unfulfilled | Failed; ScalingActivity.Description, .Cause, .StartTime are also @required, while .EndTime, .StatusMessage and .Details are optional — i.e. the model distinguishes an activity that is still running (no EndTime, a progress StatusMessage) from one that has reached a terminal state. DescribeScalingActivities returns ScalingActivities newest-first. For the ecs namespace with ScalableDimension ecs:service:DesiredCount, the recorded behavior is: once a step-scaling policy fires, Application Auto Scaling calls ECS UpdateService to set the new desiredCount and records an activity whose Description is the fixed text 'Setting desired count to ' + <the new desired count> + '.' and whose StatusMessage is the fixed text 'Successfully set desired count to ' + <the new desired count> + '. Waiting for change to be fulfilled by ecs.' — in both strings only the count is a value taken from the request/state, the rest is fixed wording, and the trailing 'by ecs.' names the ServiceNamespace. While that fulfilment is outstanding the activity's StatusCode stays 'InProgress'; it only advances to a terminal code (Successful once ECS reports the running count equals the new desiredCount, or Unfulfilled/Failed) when the service-side change actually settles. On an ECS cluster with NO container instances the new tasks can never be placed, so the activity can never leave InProgress — Application Auto Scaling reports its own write as done (that is the StatusMessage) but the ACTIVITY as still in progress.

Emulator: the activity is created with the right Description ('Setting desired count to 3.' for a scale-in from 6 by -3) but with StatusCode 'Successful' immediately. The replayed assertion reads, verbatim: "AssertionError: leg 3: the subject's newest activity is [('Successful', 'Setting desired count to 3.')], expected InProgress -- this estate has no container instances, so ECS can never finish fulfilling the new desiredCount and the activity cannot reach a different terminal state". So the emulator treats 'wrote desiredCount' as 'activity complete' and never consults ECS fulfilment; by the same token it almost certainly also stamps EndTime and the terminal StatusMessage instead of the 'Waiting for change to be fulfilled by ecs.' progress wording.

Why:      a client that polls DescribeScalingActivities to learn whether a scaling action has actually taken effect is told 'Successful' while nothing has been fulfilled — on a cluster that cannot place the tasks it will be told the scale-out succeeded forever. Operators and tooling use exactly this field to distinguish a scaling action that landed from one stuck behind missing capacity (InProgress) or one that was rejected (Unfulfilled/Failed); collapsing all of those into Successful removes the only signal that capacity is short, and makes the Unfulfilled and InProgress enum members unreachable.

Fix:      the Application Auto Scaling crate's scaling-activity state — the component that records an activity when a policy's alarm action is executed and that is read back by the DescribeScalingActivities handler. It must open the activity as InProgress with the 'Successfully set desired count to <count>. Waiting for change to be fulfilled by ecs.' StatusMessage and no EndTime, and only transition it to a terminal StatusCode when the targeted ECS service actually reaches the new desiredCount (Successful) or demonstrably cannot (Unfulfilled/Failed) — not at the moment UpdateService returns.

Traces:   application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity (leg 3).

## Evidence
Failing check application-autoscaling__ecs.a-metric-that-never-breaches-produces-no-scaling-activity — verdict [mismatch].

Detail verbatim:
  File "check_application_autoscaling__ecs_a_metric_that_never_breaches_produces_no_scaling_activity.py", line 415, in run
    assert repaired[0]['StatusCode'] == 'InProgress', (
  AssertionError: leg 3: the subject's newest activity is [('Successful', 'Setting desired count to 3.')], expected InProgress -- this estate has no container instances, so ECS can never finish fulfilling the new desiredCount and the activity cannot reach a different terminal state

Scenario shape (legs 1 and 2 passed, so the alarm wiring, the policy execution and the absence of spurious activities are all correct; only the activity's lifecycle status diverges):
  - Two twin ECS services on clusters with NO container instances, desiredCount 6, registered as scalable targets (ServiceNamespace 'ecs', ScalableDimension 'ecs:service:DesiredCount', MinCapacity 1, MaxCapacity 40).
  - A StepScaling policy with AdjustmentType ChangeInCapacity, MetricAggregationType Maximum, Cooldown 0 and one step adjustment {MetricIntervalUpperBound: 0.0, ScalingAdjustment: -3}.
  - A LessThanThreshold CloudWatch alarm whose AlarmActions is that policy ARN; the subject's threshold is raised in leg 3 so the already-flowing metric value breaches and the policy executes.

Expected (AWS): DescribeScalingActivities(ResourceId=<the subject target>, IncludeNotScaledActivities=True) returns, newest-first, one activity with
  StatusCode    == 'InProgress'
  Description   == 'Setting desired count to <new desired count>.'
  StatusMessage == 'Successfully set desired count to <new desired count>. Waiting for change to be fulfilled by ecs.'
  Cause naming both the alarm and the policy that fired, and no EndTime,
and it stays InProgress because the cluster has no container instances to place the tasks on. (<new desired count> is a value from state — 3 in this recording; the surrounding wording is fixed text.)

Actual (emulator): StatusCode == 'Successful' on that same newest activity, with the Description already correct ('Setting desired count to 3.'). The activity is marked terminally successful although no ECS task was ever placed to fulfil the new count.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ecs.CreateCluster and ecs.CreateService for a service on a cluster with NO registered container instances, desiredCount 6.
3. application-autoscaling.RegisterScalableTarget(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity=1, MaxCapacity=40).
4. application-autoscaling.PutScalingPolicy(PolicyType='StepScaling', StepScalingPolicyConfiguration={AdjustmentType: 'ChangeInCapacity', MetricAggregationType: 'Maximum', Cooldown: 0, StepAdjustments: [{MetricIntervalUpperBound: 0.0, ScalingAdjustment: -3}]}) and keep the returned PolicyARN.
5. cloudwatch.PutMetricAlarm over a custom metric with ComparisonOperator='LessThanThreshold', Period=10, EvaluationPeriods=1, DatapointsToAlarm=1, TreatMissingData='notBreaching' and AlarmActions=[<PolicyARN>], with a Threshold ABOVE the value you publish.
6. cloudwatch.PutMetricData publishing that value repeatedly until the alarm goes to ALARM and ecs.DescribeServices shows desiredCount moved below 6.
7. application-autoscaling.DescribeScalingActivities(ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', IncludeNotScaledActivities=True) — expect the newest activity to read StatusCode 'InProgress' with StatusMessage 'Successfully set desired count to <count>. Waiting for change to be fulfilled by ecs.' and no EndTime, and to STAY InProgress (the cluster has no container instances). Observe StatusCode 'Successful' instead.
8. Re-replay the check id in trace_ids.
