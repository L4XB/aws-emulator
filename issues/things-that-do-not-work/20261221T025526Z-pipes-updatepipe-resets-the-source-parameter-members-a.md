Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size|run#15|AssertionError|assert got["SqsQueueParameters"] == {"BatchSize": 4, "MaximumBatchingWindowInSeconds": 7}, (
Issue-Key: pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it|run#31|AssertionError|assert params.get("BatchSize") == 1, f"the update dropped BatchSize: {params!r}"
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 39ee10156f6bf5bdce9ca121ee2f42137631866d

# pipes: UpdatePipe resets the source-parameter members a request omitted back to service defaults instead of keeping them

> _Note: this issue was identified against the code base at commit `39ee10156f6bf5bdce9ca121ee2f42137631866d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
One root cause in the pipes emulator's UpdatePipe handler, observed through two different source types. Cause 1 of 1 (two failing checks): an UpdatePipe that sends a source-parameters struct containing only SOME of its members silently resets the members it did not send to the service default, instead of leaving them at the values the pipe already carries.

AWS: Smithy UpdatePipeRequest.SourceParameters -> UpdatePipeSourceParameters, whose SqsQueueParameters targets UpdatePipeSourceSqsQueueParameters {BatchSize @range 1..10000, MaximumBatchingWindowInSeconds @range 0..300} and whose KinesisStreamParameters targets UpdatePipeSourceKinesisStreamParameters {BatchSize @range 1..10000, MaximumBatchingWindowInSeconds, MaximumRecordAgeInSeconds, MaximumRetryAttempts, ParallelizationFactor @range 1..10 — doc: "The number of batches to process concurrently from each shard. The default value is 1."}. Recorded behavior: UpdatePipe sending one member of a source-parameters struct updates exactly that member; DescribePipe afterwards reads back the new value BESIDE the members the request did not send, still at the values CreatePipe (or an earlier update) established. Note also that StartingPosition is not a member of UpdatePipeSourceKinesisStreamParameters at all, so an update can never change it — AWS keeps the created value.

Emulator: the member the request omitted comes back as the service default. A pipe created with SqsQueueParameters {BatchSize: 4, MaximumBatchingWindowInSeconds: 20} and then updated with SourceParameters {SqsQueueParameters: {MaximumBatchingWindowInSeconds: 7}} reads back {BatchSize: 10, MaximumBatchingWindowInSeconds: 7} — the unsent BatchSize 4 was replaced by the default 10. Likewise a Kinesis-sourced pipe created with KinesisStreamParameters {StartingPosition: TRIM_HORIZON, BatchSize: 1} and then updated with {ParallelizationFactor: 1} reads back {BatchSize: 10, ParallelizationFactor: 1, StartingPosition: TRIM_HORIZON} — ParallelizationFactor and StartingPosition survive, the unsent BatchSize 1 is reset to 10.

Why: a client that tunes one source setting (a batching window, a parallelization factor) silently loses every other source setting it configured. Batch size reverting to 10 changes how records are delivered to the target — the pipe keeps running and reports a configuration the client never asked for, and read-modify-write tooling that reads DescribePipe after an update persists the wrong value onward.

Fix: the UpdatePipe handler's source-parameters application onto the stored pipe state — merge the submitted *Parameters members into the existing struct per member (absent member = unchanged) rather than rebuilding the struct from the request and defaulting what is missing. The same merge applies to every source variant (Sqs/Kinesis/DynamoDBStream/ActiveMQ/RabbitMQ/Kafka), not just the two exercised here. The open issue 20261218T201616Z-pipes-createpipe-neither-validates-nor-persists-source-batching.md covers CreatePipe persistence of these members and does not cover this UpdatePipe merge.

Traces: pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size, pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it.

## Evidence
Check pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size:
  AssertionError: SqsQueueParameters after sending only the window: {'BatchSize': 10, 'MaximumBatchingWindowInSeconds': 7}; expected the new window beside the unsent BatchSize 4
  (pipe created with SqsQueueParameters {BatchSize: 4, MaximumBatchingWindowInSeconds: 20}, which DescribePipe read back correctly before the update; UpdatePipe then sent SourceParameters={'SqsQueueParameters': {'MaximumBatchingWindowInSeconds': 7}} only.)

Check pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it:
  AssertionError: the update dropped BatchSize: {'BatchSize': 10, 'ParallelizationFactor': 1, 'StartingPosition': 'TRIM_HORIZON'}
  (pipe created with KinesisStreamParameters {StartingPosition: 'TRIM_HORIZON', BatchSize: 1}; UpdatePipe then sent SourceParameters={'KinesisStreamParameters': {'ParallelizationFactor': 1}} only. Expected read-back: BatchSize 1, ParallelizationFactor 1, StartingPosition TRIM_HORIZON.)

Expected vs actual, general form: after UpdatePipe with a partial source-parameters struct, DescribePipe must show the submitted members at their new values and every other member at its prior value; the emulator shows the unsent BatchSize at the default 10. The concrete numbers above (4/20/7, 1/TRIM_HORIZON) are the requests' own values filling the template, not part of it.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. SQS case: create two SQS queues and a pipes-assumable role; CreatePipe(Name=..., RoleArn=..., Source=<src queue arn>, Target=<dst queue arn>, DesiredState=STOPPED, SourceParameters={FilterCriteria: {...}, SqsQueueParameters: {BatchSize: 4, MaximumBatchingWindowInSeconds: 20}}). DescribePipe and confirm both members read back.
3. UpdatePipe(Name=..., RoleArn=..., SourceParameters={SqsQueueParameters: {MaximumBatchingWindowInSeconds: 7}}), then DescribePipe: observe BatchSize 10 instead of the unsent 4.
4. Kinesis case: create a Kinesis stream and an SQS target queue; CreatePipe with SourceParameters={KinesisStreamParameters: {StartingPosition: TRIM_HORIZON, BatchSize: 1}} and DesiredState=RUNNING; wait for RUNNING and confirm DescribePipe shows BatchSize 1 and no ParallelizationFactor.
5. UpdatePipe(Name=..., RoleArn=..., DesiredState=RUNNING, SourceParameters={KinesisStreamParameters: {ParallelizationFactor: 1}}), then DescribePipe: observe BatchSize 10 instead of the unsent 1.
6. Replay the checks in trace_ids.
