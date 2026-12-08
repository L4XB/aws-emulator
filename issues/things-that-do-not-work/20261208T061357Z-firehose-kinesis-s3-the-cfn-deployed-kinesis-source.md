Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|time.sleep(10)
Issue-Commit: 3bdc3bf3c81754c127ff8f2c74d1431fbd1ee7b5

# firehose__kinesis__s3: the CFN-deployed Kinesis-source permission-denial contract reaches no verdict — a role missing kinesis:GetRecords is never refused and no Kinesis.AccessDenied delivery-error event is logged

> _Note: this issue was identified against the code base at commit `3bdc3bf3c81754c127ff8f2c74d1431fbd1ee7b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: a CloudFormation-deployed Firehose stream whose source role lacks only kinesis:GetRecords is not distinguished from a fully-permissioned sibling, and Firehose emits no delivery-error event naming the denied Kinesis read. The check never reaches a verdict — it is killed by the suite's per-check budget while still waiting on one of the two beats below. Failing check id: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.

AWS: A delivery stream created with DeliveryStreamType=KinesisStreamAsSource carries a KinesisStreamSourceConfiguration whose two members are both @required — KinesisStreamARN (@length 1..512, pattern ^arn:.*:kinesis:[a-zA-Z0-9\-]+:\d{12}:stream/[a-zA-Z0-9_.-]+$) and RoleARN (@length 1..512, pattern ^arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$), documented as "The ARN of the role that provides access to the source Kinesis data stream" (Smithy: com.amazonaws.firehose#KinesisStreamSourceConfiguration). Firehose reads the source stream by assuming that role, so a role that may DescribeStream / DescribeStreamSummary / GetShardIterator / ListShards but NOT GetRecords cannot pull records: nothing is ever delivered to the S3 destination under that stream's Prefix. AWS reports the cause through the stream's own CloudWatch logging — CloudWatchLoggingOptions (Enabled, LogGroupName, LogStreamName; Smithy: com.amazonaws.firehose#CloudWatchLoggingOptions) — writing a delivery-error event into the configured log group/log stream whose JSON body carries "errorCode":"Kinesis.AccessDenied". The fixed text of that event is the errorCode token Kinesis.AccessDenied; the variable parts are the log group and log stream names from the request's CloudWatchLoggingOptions and the source stream ARN from the request. Granting the same role kinesis:GetRecords in place (same role name, same delivery stream, nothing recreated) must restore delivery of subsequently-put records under the same Prefix. The error-code vocabulary is AWS-documented delivery-error behavior, not modelled: recorded behavior only for the event body.

Emulator: the check is killed by the 60.0s per-check budget with no assertion reached, so the emulator answered neither of the two beats the contract turns on within the budget: (a) the delivery-error log event for the under-permissioned stream, polled from GetLogEvents on the CFN-created log group/BadLogStream and scanned for "errorCode", and (b) the absence of the bad-role marker under the bad/ prefix followed by its restoration after put_role_policy grants kinesis:GetRecords. Twenty-three of the twenty-four checks in this group pass, so the stack deploys and the plain Kinesis-source delivery path works; what is missing is the permission-sensitive branch of it. Hypothesis: the Kinesis-source reader does not assume or evaluate the configured RoleARN at all, so the under-permissioned stream behaves exactly like its fully-permissioned sibling and no delivery-error event is ever produced — neither the model nor the recording states which of the two beats blocked first.

Why: a client uses exactly this signal to detect a mis-scoped Firehose source role. Against the emulator the negative case is indistinguishable from the healthy one: either records flow that AWS would withhold (an over-permissive pipeline that passes CI and silently drops data in production, or worse delivers data the role was not granted), or they are withheld with no diagnosable reason, because the CloudWatch log stream the client is told to read stays empty of any errorCode. Operational runbooks and alarms keyed on Kinesis.AccessDenied never fire.

Fix: the Firehose Kinesis-source ingestion path — the delivery stream's source reader must resolve KinesisStreamSourceConfiguration.RoleARN and evaluate the assumed role's policy for kinesis:GetRecords on the source stream ARN before pulling, suppress delivery when it is denied, and the stream's CloudWatch delivery-error emitter must write an event carrying "errorCode":"Kinesis.AccessDenied" into the group/stream named by CloudWatchLoggingOptions; re-evaluation must be live so an in-place IAM policy grant restores delivery without recreating the stream.

Traces: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative (mismatch: "Check timed out after 60.0s").

## Evidence
Expected (AWS): after two records are put to the shared Kinesis stream, the fully-permissioned sibling delivers its marker under good/; the stream whose role holds only kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator and ListShards delivers nothing under bad/, and GetLogEvents on the CFN-created log group / BadLogStream returns an event whose body matches "errorCode":"Kinesis.AccessDenied"; after IAM PutRolePolicy adds kinesis:GetRecords to that same role, a newly-put record is delivered under bad/.

Actual (emulator): the check reaches no assertion at all — the suite reports [mismatch] with detail 'Error: Check timed out after 60.0s'. The check's own beats are a 240s poll for the good/ marker, a 180s poll scanning the bad log stream for an "errorCode" field, a 150s absence window on bad/, and a 240s poll for the restored marker; none produced a result inside the budget, so no "errorCode" was observed in the configured log stream and the denial branch was never demonstrated. Twenty-three sibling checks in firehose__kinesis__s3 pass, so stack deployment and ordinary Kinesis-source delivery are not the blocker.

## Steps to Reproduce
1. CreateStack with a template containing: AWS::Kinesis::Stream (ShardCount 1), AWS::S3::Bucket, AWS::Logs::LogGroup plus two AWS::Logs::LogStream, and two AWS::IAM::Role trusting firehose.amazonaws.com — GoodRole with kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator, ListShards AND GetRecords on the stream ARN; BadRole with the same list MINUS kinesis:GetRecords. Both roles get the full S3 action set on the bucket and logs:PutLogEvents.
2. Add two AWS::KinesisFirehose::DeliveryStream resources, both DeliveryStreamType=KinesisStreamAsSource on the same stream, one using GoodRole with Prefix good/ and the GoodLogStream, one using BadRole with Prefix bad/ and the BadLogStream; both with BufferingHints {IntervalInSeconds 0, SizeInMBs 1} and CloudWatchLoggingOptions enabled. Wait for CREATE_COMPLETE.
3. kinesis:PutRecord two records with distinct markers to the source stream.
4. Poll S3 under good/ for the first marker — it should appear (positive control).
5. Poll logs:GetLogEvents on the log group / BadLogStream and scan each event body for "errorCode": AWS yields "Kinesis.AccessDenied". The emulator yields no event carrying an errorCode.
6. Poll S3 under bad/ for the second marker across an absence window — AWS never delivers it.
7. iam:PutRolePolicy on the BadRole name, same policy name, now including kinesis:GetRecords; PutRecord a third marker and poll S3 under bad/ — AWS delivers it.
