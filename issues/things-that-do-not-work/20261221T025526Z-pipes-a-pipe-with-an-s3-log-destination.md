Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.s3-log-destination-receives-pipe-execution-records-as-json
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.s3-log-destination-receives-pipe-execution-records-as-json|run#31|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 39ee10156f6bf5bdce9ca121ee2f42137631866d

# pipes: a pipe with an S3 log destination writes no log objects at all — no execution records ever land in the bucket

> _Note: this issue was identified against the code base at commit `39ee10156f6bf5bdce9ca121ee2f42137631866d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Cause 1 of 1: a RUNNING pipe configured with LogConfiguration.S3LogDestination stores and reads back that configuration but never writes anything to the bucket, so no execution record for a delivered message is ever observable.

AWS: Smithy CreatePipeRequest.LogConfiguration -> PipeLogConfigurationParameters {Level, S3LogDestination (BucketName, BucketOwner, Prefix, OutputFormat), IncludeExecutionData}; documented at https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-pipes-logs.html. An S3 destination sent without OutputFormat reads back OutputFormat "json" (the emulator does this correctly). Recorded behavior for the data path: each pipe execution writes gzip objects of newline-delimited JSON records under <Prefix>/AWSLogs/<account-id>/PipesLogs/<region>/<pipe-name>/ with keys ending ".log.gz"; every record carries resourceArn = the pipe's ARN, logLevel equal to the configured Level (INFO here), an executionId, and a messageType, and one execution of an INFO-level pipe that succeeds emits at least ExecutionStarted, TargetStageEntered, TargetStageSucceeded and ExecutionSucceeded, with the ExecutionStarted record's payload holding the source batch (Records[].messageId naming the SQS message that drove the execution, because IncludeExecutionData=["ALL"]).

Emulator: the bucket holds zero objects under the prefix and therefore zero records, while the same message IS delivered to the pipe's target — DescribePipe reports the S3LogDestination with OutputFormat json, so the configuration is accepted and persisted but the execution-logging writer is never invoked.

Why: a client that configures S3 execution logging to audit or troubleshoot its pipes gets a silently empty bucket; there is no way to correlate a source message with its execution, and anything built on the documented key layout or record schema (log ingestion, alarms on failed executions) sees no data at all.

Fix: the pipes execution-logging path — the S3 log-destination writer (batched gzip NDJSON objects under the documented AWSLogs key layout, records filtered by LogConfiguration.Level and enriched per IncludeExecutionData). The open issue 20261217T085433Z-pipes-data-plane-gaps-batch-and-eventbridge-bus.md, cause 4, describes the same path from a level-governance check and is NOT recorded as owning this check — it does not carry this check's replay key, so this issue files the S3-destination record/key-layout requirements explicitly; fixing both together is expected.

Traces: pipes.s3-log-destination-receives-pipe-execution-records-as-json.

## Evidence
Check pipes.s3-log-destination-receives-pipe-execution-records-as-json:
  AssertionError: after 5s the logs hold 0 record(s) in 0 object(s); execution for the sent message: None

The pipe reached RUNNING and DescribePipe returned LogConfiguration.S3LogDestination with OutputFormat "json" (that assertion passed), so the configuration round-trips; only the writing of records diverges. Expected after one delivered message: at least one object under <Prefix>/AWSLogs/<account>/PipesLogs/<region>/<pipe-name>/ ending ".log.gz", decompressing to NDJSON records all naming resourceArn = the pipe ARN and logLevel "INFO", including messageTypes ExecutionStarted, TargetStageEntered, TargetStageSucceeded and ExecutionSucceeded for one executionId, the ExecutionStarted payload listing the source record. Actual: 0 objects, 0 records. (Account id, region, bucket, prefix, pipe name and message id are per-run values that fill the key template; the template and record fields are the requirement.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create an S3 bucket, a source SQS queue and a target SQS queue, and a role assumable by pipes.amazonaws.com allowing ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and SendMessage on the target.
3. CreatePipe(Name=..., RoleArn=..., Source=<src arn>, Target=<dst arn>, DesiredState=RUNNING, SourceParameters={SqsQueueParameters: {BatchSize: 1}}, LogConfiguration={Level: "INFO", S3LogDestination: {BucketName: <bucket>, BucketOwner: <account>, Prefix: "pipe-logs"}, IncludeExecutionData: ["ALL"]}).
4. Wait for CurrentState RUNNING; DescribePipe shows S3LogDestination.OutputFormat "json".
5. SendMessage to the source queue and note the MessageId; confirm the message reaches the target queue.
6. ListObjectsV2(Bucket=<bucket>, Prefix="pipe-logs") and GetObject each key: the bucket is empty — no .log.gz object, no execution record for that MessageId.
7. Replay the check in trace_ids.
