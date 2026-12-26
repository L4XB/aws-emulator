Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow
Issue-Key: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow|never_reached#21|AssertionError|raise AssertionError(f"{what}; not reached after {waited_s:.0f}s of polling")
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 51845c6b37e41634e036837b5520a19a726506a9

# apigateway__cloudwatch__dynamodb__lambda__logs: a CloudWatch alarm on a Logs metric-filter metric never leaves INSUFFICIENT_DATA even though GetMetricStatistics already reports the matching datapoint

> _Note: this issue was identified against the code base at commit `51845c6b37e41634e036837b5520a19a726506a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: a metric alarm declared by the stack never evaluates against the metric its Logs metric filter publishes, so it is stuck in INSUFFICIENT_DATA forever.
AWS: a CloudWatch metric alarm evaluates its metric once per Period and transitions out of INSUFFICIENT_DATA as soon as EvaluationPeriods worth of datapoints breach (or do not breach) the threshold; once the metric filter has published a datapoint that GetMetricStatistics returns, DescribeAlarms reports StateValue ALARM (or OK) and DescribeAlarmHistory records a StateUpdate item for the transition. Recorded behavior confirms the ordering: the check's "metrics" leg succeeded first — GetMetricStatistics(Namespace, MetricName, Period=60, Statistics=[Sum]) returned Sum >= 1 — and only then did the "alarm" leg poll DescribeAlarms.
Emulator: DescribeAlarms keeps answering StateValue 'INSUFFICIENT_DATA' for the whole 480 s the check polls, for an alarm the emulator does report as existing, while the very metric it is defined on already has a non-zero Sum. No StateUpdate is ever produced.
Why: every client that waits on an alarm — a deployment gate, an autoscaling or ops workflow, a test that drives a log line and asserts the alarm fires, anything subscribed to AlarmActions — hangs or concludes "not breaching" when AWS would have fired. The whole log-line -> metric-filter -> metric -> alarm chain silently terminates at the last hop, and the stack's AlarmName output becomes unusable.
Fix: the CloudWatch alarm evaluation component — the periodic evaluator that reads an alarm's metric (including metrics sourced from a Logs MetricFilter, not just directly published ones), computes the state and writes the StateValue plus the StateUpdate history item.
Note: the open issue 20261224T221200Z-cloudwatch-iam-lambda-logs-opensearch-s3-cloudwatch-an-alarm-on-a-logs-metricfilter-sourced.md describes the same behavior under a different service heading and does not carry this check's replay key, and the suite did not mark this check as owned; it is filed here so this check is re-replayed when that evaluator is fixed.
Traces: apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow (leg "alarm"; legs "expand", "wiring", "logs" and "metrics" all succeeded first).

## Evidence
apigateway__cloudwatch__dynamodb__lambda__logs.sam-serverless-api-transform-workflow, _assert_alarm_leaves_insufficient_data (line 659):
  AssertionError: alarm sim2real-xsvc-stk-<id>-WrittenOrdersAlarm-<id> stayed in 'INSUFFICIENT_DATA' although the metric filter reported a match; not reached after 480s of polling

Expected (AWS): after the metric filter's datapoint is visible to GetMetricStatistics, DescribeAlarms(AlarmNames=[alarm]) reports MetricAlarms[0].StateValue == 'ALARM' and DescribeAlarmHistory(HistoryItemType='StateUpdate') returns at least one item recording INSUFFICIENT_DATA -> ALARM.
Actual (emulator): DescribeAlarms reports StateValue 'INSUFFICIENT_DATA' on every poll for 480 s; the preceding leg had already confirmed Sum >= 1 for the filter's metric via GetMetricStatistics(Period=60, Statistics=['Sum']).

## Steps to Reproduce
1. Deploy the SAM template (Transform AWS::Serverless-2016-10-31) with CAPABILITY_AUTO_EXPAND, which synthesizes the REST API, Lambda function, DynamoDB table, log group, a Logs MetricFilter publishing a custom metric, and an AWS::CloudWatch::Alarm on that metric.
2. Invoke the API so the function writes the structured log line the metric filter matches.
3. Poll GetMetricStatistics(Namespace=<custom namespace>, MetricName=<filter metric>, Period=60, Statistics=['Sum']) until Sum >= 1 — this succeeds.
4. Poll DescribeAlarms(AlarmNames=[<stack AlarmName output>]) — StateValue stays 'INSUFFICIENT_DATA' indefinitely instead of transitioning to 'ALARM'; DescribeAlarmHistory(HistoryItemType='StateUpdate') returns no transition.
