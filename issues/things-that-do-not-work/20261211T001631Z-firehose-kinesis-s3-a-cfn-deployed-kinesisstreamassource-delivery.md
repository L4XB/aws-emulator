Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|time.sleep(10)
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: ec46c51549946cb1d2de50700d28a5021e2eed8a

# firehose__kinesis__s3: a CFN-deployed KinesisStreamAsSource delivery stream whose role lacks kinesis:GetRecords never reaches the recorded state — the permission-denied delivery path does not complete

> _Note: this issue was identified against the code base at commit `ec46c51549946cb1d2de50700d28a5021e2eed8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
One net-new root cause.

Cause 1 of 1: the Firehose Kinesis-source read path does not honour the source role's permissions, and the pipeline the recording exercises never reaches its settled state, so the check runs out its whole budget instead of producing an answer. Failing check: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative (verdict mismatch, 'Check timed out after 60.0s' — the check never returned a result at all, as opposed to returning a wrong one).

AWS: a delivery stream created with DeliveryStreamType KinesisStreamAsSource reads the source stream through the role named in KinesisStreamSourceConfiguration.RoleARN (Smithy: com.amazonaws.firehose#KinesisStreamSourceConfiguration, members KinesisStreamARN and RoleARN both @required, RoleARN pattern ^arn:.*:iam::\d{12}:role/...). The role's permissions are enforced on every read: a role granted kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator and ListShards but NOT kinesis:GetRecords cannot pull records, so nothing is written to the S3 destination under that stream's Prefix, while a sibling stream reading the SAME Kinesis stream with a role that also holds kinesis:GetRecords delivers normally. The failed read is reported to the stream's CloudWatch log stream (Smithy: com.amazonaws.firehose#CloudWatchLoggingOptions — Enabled/LogGroupName/LogStreamName) as a delivery-error record whose JSON carries "errorCode":"Kinesis.AccessDenied" (recorded behavior only for the record's exact envelope; the errorCode value is the requirement, the deliveryStreamARN/timestamp/message detail in it are per-run values). Granting the same role kinesis:GetRecords in place — same role name, same delivery stream, nothing recreated — restores delivery, and records put after the grant land under that stream's prefix.

Emulator: the check never completes. Replay shows no settled outcome within the budget: the sequence CFN stack reaches CREATE_COMPLETE -> a record delivered under the permitted sibling's prefix -> a CloudWatch delivery-error record with errorCode Kinesis.AccessDenied for the under-permissioned stream -> no object under the under-permissioned stream's prefix -> delivery restored after put_role_policy, does not materialise. The emulator produces no reachable state for the permission-denied branch: either the KinesisStreamAsSource pipeline does not pull/deliver at all, or it ignores the source RoleARN's policy entirely and emits no Kinesis.AccessDenied delivery-error record, so neither the negative assertion nor the restore beat can ever be satisfied. (Hypothesis — the replay reports only the budget exhaustion, not which call stalled: the delivery-error logging path and the source-role authorization check are both absent, so the error-code poll and/or the stack settle never terminate.)

Why: a client that uses Firehose's documented least-privilege contract gets no signal at all. Code that provisions a Kinesis-source delivery stream and diagnoses a mis-scoped source role by reading the stream's CloudWatch delivery-error log sees no Kinesis.AccessDenied record, so a real permission gap looks like a silent stall; conversely a tool asserting that an under-permissioned role delivers NOTHING cannot distinguish 'denied' from 'the emulator never delivers', and a remediation flow that grants kinesis:GetRecords and waits for delivery to resume hangs forever. Permission-regression tests built on this contract cannot run.

Fix: the Firehose Kinesis-source ingestion component — the delivery stream's source reader must authorize its GetRecords/GetShardIterator calls against the role in KinesisStreamSourceConfiguration.RoleARN and its attached policies (re-evaluated when the policy changes, not cached at create time), and the delivery-error reporting component must write the failure to the stream's configured CloudWatchLoggingOptions log group/stream as a delivery-error record carrying errorCode Kinesis.AccessDenied. The S3 destination writer must keep the denied stream's prefix empty while the permitted sibling's prefix receives the same source records.

Traces: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative. Related-looking but NOT covering this cause: 20261205T040643Z-firehose-lambda-s3-a-delivery-stream-with-a.md and 20261130T195843Z-cloudformation-firehose-lambda-s3-a-cloudformation-deployed-firehose.md both concern Lambda ProcessingConfiguration delivery, not source-role authorization or the Kinesis.AccessDenied delivery-error log.

## Evidence
Suite report, ### firehose__kinesis__s3:

  #### [mismatch] firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
  Error: Check timed out after 60.0s

Expected (AWS, as the check encodes it):
  1. CFN stack with SourceStream (AWS::Kinesis::Stream), DestBucket, LogGroup + two LogStreams, GoodRole (kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator, ListShards, GetRecords) and BadRole (same minus kinesis:GetRecords), and two AWS::KinesisFirehose::DeliveryStream resources of type KinesisStreamAsSource over the same stream, prefixes good/ and bad/, reaches CREATE_COMPLETE.
  2. After PutRecord of two records, the good/ prefix contains the record (positive control: the same source stream IS readable).
  3. The BadDeliveryStream's CloudWatch log stream contains a delivery-error record whose message matches "errorCode":"Kinesis.AccessDenied" — fixed text is the errorCode key and the value Kinesis.AccessDenied; the surrounding deliveryStreamARN, timestamp and request id are per-run values.
  4. No object under bad/ contains the record, sustained across the absence window.
  5. After iam:PutRolePolicy grants BadRole kinesis:GetRecords on the same stream ARN (role and delivery stream untouched), a newly put record IS delivered under bad/.

Actual (emulator): none of 2-5 is observed; the check exhausts its 60s budget without the pipeline settling, i.e. the emulator returns no outcome for the permission-denied read path. No Kinesis.AccessDenied delivery-error record is produced for the under-permissioned stream.

## Steps to Reproduce
1. Deploy a CloudFormation stack containing: AWS::Kinesis::Stream (ShardCount 1), AWS::S3::Bucket, AWS::Logs::LogGroup with two AWS::Logs::LogStream children, two AWS::IAM::Role trusting firehose.amazonaws.com — GoodRole with [kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator, ListShards, GetRecords] on the stream ARN, BadRole with the same list MINUS kinesis:GetRecords — plus the S3 and logs:PutLogEvents grants, and two AWS::KinesisFirehose::DeliveryStream resources with DeliveryStreamType KinesisStreamAsSource over that stream, BufferingHints {IntervalInSeconds 0, SizeInMBs 1}, prefixes good/ and bad/, each with CloudWatchLoggingOptions enabled on its own log stream.
2. kinesis:PutRecord two JSON records onto the source stream.
3. Poll s3:ListObjectsV2/GetObject under good/ — expect the record to arrive (positive control).
4. Poll logs:GetLogEvents on the bad stream's log stream — expect an event whose message contains "errorCode":"Kinesis.AccessDenied".
5. Poll s3:ListObjectsV2/GetObject under bad/ — expect it to stay empty.
6. iam:PutRolePolicy on BadRole adding kinesis:GetRecords on the same stream ARN, PutRecord a new record, and poll under bad/ — expect delivery to resume.
Against the emulator the sequence never settles: step 4 never yields a Kinesis.AccessDenied record and the check is killed at its 60s budget.
