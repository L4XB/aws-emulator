Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#13|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle again reaches no verdict — the whole budget is consumed with nothing graded

> _Note: this issue was identified against the code base at commit `5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the six-phase latency-breach diagnosis lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) never completes, so not one of its observables is ever graded and no error is ever returned.

AWS:      recorded behavior only for the lifecycle as a whole; each read it makes is modelled and answers immediately. Smithy: cloudwatch DescribeAlarms (output MetricAlarms, 200) returns the MetricAlarm that a CREATE_COMPLETE stack's AWS::CloudWatch::Alarm created, echoing its declared Namespace, MetricName 'Time', ExtendedStatistic 'p90', Period, EvaluationPeriods 3, Threshold, ComparisonOperator 'GreaterThanThreshold', TreatMissingData 'notBreaching' and Unit 'Milliseconds'; cloudwatch GetMetricStatistics (required Namespace/MetricName/StartTime/EndTime/Period, output Label+Datapoints, 200) returns datapoints for samples written by PutMetricData inside the queried window; ssm PutParameter/GetParameter round-trip the two String flags; ecs DescribeServices reports runningCount == desiredCount == 1 for the Fargate publisher service, whose container writes awslogs streams under the declared stream prefix. Flipping the latency flag to `degraded` therefore drives the live p90 series above the threshold and back, and the read-only trajectory (DescribeAlarms, GetMetricStatistics, DescribeStacks, DescribeServices, GetParametersByPath, GetParameter) pins the breach on the dependency.
Emulator: the check produces no assertion at all and is cut off — `Error: Check timed out after 60.0s`. The replay emits no per-phase journal for it, so the stalling step is not identified in this output; the process is still inside one of the check's bounded waits (the stack-terminal-state poll, the service runningCount poll, the first-log-stream poll, the backfilled-samples-readable poll, or the newest-minute series poll) when the runner kills it. Hypothesis: the same Fargate-publisher side effects the sibling X-Ray variants stall on — the deployed container never runs, so no awslogs stream and no PutMetricData frames exist, and the alarm over them never evaluates.
Why:      a client driving the diagnose-a-latency-breach runbook waits forever on state the emulator never reaches: the alarm configuration read-back, the live metric series, the log streams and the diagnosis are all unavailable, and because nothing is refused the client gets no error to act on either.
Fix:      needs bisecting on replay with a larger budget; the components in the chain are the CloudFormation deploy of the estate (including the AWS::CloudWatch::Alarm registration that DescribeAlarms reads), the ECS Fargate service reaching its desired count with its container actually executing (awslogs output under the declared prefix and PutMetricData frames), and CloudWatch alarm state evaluation over that published data.
Traces:   cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

Related OPEN issues that do NOT carry this check's replay key (this run's bare timeout produces no traceback frame, so the replay marked the check neither ALREADY FILED nor OWNED and it is still failing): 20261216T215252Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis.md and 20261219T084254Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis-d5741c.md name this same check; 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md and 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md carry the X-Ray siblings, not this CloudWatch-only variant.

## Evidence
Suite report, heading `### cloudwatch__ecs__ssm` (2/3, 67%, 1 failed, no ALREADY FILED and no OWNED marker):

[mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
  Error: Check timed out after 60.0s

Expected (recording): every phase completes — stack outputs {ClusterName, ServiceName, TaskLogGroupName, TaskDefinitionArn, QuartzLatencyModeParamName, PublishDepMetricsParamName, QuartzBackfillFunctionName, ServiceLatencyAlarmName}; DescribeAlarms on the stack's alarm returns {Namespace: <estate namespace>, MetricName: 'Time', ExtendedStatistic: 'p90', Period: <declared>, EvaluationPeriods: 3, Threshold: <declared>, ComparisonOperator: 'GreaterThanThreshold', TreatMissingData: 'notBreaching', Unit: 'Milliseconds'}; the SSM flags read ('healthy', 'true'); the ECS service reports runningCount == desiredCount == 1; the container's first awslogs stream appears under the declared prefix; backfilled PutMetricData samples become readable through GetMetricStatistics; setting the latency flag to 'degraded' drives the newest minute of the alarmed series above the threshold and back.
Actual (emulator): no assertion was reached — the process was killed inside a bounded wait, so none of those observables was served and no error was returned. The 60 s budget and the minted namespace/parameter/stack names are per-run values, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with the latency estate: AWS::Logs::LogGroup, AWS::ECS::Cluster, task execution/task IAM roles, two AWS::SSM::Parameter String flags (latency mode = 'healthy', publish-dependency-metrics = 'true'), an AWS::ECS::TaskDefinition (Fargate, awsvpc, awslogs with stream prefix 'HLSProcess/container'), an AWS::ECS::Service DesiredCount 1, a backfill AWS::Lambda::Function, and an AWS::CloudWatch::Alarm on p90 of Time/FrameQuartzLag (Period 30, EvaluationPeriods 3, Threshold 15000, GreaterThanThreshold, TreatMissingData notBreaching, Unit Milliseconds); wait for CREATE_COMPLETE.
3. DescribeAlarms on the stack's alarm output and compare the echoed configuration; GetParameter the two flags.
4. Poll ecs DescribeServices until runningCount == desiredCount == 1, then poll logs for the container's first stream under the declared prefix.
5. PutMetricData a backfill window and poll GetMetricStatistics(Statistics=['SampleCount']) until the samples are readable; PutParameter the latency flag to 'degraded' and poll the newest minute of the alarmed series for values above the threshold.
6. Observe that the lifecycle never settles and the replay is killed with nothing graded. Re-replay cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle with a larger budget and record which of those waits never becomes true — that is the component to fix.
