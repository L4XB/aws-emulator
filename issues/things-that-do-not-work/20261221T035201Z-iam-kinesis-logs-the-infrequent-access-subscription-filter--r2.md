Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter
Issue-Key: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter|run#33|Timeout|time.sleep(3.0)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: eaf2f411f439282e6200e1342fda603688a5529d

# iam__kinesis__logs: the INFREQUENT_ACCESS subscription-filter refusal scenario never settles — the check is killed at its 60 s budget before PutSubscriptionFilter is ever asked about the log class

> _Note: this issue was identified against the code base at commit `eaf2f411f439282e6200e1342fda603688a5529d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: the STANDARD control leg of the log-class subscription-filter scenario never completes, so the whole check is killed at its 60 s budget and the INFREQUENT_ACCESS refusal is never exercised.

AWS: Smithy (CloudWatch Logs) — PutSubscriptionFilter takes logGroupName, filterName, filterPattern, destinationArn and roleArn, and is modeled with InvalidParameterException / ResourceNotFoundException / LimitExceededException / OperationAbortedException / ServiceUnavailableException. Recorded behavior: a subscription filter accepted on a STANDARD log group delivers each PutLogEvents event to the named Kinesis stream as a gzipped DATA_MESSAGE whose `logGroup` is the source group and whose `logEvents[].message` is the written message, observable through GetShardIterator(TRIM_HORIZON)/GetRecords within seconds; and the same PutSubscriptionFilter against a log group created with logGroupClass=INFREQUENT_ACCESS is refused with ValidationException and the message "This operation is only supported on the Standard log class." — that sentence is fixed text, with no request- or state-derived variable part — leaving nothing delivered for that group.

Emulator: the check is terminated with "Check timed out after 60.0s" having produced no verdict. Its only unbounded waits before the INFREQUENT_ACCESS assertion are, in order, DescribeStream until StreamStatus == 'ACTIVE', PutSubscriptionFilter on the STANDARD twin retried until it is accepted, and then GetRecords polled until the STANDARD group's filter delivers the tagged message to the Kinesis stream. Hypothesis: the stall is the last of those — the accepted subscription filter on the STANDARD group never delivers its events to the Kinesis destination, so the poll spins until the budget is spent. Either way the emulator serves this scenario no outcome, and the INFREQUENT_ACCESS log-class refusal itself remains unverified by this run.

Why: a client cannot use the emulator to exercise CloudWatch Logs -> Kinesis subscription delivery at all, and the log-class guard (ValidationException on a non-Standard class) is never reached, so a caller that would be refused by AWS gets no answer here and a caller relying on delivery sees its consumer block forever.

Fix: the PutSubscriptionFilter delivery path to a Kinesis destination (the component that fans accepted log events out to the subscription's destinationArn), then the log-class precondition in PutSubscriptionFilter's validation.

Related but distinct open issues, none of which carries this replay key: 20261219T144349Z-cloudwatch-ecr-ecs-logs-putsubscriptionfilter-s-delivery-test.md and 20261215T203040Z-kinesis-lambda-logs-putsubscriptionfilter-s-delivery-test-refusal.md concern the wording of the delivery-test refusal for a role without kinesis:PutRecord, not whether an accepted filter delivers; 20261217T031006Z-kinesis-logs-putsubscriptionfilter-accepts-a-destinationarn-naming-a.md concerns a destinationArn that does not exist; 20261127T103003Z-iam-kinesis-kms-logs-putsubscriptionfilter-to-a-cmk.md concerns a CMK grant.

Traces: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter.

## Evidence
Expected: (a) the STANDARD log group's subscription filter delivers the tagged message to Kinesis — GetRecords returns a gzipped DATA_MESSAGE with logGroup == the STANDARD group and logEvents[].message == the tag — within seconds; (b) PutSubscriptionFilter on the INFREQUENT_ACCESS twin is refused with Error.Code 'ValidationException' and Error.Message exactly "This operation is only supported on the Standard log class."; (c) nothing for that group ever appears on the stream.

Actual: "Error: Check timed out after 60.0s" — the check produced no assertion result at all. No verdict was reached for (a), (b) or (c).

## Steps to Reproduce
1. CreateStream(ShardCount=1) and wait for DescribeStream StreamStatus == 'ACTIVE'; note StreamARN and the single ShardId.
2. CreateRole trusting logs.amazonaws.com and PutRolePolicy granting kinesis:PutRecord on that stream ARN.
3. CreateLogGroup a STANDARD group; PutSubscriptionFilter(logGroupName=<standard>, filterName='f', filterPattern='', destinationArn=<stream arn>, roleArn=<role arn>).
4. CreateLogStream + PutLogEvents one tagged message into the STANDARD group, then GetShardIterator(TRIM_HORIZON)/GetRecords and look for a gzipped DATA_MESSAGE whose logGroup is the STANDARD group and whose logEvents[].message is the tag — this never arrives.
5. CreateLogGroup with logGroupClass='INFREQUENT_ACCESS' and issue the identical PutSubscriptionFilter — expect ValidationException "This operation is only supported on the Standard log class."; the run is killed at 60 s before reaching this call.
