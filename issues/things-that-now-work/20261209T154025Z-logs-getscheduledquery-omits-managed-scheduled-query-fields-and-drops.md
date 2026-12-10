Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-log-alarm-put-replace-delete
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-log-alarm-put-replace-delete
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: logs|GetScheduledQuery|2xx->2xx|$.aggregationExpression
Issue-Key: logs|GetScheduledQuery|2xx->2xx|$.creationTime
Issue-Key: logs|GetScheduledQuery|2xx->2xx|$.endTimeOffset
Issue-Key: logs|GetScheduledQuery|2xx->2xx|$.name
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# GetScheduledQuery omits managed scheduled-query fields and drops the aws/cloudwatch name prefix

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetScheduledQuery

## Description
1 cause.

Cause 1 of 1 - reading back the managed CloudWatch Logs scheduled query that a CloudWatch log alarm creates returns an incomplete record under the wrong name.
AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328): GetScheduledQueryResponse models name (ScheduledQueryName @length 1..300), creationTime (Timestamp, long, @range min 0) and endTimeOffset (EndTimeOffset, long) among its members; aggregationExpression is NOT in this model snapshot, so that member is recorded behavior only. The recording shows AWS serving, for the query backing a log alarm: name = 'aws/cloudwatch/<alarmName>' (fixed prefix 'aws/cloudwatch/' plus the alarm's name, which is the variable part), aggregationExpression equal to the alarm's aggregation expression as supplied on PutLogAlarm (here the default 'count(*)'), endTimeOffset = 0, and creationTime populated with the query's creation instant.
Emulator: HTTP 200 but name = '<alarmName>' with no 'aws/cloudwatch/' prefix, and aggregationExpression, creationTime and endTimeOffset all absent from the body.
Why: the name prefix is how AWS marks a scheduled query as CloudWatch-managed and is the identifier the alarm's ScheduledQueryConfiguration.QueryARN points at, so a caller that resolves the alarm's QueryARN to a query, or that lists scheduled queries and filters the managed ones out by the 'aws/cloudwatch/' prefix, mis-identifies them: a managed query looks like a user-created one and can be edited or deleted out from under the alarm. The three missing members mean a client cannot read back the aggregation the alarm evaluates, cannot tell when the query was created, and dereferences a null where endTimeOffset (a long, legitimately 0) is expected.
Fix: the GetScheduledQuery handler and the scheduled-query state written by CloudWatch's PutLogAlarm - store and serve the managed name with its 'aws/cloudwatch/' prefix and populate aggregationExpression, creationTime and endTimeOffset.
Traces: cloudwatch-log-alarm-put-replace-delete#task#6

Related (not covered by this issue): the CloudWatch-side consequence - DescribeAlarms' LogAlarms[].ScheduledQueryConfiguration.QueryARN naming the bare alarm name - is filed separately under the monitoring service.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 90.5%).

cloudwatch-log-alarm-put-replace-delete#task#6, service=logs, operation=GetScheduledQuery, status 200 -> 200, divergence_key 'service=logs|GetScheduledQuery|status=200->200|keys=$.aggregationExpression,$.creationTime,$.endTimeOffset,$.name':
  $.aggregationExpression: missing (expected 'count(*)', got None)
  $.creationTime: missing (expected a timestamp value, got None)
  $.endTimeOffset: missing (expected 0, got None)
  $.name: value_mismatch (expected 'aws/cloudwatch/sim2real-probe-cloudwatch-logalarm-1952f4e8', got 'sim2real-probe-cloudwatch-logalarm-1952f4e8')

Model citation: smithy_query query=operation operation=GetScheduledQuery model_path=services/service-com-amazonaws-cloudwatchlogs-logs-20140328/smithy-model/com-amazonaws-cloudwatchlogs-logs-20140328.json - output members include name (ScheduledQueryName @length 1..300), creationTime (long Timestamp @range min 0), endTimeOffset (long); aggregationExpression is absent from the snapshot and is grounded in the recording only.

## Steps to Reproduce
1. Clone and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 corpus.
3. Call CloudWatch PutLogAlarm to create a log alarm with an aggregation expression (e.g. 'count(*)').
4. Call CloudWatch Logs GetScheduledQuery for the managed query that alarm created.
5. Expect name = 'aws/cloudwatch/<alarmName>' and the members aggregationExpression, creationTime and endTimeOffset all present (endTimeOffset = 0); the emulator returns the bare alarm name and omits all three.
