Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0b1db9f8c813fdc640df1b5ff5e67334931229cd

# application-autoscaling__cloudwatch__ec2__ecs__sqs: an alarm-driven step scaling policy never moves the ECS service's desiredCount, so the never-fed-alarm differential is killed at its 600 s budget with nothing graded

> _Note: this issue was identified against the code base at commit `0b1db9f8c813fdc640df1b5ff5e67334931229cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
Cause 1 of 1: a CloudWatch alarm wired to an Application Auto Scaling StepScaling policy never executes the policy, so the ECS service's desiredCount never rises and the whole never-fed-alarm vs fed-twin differential never reaches a verdict.

AWS: recorded behavior only for the end-to-end timing (AWS docs: CloudWatch 'AlarmThatSendsEmail', Application Auto Scaling step scaling). On AWS the scenario settles well inside the check's bounded waits: a Fargate service with desiredCount 1 reaches runningCount 1; a 10 s-period, EvaluationPeriods=1, DatapointsToAlarm=1 alarm on the high-resolution custom metric the check publishes transitions to ALARM within a couple of periods of PutMetricData; the alarm's AlarmActions entry (the StepScaling PolicyARN) is executed; Application Auto Scaling raises the registered ecs:service:DesiredCount target by the step's ScalingAdjustment; DescribeServices reports the new desiredCount; and DescribeScalingActivities records a ScalingActivity whose Cause names the alarm and the policy. Smithy (com.amazonaws.applicationautoscaling): PutScalingPolicy.StepScalingPolicyConfiguration (AdjustmentType ChangeInCapacity, Cooldown, StepAdjustments) and ScalingActivity{ActivityId, Description, Cause, StatusCode} returned by DescribeScalingActivities; Smithy (com.amazonaws.ecs): Service/DescribeServices desiredCount and runningCount.

Emulator: the check reaches no verdict at all — 'the check timed out: its process outlived its 600s budget and was killed'. Every wait in the check is bounded and raises its own AssertionError on expiry (ECS runningCount 180 s, alarm transition to ALARM 90 s, desiredCount application 150 s, the 60 s absence hold), so a process kill means the run was still sitting inside one of those bounded polls when the budget ran out: the awaited state (a Fargate service that reports runningCount == desiredCount, an alarm that leaves INSUFFICIENT_DATA for ALARM on a fed series, or a desiredCount that moves after the alarm action fires) never appeared, and the emulator never answered anything the check could grade.

Why: a client that wires an alarm to a step scaling policy gets no capacity movement at all — desiredCount stays where it was, DescribeScalingActivities stays empty, and nothing in the API surface reports an error. Autoscaling behaviour, cooldown netting and the whole class of 'the alarm that never fired changed nothing' assertions are untestable, and any caller polling for a capacity change hangs until its own deadline instead of observing the scale-out AWS performs.

Fix: the alarm-action execution path — CloudWatch's alarm state evaluation over published metric data and its invocation of an Application Auto Scaling PolicyARN alarm action, and the Application Auto Scaling step-policy executor that applies ChangeInCapacity to the ecs:service:DesiredCount target and records a ScalingActivity; and the ECS service/task lifecycle that must make a Fargate service report runningCount == desiredCount. Open issues 20261216T201249Z-application-autoscaling-cloudwatch-ec2-e-application-autoscaling-cloudwatch-ec2-ecs-sqs-the-never-aaa5b5.md and 20261216T220230Z-application-autoscaling-cloudwatch-ec2-e-application-autoscaling-cloudwatch-ec2-ecs-sqs-an-alarm.md describe a similar scenario but do not carry this check's replay key, so this check is still ungated.

Traces: application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales.

## Evidence
Expected: the check completes inside its 600 s budget, grading (a) the fed control alarm going to ALARM and raising desiredCount from 1 to 2, (b) the never-fed alarm staying INSUFFICIENT_DATA with no state updates and no scaling activity naming it, and (c) the repaired alarm, repointed at the fed series, driving the +2 subject policy and producing a ScalingActivity whose Cause names the policy.

Actual (replay report, verdict mismatch): 'Error: the check timed out: its process outlived its 600s budget and was killed'. No assertion was graded; every intermediate wait in the check is bounded (180 s runningCount, 90 s alarm transition, 150 s desiredCount apply, 60 s hold) and raises on expiry, so the awaited state never arrived.

## Steps to Reproduce
1. Create an ECS cluster and a Fargate service with desiredCount 1 and wait for DescribeServices to report runningCount 1.
2. RegisterScalableTarget for ServiceNamespace=ecs, ScalableDimension=ecs:service:DesiredCount, ResourceId=service/<cluster>/<service>, MinCapacity 1, MaxCapacity 6.
3. PutScalingPolicy a StepScaling policy (AdjustmentType ChangeInCapacity, MetricAggregationType Maximum, one StepAdjustment with MetricIntervalLowerBound 0.0 and ScalingAdjustment 1).
4. PutMetricAlarm on a custom namespace/metric with Period 10, EvaluationPeriods 1, DatapointsToAlarm 1, Threshold 50, GreaterThanThreshold, TreatMissingData=missing, AlarmActions=[the PolicyARN].
5. PutMetricData for that dimension with Value 75 every few seconds and poll DescribeAlarms for StateValue ALARM, then poll DescribeServices for desiredCount > 1 and DescribeScalingActivities for an activity whose Cause names the alarm and policy.
6. Observe that the alarm never drives the policy and desiredCount never moves; the check is killed at its 600 s budget.
