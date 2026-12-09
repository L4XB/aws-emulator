Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__logs.log-alarm-overwrite-and-delete-drive-its-managed-scheduled-query cloudwatch__logs.delete-alarms-naming-two-log-alarms-rejected-and-both-queries-survive
Issue-Key: cloudwatch__logs.log-alarm-overwrite-and-delete-drive-its-managed-scheduled-query|run#17|AssertionError|assert re.fullmatch(
Issue-Key: cloudwatch__logs.delete-alarms-naming-two-log-alarms-rejected-and-both-queries-survive|_query_arn#11|AssertionError|assert re.fullmatch(r"arn:aws[a-z-]*:logs:[a-z0-9-]+:\d{12}:scheduled-query:[0-9a-f-]{36}", arn), (
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# cloudwatch__logs: a log alarm's managed scheduled-query ARN carries the alarm name as its resource id instead of a scheduled-query UUID

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLogAlarm

## Description
One net-new root cause, hit by both failing checks.

Cause 1 of 1: the QueryARN a log alarm reports for the CloudWatch Logs scheduled query it owns is minted from the alarm's NAME, not from a scheduled-query identifier.
AWS:      Recorded behavior (the ARN's resource id is not expressed in the Smithy API model; cloudwatch's ScheduledQueryConfiguration.QueryARN is an unconstrained string). PutLogAlarm creates an AWS-managed CloudWatch Logs scheduled query on the alarm's behalf, and DescribeAlarms(AlarmTypes=['LogAlarm']) reports it as ScheduledQueryConfiguration.QueryARN of the form `arn:<partition>:logs:<region>:<account-id>:scheduled-query:<uuid>` — fixed text `arn:`, `:logs:`, `:scheduled-query:`, with partition, region and the 12-digit account id taken from the caller's identity and the last segment a 36-character UUID the Logs service mints for the query (two log alarms over the same log group get two different ones). The query itself is a separate Logs resource: GetScheduledQuery(identifier=<that ARN>) answers with scheduledQueryArn equal to the ARN, scheduleType `AWS_MANAGED` and name `aws/cloudwatch/<alarm name>`.
Emulator: the resource segment is the alarm name — e.g. `arn:aws:logs:us-west-2:000000000000:scheduled-query:sim2real-xsvc-logalarm-663333bcbe66` and `...:scheduled-query:sim2real-xsvc-lad-alarm-8e4e51c3c72e` (the alarm names are per-run; the divergence is that the id is the alarm's name rather than a 36-character UUID). The region/account segments are correct; only the resource id's identity is wrong.
Why:      the scheduled query's ARN is the identity a client passes to CloudWatch Logs (GetScheduledQuery, UpdateScheduledQuery, StopQuery, and IAM Resource statements). Deriving it from the alarm name makes the query's identity a function of a user-chosen, mutable, non-opaque string: an IAM policy written against `scheduled-query:*` patterns matches differently, an alarm name containing characters legal in an alarm but not in that ARN segment yields an unparseable ARN, and nothing distinguishes the query resource from the alarm. Both checks stop at this ARN, so everything downstream of it — that re-putting the alarm rewrites the SAME query in place, that the refused two-log-alarm DeleteAlarms batch leaves both queries untouched, and that deleting an alarm deletes its query (GetScheduledQuery then answering ResourceNotFoundException `Scheduled query with identifier <arn> not found`) — is left completely unverified.
Fix:      the PutLogAlarm handler's managed-scheduled-query provisioning in the CloudWatch crate: it must allocate a distinct UUID identifier for the Logs scheduled query it creates (and keep it stable across an overwrite of the same alarm), and DescribeAlarms must report that ARN rather than composing one from the alarm name.
Traces:   cloudwatch__logs.log-alarm-overwrite-and-delete-drive-its-managed-scheduled-query, cloudwatch__logs.delete-alarms-naming-two-log-alarms-rejected-and-both-queries-survive.

## Evidence
cloudwatch__logs.log-alarm-overwrite-and-delete-drive-its-managed-scheduled-query [mismatch]
expected: ScheduledQueryConfiguration.QueryARN matching arn:aws[a-z-]*:logs:<region>:<account>:scheduled-query:[0-9a-f-]{36}
actual:   AssertionError: QueryARN is not a scheduled-query ARN in this account and Region: 'arn:aws:logs:us-west-2:000000000000:scheduled-query:sim2real-xsvc-logalarm-663333bcbe66'

cloudwatch__logs.delete-alarms-naming-two-log-alarms-rejected-and-both-queries-survive [mismatch]
expected: the same scheduled-query ARN shape, one distinct UUID per log alarm
actual:   AssertionError: the log alarm's QueryARN has an unexpected shape: 'arn:aws:logs:us-west-2:000000000000:scheduled-query:sim2real-xsvc-lad-alarm-8e4e51c3c72e'

In both cases the account id, Region and the arn:...:logs:...:scheduled-query: prefix are correct and the alarm reads back under DescribeAlarms(AlarmTypes=['LogAlarm']); only the final resource segment is the alarm name where AWS puts a 36-character UUID. (Alarm names and the account/Region shown are per-run values — the requirement is the ARN's shape.)

## Steps to Reproduce
1. CreateLogGroup, and create an IAM role trusted by logs.amazonaws.com with logs:StartQuery/StopQuery/GetQueryResults on that group.
2. PutLogAlarm(AlarmName=<name>, ScheduledQueryConfiguration={QueryString, LogGroupIdentifiers:[<group>], ScheduledQueryRoleARN:<role>, AggregationExpression:'count(*)', ScheduleConfiguration:{...}}, QueryResultsToEvaluate=1, QueryResultsToAlarm=1, Threshold, ComparisonOperator).
3. DescribeAlarms(AlarmNames=[<name>], AlarmTypes=['LogAlarm']) and read LogAlarms[0].ScheduledQueryConfiguration.QueryARN: its last segment is the alarm name, not a 36-character UUID.
4. Repeat PutLogAlarm for a second alarm over the same group and confirm the two ARNs differ only by the alarm name rather than by independent query ids; then pass the ARN to logs GetScheduledQuery and check scheduledQueryArn, scheduleType ('AWS_MANAGED') and name ('aws/cloudwatch/<alarm name>').
