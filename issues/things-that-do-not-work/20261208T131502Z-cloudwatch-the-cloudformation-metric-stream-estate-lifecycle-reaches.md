Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle|_drain#6|Timeout|time.sleep(2)
Issue-Commit: 4102c95dee59db8f4520e7e96d294fa84f1ccdd7

# cloudwatch: the CloudFormation metric-stream estate lifecycle reaches no verdict — the exclude/include MetricStream walk is never observable within the check budget

> _Note: this issue was identified against the code base at commit `4102c95dee59db8f4520e7e96d294fa84f1ccdd7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStream

## Description
Cause 1 of 1: the metric-stream lifecycle scenario produces no observable step and is cut off at the suite's 60 s budget, so none of the CloudWatch metric-stream contract it grades is exercised.
AWS: Smithy — cloudwatch PutMetricStream/GetMetricStream/ListMetricStreams/StopMetricStreams. Recorded behavior for this scenario: a CloudFormation-deployed AWS::CloudWatch::MetricStream lands its filters exactly as declared, so GetMetricStream on the exclude stream reports ExcludeFilters [{Namespace: 'AWS/EC2', MetricNames: [<the five declared names, in template order>]}] and the FirehoseArn of the stack's delivery stream, GetMetricStream on the include stream reports its two IncludeFilters ([{Namespace: 'AWS/EC2'}, {Namespace: 'AWS/Lambda'}]) and NO ExcludeFilters member at all, and both read State 'running'; ListMetricStreams enumerates both Entries and terminates its pagination (a NextToken is returned only while more entries remain); StopMetricStreams moves both to State 'stopped'; and after the stack is deleted GetMetricStream answers ResourceNotFoundException with an EMPTY message while CloudFormation DescribeStackResources answers ValidationError 'Stack with id <stack name> does not exist' (fixed text plus the stack name from the request).
Emulator: no part of that is graded — the check runs to the 60 s budget and is killed ('Check timed out after 60.0s'), so no filter representation, no State value, no pagination termination and no not-found code/message was ever observed. Hypothesis: the scenario stalls before its first assertion, either because the stack (S3 bucket + bucket policy + two IAM roles + Firehose delivery stream + two metric streams) never reaches CREATE_COMPLETE, or because the ListMetricStreams walk never terminates (the solve step loops while a NextToken keeps being returned); the replay output carries no response to attribute it further.
Why: a client cannot deploy or inspect a metric-stream estate — the filters it declared are unverifiable, a ListMetricStreams pagination that does not terminate hangs any paginator, and the lifecycle (running -> stopped -> deleted, with the documented not-found refusal) cannot be driven at all.
Fix: the CloudWatch metric-stream handlers (PutMetricStream/GetMetricStream/ListMetricStreams/StopMetricStreams) and their state, plus the CloudFormation AWS::CloudWatch::MetricStream resource handler that provisions them — make the stack reach a terminal status and the stream reads answer inside a client's poll window, and make ListMetricStreams return NextToken only while entries remain.
Traces: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle.

## Evidence
Expected: after the stack reaches CREATE_COMPLETE, GetMetricStream(<exclude stream>) returns ExcludeFilters [{Namespace: 'AWS/EC2', MetricNames: ['CPUUtilization','NetworkIn','NetworkOut','DiskReadBytes','DiskWriteBytes']}] (the names as declared, in template order) and FirehoseArn = the stack's delivery-stream ARN; GetMetricStream(<include stream>) carries IncludeFilters [{Namespace:'AWS/EC2'},{Namespace:'AWS/Lambda'}] and no ExcludeFilters; both State 'running'; the ListMetricStreams walk terminates and visits both streams; StopMetricStreams leaves both 'stopped'; after destroy GetMetricStream answers ResourceNotFoundException with message '' and DescribeStackResources answers ValidationError 'Stack with id <stack> does not exist'.
Actual: 'Check timed out after 60.0s' — no response from any of those operations was graded; the check records no phase verdict.

## Steps to Reproduce
1. Replay the behavioral suite and re-run the check in trace_ids.
2. CreateStack the scenario's template (S3 bucket + bucket policy, a Firehose delivery stream and its role, two IAM roles, and two AWS::CloudWatch::MetricStream resources — one with ExcludeFilters on AWS/EC2 naming five metrics, one with two IncludeFilters) and poll DescribeStacks to a terminal status.
3. Call cloudwatch GetMetricStream on each stream and compare the filters, FirehoseArn and State with the declared template; then walk ListMetricStreams following NextToken and confirm the pagination terminates.
4. StopMetricStreams on both names, re-read State, then DeleteStack and confirm GetMetricStream answers ResourceNotFoundException with an empty message and DescribeStackResources answers ValidationError 'Stack with id <stack> does not exist'.
