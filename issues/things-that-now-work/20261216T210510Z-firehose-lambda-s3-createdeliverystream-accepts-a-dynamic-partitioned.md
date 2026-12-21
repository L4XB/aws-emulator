Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__lambda__s3.lambda-keyed-stream-with-static-prefix-rejected firehose__lambda__s3.source-backup-without-a-backup-bucket-rejected-and-with-one-keeps-the-raw-record-apart
Issue-Key: firehose__lambda__s3.lambda-keyed-stream-with-static-prefix-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: firehose__lambda__s3.source-backup-without-a-backup-bucket-rejected-and-with-one-keeps-the-raw-record-apart|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# firehose__lambda__s3: CreateDeliveryStream accepts a dynamic-partitioned prefix with no key namespace and an S3 backup mode with no backup destination (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Two net-new root causes in CreateDeliveryStream validation; both leave a stream AWS would never have created. Each must be closed before submitting.

Cause 1 of 2: dynamic partitioning enabled with a static Prefix is accepted.
AWS: when DynamicPartitioningConfiguration.Enabled is true the S3 Prefix must contain at least one partition-key namespace expression (!{partitionKeyFromQuery:...} / !{partitionKeyFromLambda:...}); a static prefix is refused InvalidArgumentException (400) with message "S3 Prefix should contain Dynamic Partitioning namespaces when Dynamic Partitioning is enabled" — fixed text, no variable part. The refused name must then not be readable (DescribeDeliveryStream answers ResourceNotFoundException).
Emulator: the create answers HTTP 200 with a DeliveryStreamARN and the stream exists.
Why: every record lands under one static prefix instead of being partitioned, and the client's misconfiguration surfaces only as wrongly-keyed objects much later.
Fix: the CreateDeliveryStream handler's prefix/dynamic-partitioning cross-validation.
Traces: firehose__lambda__s3.lambda-keyed-stream-with-static-prefix-rejected.

Cause 2 of 2: S3 backup enabled with no S3BackupConfiguration is accepted.
AWS: an ExtendedS3 destination that enables source-record backup (S3BackupMode) without an S3BackupConfiguration is refused InvalidArgumentException (400) with message "S3 backup destination configuration is required when enabling S3 backup." — fixed text, no variable part; DescribeDeliveryStream for the refused name then answers ResourceNotFoundException.
Emulator: the create answers HTTP 200 with a DeliveryStreamARN, so a stream whose backup has nowhere to write exists.
Why: the raw source records the client asked to retain are silently never kept, and the describe of the created stream reports a backup mode with no destination.
Fix: the CreateDeliveryStream handler's ExtendedS3 backup validation (S3BackupMode requires S3BackupConfiguration).
Traces: firehose__lambda__s3.source-backup-without-a-backup-bucket-rejected-and-with-one-keeps-the-raw-record-apart.

## Evidence
- lambda-keyed-stream-with-static-prefix-rejected: AssertionError: the call was expected to be refused but returned {'DeliveryStreamARN': 'arn:aws:firehose:...:deliverystream/sim2real-xsvc-fhsp-...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}; expected ('InvalidArgumentException', 'S3 Prefix should contain Dynamic Partitioning namespaces when Dynamic Partitioning is enabled').
- source-backup-without-a-backup-bucket-rejected-and-with-one-keeps-the-raw-record-apart: AssertionError: expected a refusal, the call succeeded: {'DeliveryStreamARN': 'arn:aws:firehose:...:deliverystream/sim2real-xsvc-bkp-...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}; expected ('InvalidArgumentException', 'S3 backup destination configuration is required when enabling S3 backup.').

## Steps to Reproduce
1. Create a bucket, a Lambda transform function and a delivery role.
2. CreateDeliveryStream(DeliveryStreamType='DirectPut', ExtendedS3DestinationConfiguration={..., DynamicPartitioningConfiguration:{Enabled:true}, ProcessingConfiguration with the Lambda processor, Prefix:'<static-prefix>/'}) -> emulator 200; AWS 400 InvalidArgumentException 'S3 Prefix should contain Dynamic Partitioning namespaces when Dynamic Partitioning is enabled'.
3. CreateDeliveryStream with an ExtendedS3 destination enabling S3 backup but no S3BackupConfiguration -> emulator 200; AWS 400 InvalidArgumentException 'S3 backup destination configuration is required when enabling S3 backup.'; DescribeDeliveryStream of the refused name must answer ResourceNotFoundException.
