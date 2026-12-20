Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action|_receive#27|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Key: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle|_drain#6|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 8cd8ba26cc80c4f0f965f9e9d50ac50f2eef0749

# cloudwatch: the ActionsEnabled gate on a forced transition and the CloudFormation metric-stream lifecycle both reach no verdict — 2 net-new causes

> _Note: this issue was identified against the code base at commit `8cd8ba26cc80c4f0f965f9e9d50ac50f2eef0749`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisableAlarmActions

## Description
Two net-new root causes under the `### cloudwatch` suite heading. Both surviving failures of this sweep: every other cloudwatch failure in the report is marked OWNED by an open issue or ALREADY FILED (the `CreateResourceMetricsConfiguration` stub). Each cause below is a separate work item and must be closed on its own; the bundle is only a filing convenience.

=== Cause 1 of 2: DisableAlarmActions/EnableAlarmActions around a SetAlarmState-forced transition never reaches an observable outcome ===
Failing check: cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action

AWS:      Smithy: DisableAlarmActions / EnableAlarmActions take only `AlarmNames` (list, @length 0..100, required), return an empty output and model NO errors; the switch they flip is reported as `MetricAlarm$ActionsEnabled` by DescribeAlarms. SetAlarmState documents the delivery: "When the updated state differs from the previous value, the action configured for the appropriate state is invoked. For example, if your alarm is configured to send an Amazon SNS message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an SNS message." So on AWS, for a metric alarm whose AlarmActions name an SNS topic that an SQS queue is subscribed to: (a) with actions enabled, SetAlarmState(ALARM) delivers exactly one notification, whose `Message` JSON carries `AlarmName` = the alarm named in the request, `NewStateValue` = "ALARM" and `NewStateReason` = the `StateReason` the request carried; (b) after DisableAlarmActions, DescribeAlarms reports ActionsEnabled false and a FRESH transition into ALARM delivers nothing at all — the queue receives no message over the window and GetQueueAttributes reports ApproximateNumberOfMessages 0; (c) after EnableAlarmActions, DescribeAlarms reports ActionsEnabled true and the next transition into ALARM delivers exactly one notification, whose `NewStateReason` is that transition's reason — the suppressed transition's notification is never released retroactively.

Emulator: the replay reports `Error: Check timed out after 60.0s` for this check. No step of the scenario is observable: neither the positive control (the first forced transition's notification arriving on the subscribed queue), nor the withholding while ActionsEnabled is false, nor the single delivery after the actions are switched back on. Hypothesis: the check's FIRST blocking wait is the positive control — it loops on ReceiveMessage until one notification arrives (helper `_wait_for_messages`, up to 90 s) — so a forced transition whose SNS publish never reaches the subscribed queue in this checkout (cross-service publish out of `state/alarm_actions.rs` → the topic's access-policy evaluation in `sns_topic_authorization::publish_refusal` for an SQS-subscribed topic carrying the condition `ArnEquals aws:SourceArn`) consumes the whole budget there; the alternative blocking point is the absence window the check holds after DisableAlarmActions. Either way nothing about the gate is served inside the budget.

Why:      a client cannot use DisableAlarmActions/EnableAlarmActions as a notification gate. It has no way to confirm that a muted alarm withheld its SNS notification nor that re-enabling released only the next transition's, so a runbook that mutes an alarm during maintenance behaves unverifiably — and if the publish never lands at all, every SetAlarmState-driven notification path is silently dead.

Fix:      the alarm-action execution path of the CloudWatch service — the notification settle/deliver stage reached from the SetAlarmState handler and the alarm clock it arms — together with the cross-service SNS publish and the ActionsEnabled gate that selects which transitions fire actions.

Traces:   cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action. Relevant source: services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/ops/set_alarm_state.rs:195-206 (the write, then `alarm_actions::settle_alarms` / `drive_alarm_clock`) and services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_actions.rs:328-367 (`AlarmNotification::of_transition`, which reads `actions_enabled`). The open issues 20261217T130635Z-application-autoscaling-cloudwatch-ecs-the-muted-alarm-actionsenabled.md and 20261218T062951Z-application-autoscaling-cloudwatch-ecs-the-muted-alarm-actionsenabled-27109f.md describe the same ActionsEnabled gate as seen from Application Auto Scaling (a scaling-policy action, not an SNS action) and do not carry this check's replay key; a triager may want to read them together with this one.

=== Cause 2 of 2: the CloudFormation-deployed metric-stream estate (GetMetricStream / ListMetricStreams / StopMetricStreams lifecycle) never reaches a verdict ===
Failing check: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle

AWS:      Smithy: GetMetricStream(Name @length 1..255) returns Arn, Name, IncludeFilters, ExcludeFilters, FirehoseArn, RoleArn, State (MetricStreamState), CreationDate, LastUpdateDate, OutputFormat, StatisticsConfigurations, IncludeLinkedAccountsMetrics, and models ResourceNotFoundException (HTTP 404, awsQueryError code ResourceNotFoundException); ListMetricStreams is @paginated (NextToken/NextToken/MaxResults @range 1..500) over `Entries`; StopMetricStreams(Names, required) returns an empty output. For a stack declaring two AWS::CloudWatch::MetricStream resources over one Firehose delivery stream, AWS serves: GetMetricStream on the exclude stream reporting `ExcludeFilters` as the template lists them (one entry, Namespace AWS/EC2 with its MetricNames in template order) and FirehoseArn equal to the stack's delivery-stream ARN; GetMetricStream on the include stream reporting ONLY `IncludeFilters` (ExcludeFilters absent); State "running" for both; ListMetricStreams enumerating both Entries by name across its pages; StopMetricStreams moving both to State "stopped"; and, once the stack is deleted, GetMetricStream answering ResourceNotFoundException with an EMPTY message (recorded behavior for the message; the model documents only the error shape).

Emulator: the replay reports `Error: Check timed out after 60.0s` for this check. No phase of the lifecycle is observable — not the deployed filters/FirehoseArn/State, not the ListMetricStreams+GetMetricStream walk, not the stopped states, not the post-destroy ResourceNotFoundException. Hypothesis: the scenario stalls in its first phase, where it polls DescribeStacks every 10 s for the stack (S3 bucket + bucket policy + two IAM roles + a Firehose delivery stream + two AWS::CloudWatch::MetricStream resources) to reach a TERMINAL status — a stack that never leaves CREATE_IN_PROGRESS consumes the whole budget there; the alternative stall is the post-StopMetricStreams quiet period the check holds on the destination bucket.

Why:      a client that provisions metric streams through CloudFormation cannot observe them at all: it never learns whether the exclude/include filters landed as declared, whether the streams read running, whether StopMetricStreams quiesced them, or whether destroying the stack removed them — so the whole CFN-managed metric-stream lifecycle is unusable against this emulator.

Fix:      the CloudFormation provisioning of AWS::CloudWatch::MetricStream (its resource handler and the stack's progression to a terminal status) plus the CloudWatch metric-stream read/stop path (GetMetricStream, ListMetricStreams, StopMetricStreams) and the deletion that must make GetMetricStream answer ResourceNotFoundException.

Traces:   cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle. The open issue 20261217T020457Z-monitoring-cloudwatch-query-definition-and-metric-stream-refusals-use.md covers metric-stream REFUSAL messages, not this lifecycle, and does not carry this check's replay key.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1302/1455 passed (89.5%), 111 mismatched, 42 errored, bootstrap_signal false. Service heading `### cloudwatch`: 736/769 (96%), 33 failed — 31 of those carry an OWNED marker and one carries ALREADY FILED (`CreateResourceMetricsConfiguration`); the two below carry neither.

[mismatch] cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action
  Expected (AWS): after PutMetricAlarm(AlarmActions=[<topic ARN>]) with an SQS queue subscribed to that topic — (1) SetAlarmState(StateValue=ALARM, StateReason=<reason A>) delivers exactly one message whose Message JSON has AlarmName=<alarm>, NewStateValue="ALARM", NewStateReason=<reason A>; (2) after DisableAlarmActions, DescribeAlarms reports ActionsEnabled=false and a fresh OK→ALARM transition delivers NOTHING (empty receives over the whole window, ApproximateNumberOfMessages=0); (3) after EnableAlarmActions, DescribeAlarms reports ActionsEnabled=true and the next OK→ALARM transition delivers exactly one message whose NewStateReason is that transition's reason.
  Actual (emulator): `Error: Check timed out after 60.0s` — the check is killed at its budget and none of (1), (2) or (3) is served. The first blocking wait is the positive control's `_wait_for_messages(expected_count=1, timeout_s=90.0)` over ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=2).

[mismatch] cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle
  Expected (AWS): the stack reaches CREATE_COMPLETE; GetMetricStream(<exclude>) returns ExcludeFilters == [{Namespace: "AWS/EC2", MetricNames: ["CPUUtilization","NetworkIn","NetworkOut","DiskReadBytes","DiskWriteBytes"]}] and FirehoseArn == the stack's DeliveryStreamArn output; GetMetricStream(<include>) carries IncludeFilters == [{Namespace:"AWS/EC2"},{Namespace:"AWS/Lambda"}] and NO ExcludeFilters; both report State "running"; ListMetricStreams enumerates both names; StopMetricStreams leaves both State "stopped"; after DeleteStack, DescribeStackResources answers ValidationError "Stack with id <stack> does not exist" and GetMetricStream(<exclude>) answers ResourceNotFoundException with an empty message.
  Actual (emulator): `Error: Check timed out after 60.0s` — the check is killed at its budget with no phase recorded; the first blocking wait polls DescribeStacks every 10 s for a terminal StackStatus.

## Steps to Reproduce
Cause 1 (cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action):
1. Boot the emulator from this checkout.
2. SNS CreateTopic; SQS CreateQueue; SetQueueAttributes with a Policy allowing sns.amazonaws.com sqs:SendMessage on the queue ARN under Condition ArnEquals aws:SourceArn = the topic ARN; SNS Subscribe(Protocol=sqs, Endpoint=<queue ARN>).
3. PutMetricAlarm(AlarmName=<alarm>, Namespace=<ns>, MetricName=Errors, Statistic=Average, Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator=GreaterThanThreshold, AlarmActions=[<topic ARN>], TreatMissingData=missing).
4. SetAlarmState(AlarmName=<alarm>, StateValue=ALARM, StateReason=<reason A>) and ReceiveMessage on the queue — exactly one notification must arrive, with AlarmName=<alarm>, NewStateValue=ALARM, NewStateReason=<reason A>. (This positive control is where the replay stalls.)
5. SetAlarmState(... OK ...), then DisableAlarmActions(AlarmNames=[<alarm>]); DescribeAlarms must report ActionsEnabled false.
6. SetAlarmState(... ALARM, StateReason=<reason B>) and drain the queue over a window: nothing must arrive, and GetQueueAttributes(ApproximateNumberOfMessages) must read 0.
7. EnableAlarmActions(AlarmNames=[<alarm>]); DescribeAlarms must report ActionsEnabled true; SetAlarmState(... OK ...) then SetAlarmState(... ALARM, StateReason=<reason C>) — exactly one notification must arrive and its NewStateReason must be <reason C> (the withheld one must NOT appear).

Cause 2 (cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle):
1. Boot the emulator from this checkout.
2. CreateStack with the check's template: an S3 bucket + bucket policy, a Firehose role, an AWS::KinesisFirehose::DeliveryStream to that bucket, two IAM roles, and two AWS::CloudWatch::MetricStream resources — one with IncludeFilters [{AWS/EC2},{AWS/Lambda}] and p95 StatisticsConfigurations, one with ExcludeFilters [{AWS/EC2, [CPUUtilization,NetworkIn,NetworkOut,DiskReadBytes,DiskWriteBytes]}] and p99 StatisticsConfigurations.
3. Poll DescribeStacks until a terminal StackStatus — CREATE_COMPLETE is expected. (This is where the replay stalls.)
4. GetMetricStream on each stream and assert the filters, FirehoseArn and State "running" as listed in Evidence.
5. Walk ListMetricStreams (following NextToken) and GetMetricStream to derive the one stream carrying ExcludeFilters.
6. StopMetricStreams(Names=[<exclude>,<include>]) and assert both read State "stopped".
7. DeleteStack, then assert DescribeStackResources answers ValidationError "Stack with id <stack> does not exist" and GetMetricStream(<exclude>) answers ResourceNotFoundException with an empty message.
