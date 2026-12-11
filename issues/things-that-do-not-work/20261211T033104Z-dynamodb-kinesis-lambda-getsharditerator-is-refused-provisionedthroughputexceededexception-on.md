Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__kinesis__lambda.xsvc-lambda-2-kinesis-esm-on-failure-sqs-receives-batch-info-pointer
Issue-Key: dynamodb__kinesis__lambda|GetShardIterator|ProvisionedThroughputExceededException
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 1629d1acb69041c58a010693cb52d5fe76552c5e

# dynamodb__kinesis__lambda: GetShardIterator is refused ProvisionedThroughputExceededException on a 1-shard stream while a Lambda event source mapping polls that shard, so the OnFailure KinesisBatchInfo pointer cannot be dereferenced

> _Note: this issue was identified against the code base at commit `1629d1acb69041c58a010693cb52d5fe76552c5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetShardIterator

## Description
Cause 1 of 1: kinesis GetShardIterator refuses a single direct call on a one-shard stream as a per-shard rate violation, apparently charging a Lambda event source mapping's own polling of the same shard to the caller's per-shard GetShardIterator allowance. The refusal persists across every botocore retry, so the caller can never obtain a shard iterator and can never call GetRecords. Failing check id: dynamodb__kinesis__lambda.xsvc-lambda-2-kinesis-esm-on-failure-sqs-receives-batch-info-pointer.

This is the same root cause as the open issue 20261208T234842Z-kinesis-lambda-getsharditerator-on-a-1-shard-provisioned.md (keyed kinesis__lambda|GetShardIterator|ProvisionedThroughputExceededException), which the replay report did not mark as owning this check — the check is listed under a different service heading (dynamodb__kinesis__lambda). It is filed here so the cause is not lost; a fixer closing that issue should re-replay this check too.

AWS: Smithy (kinesis, GetShardIterator) binds ProvisionedThroughputExceededException as a client error at HTTP 400, documented as the request rate for the stream being too high or the requested data too large for the available throughput. AWS applies that refusal to GetShardIterator only above its documented 5 transactions per second per shard; a Lambda event source mapping consumes the shard through the service's own reader and does not spend the caller's GetShardIterator allowance. A caller issuing ONE GetShardIterator (ShardIteratorType=AT_SEQUENCE_NUMBER with a StartingSequenceNumber) against a one-shard stream is far inside that limit and receives 200 with a ShardIterator (Smithy: ShardIterator @length 1..512).

Emulator: the single call and all three botocore retries are refused with 400 ProvisionedThroughputExceededException and the message "Rate exceeded for shard <shardId> in stream <streamName> under account <accountId>." The fixed text of that template is "Rate exceeded for shard ", " in stream ", " under account " and the trailing period; <shardId>, <streamName> and <accountId> are values taken from the request and the emulator's state. (The recorded run filled them with shardId-000000000000, a sim2real-xsvc-kin-* stream and account 000000000000 — per-run fill, not part of the requirement.) The emulator's status and error code are themselves modeled values; the defect is that the refusal fires at all for a request inside the limit.

Why: the ordinary shared-throughput pattern — a client reading a shard directly while a Lambda event source mapping consumes the same stream — is impossible against the emulator. Concretely, a client that receives a Kinesis ESM OnFailure record and tries to dereference its KinesisBatchInfo pointer (shardId + startSequenceNumber) cannot resolve the poisoned batch, because the first step of that dereference is GetShardIterator. Because the refusal is indistinguishable from real throttling, client retry/backoff never succeeds and the call fails permanently.

Fix: the kinesis GetShardIterator handler's per-shard rate accounting — the allowance must be per caller per shard at AWS's 5 TPS, and an event source mapping's internal shard polling must not be charged against a caller's allowance.

Traces: dynamodb__kinesis__lambda.xsvc-lambda-2-kinesis-esm-on-failure-sqs-receives-batch-info-pointer.

## Evidence
Expected (AWS): after a Kinesis ESM exhausts MaximumRetryAttempts and its SQS OnFailure destination receives the KinesisBatchInfo pointer, GetShardIterator(StreamName=<1-shard stream>, ShardId=<info.shardId>, ShardIteratorType=AT_SEQUENCE_NUMBER, StartingSequenceNumber=<info.startSequenceNumber>) returns HTTP 200 with a ShardIterator, even while the event source mapping polls the same shard.

Actual (emulator): HTTP 400 ProvisionedThroughputExceededException on the first attempt and on every botocore retry:
  botocore.errorfactory.ProvisionedThroughputExceededException: An error occurred (ProvisionedThroughputExceededException) when calling the GetShardIterator operation (reached max retries: 3): Rate exceeded for shard shardId-000000000000 in stream sim2real-xsvc-kin-c5cc5cbec347 under account 000000000000.

Message anatomy — fixed text: "Rate exceeded for shard " / " in stream " / " under account " / "."; variable parts taken from the request and emulator state: the shard id, the stream name, the account id. The recorded literals above are one run's fill.

## Steps to Reproduce
1. CreateStream with ShardCount=1; wait for StreamStatus ACTIVE via DescribeStreamSummary. ListShards yields the single shardId.
2. Create a DynamoDB audit table and an SQS queue; create a python Lambda whose handler raises on a poison record and appends each batch to the audit table.
3. PutRecord three ordered records (one of them the poison) on a single partition key, chained through SequenceNumberForOrdering.
4. CreateEventSourceMapping from the stream to the function with StartingPosition=TRIM_HORIZON, BatchSize=10, MaximumBatchingWindowInSeconds=0, BisectBatchOnFunctionError=false, MaximumRetryAttempts=1, MaximumRecordAgeInSeconds=3600 and DestinationConfig.OnFailure.Destination = the queue ARN.
5. Receive the OnFailure message and read body.KinesisBatchInfo.
6. Call GetShardIterator(StreamName=<stream>, ShardId=KinesisBatchInfo.shardId, ShardIteratorType=AT_SEQUENCE_NUMBER, StartingSequenceNumber=KinesisBatchInfo.startSequenceNumber) once from the client.
7. Observe 400 ProvisionedThroughputExceededException instead of a ShardIterator, on the first attempt and on all three retries.
8. Re-replay: dynamodb__kinesis__lambda.xsvc-lambda-2-kinesis-esm-on-failure-sqs-receives-batch-info-pointer
