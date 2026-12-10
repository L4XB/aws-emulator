Issue-Source: trace-sweep-divergence
Issue-Trace: pipes-update-keeps-unspecified-fields
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipes-update-keeps-unspecified-fields
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.SqsQueueParameters.BatchSize
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 5ca2aadffc6962f684448388cd41cc4fb67a01a8

# pipes: UpdatePipe resets unspecified source parameters to defaults instead of preserving the stored value

> _Note: this issue was identified against the code base at commit `5ca2aadffc6962f684448388cd41cc4fb67a01a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
Cause 1 of 1: UpdatePipe loses source-parameter members that the update request does not mention, so a later DescribePipe reports an emulator default rather than the value the pipe was created with.

AWS: Smithy: UpdatePipe (PUT /v1/pipes/{Name}, http code 200) takes SourceParameters: UpdatePipeSourceParameters, whose SqsQueueParameters targets UpdatePipeSourceSqsQueueParameters with members BatchSize (LimitMax10000, @range min 1 max 10000) and MaximumBatchingWindowInSeconds (@range min 0 max 300). Neither member is @required and neither carries a modeled @default, so an omitted member conveys 'no change requested' and not 'reset to a server default'. DescribePipe (GET /v1/pipes/{Name}) echoes the pipe's effective configuration back under SourceParameters: PipeSourceParameters. Recorded behavior: in the fixture the pipe is created with SqsQueueParameters.BatchSize = 4, then updated with a SourceParameters payload that does not restate BatchSize, and the recorded DescribePipe response still reports BatchSize 4 — i.e. AWS merges the submitted source parameters onto the stored ones and leaves unmentioned members untouched. Both calls are 200 with no error code or message involved, so there is no error wording at issue here.

Emulator: the same step replays with the correct status (200) but a wrong body. DescribePipe returns $.SourceParameters.SqsQueueParameters.BatchSize = 10 where 4 was recorded (replay detail: '$.SourceParameters.SqsQueueParameters.BatchSize: value_mismatch (expected 4, got 10)'). 10 is not a value any request in the fixture ever supplied, so the emulator is substituting its own default for the member the update omitted. Hypothesis: UpdatePipe rebuilds the stored source-parameters structure from the request alone (whole-structure replace) and fills absent integer members from a hard-coded default, rather than merging the request over the persisted configuration.

Why: a client that updates one field of a pipe — a description, a DesiredState, a filter, a batching window — silently has every source-parameter field it did not restate reset. Batch size is a throughput/semantics knob, so a pipe configured to deliver 4 records per batch starts behaving as if configured for the default, and read-modify-write tooling (CloudFormation-style drift checks, console round-trips, idempotent re-apply loops) sees configuration it never asked for. Because UpdatePipe is modelled @idempotent and returns 200, nothing surfaces the loss; it is only observable on a later DescribePipe.

Fix: the UpdatePipe handler's state-update path for pipes (merge the incoming UpdatePipeSourceParameters over the persisted PipeSourceParameters member-by-member, treating an absent member as 'unchanged' and never as 'use default'), and the DescribePipe projection must report the merged stored value. The same per-member merge applies to the other UpdatePipeSourceParameters branches (KinesisStreamParameters, DynamoDBStreamParameters, ActiveMQBrokerParameters, RabbitMQBrokerParameters, ManagedStreamingKafkaParameters, SelfManagedKafkaParameters) and to MaximumBatchingWindowInSeconds, not only to SqsQueueParameters.BatchSize; do not introduce a default for a member the model does not default.

Note on existing issues: open issue 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running concerns a RUNNING pipe's live poller not picking up re-installed FilterCriteria (runtime propagation). This finding is different and is purely about the stored/described configuration being overwritten with a default on update; neither covers the other.

Traces: pipes-update-keeps-unspecified-fields#task#12 (DescribePipe after an UpdatePipe that omitted BatchSize).

## Evidence
Fixture pipes-update-keeps-unspecified-fields, step task#12, operation DescribePipe, verdict mismatch.
Expected status 200, actual status 200 — status matches; the body diverges.
Divergence detail: $.SourceParameters.SqsQueueParameters.BatchSize: value_mismatch (expected 4, got 10).
Divergence key: service=pipes|DescribePipe|status=200->200|keys=$.SourceParameters.SqsQueueParameters.BatchSize
Expected (recorded AWS): SourceParameters.SqsQueueParameters.BatchSize = 4 — the value the pipe was created with and which the intervening UpdatePipe did not restate.
Actual (emulator): SourceParameters.SqsQueueParameters.BatchSize = 10 — an emulator-chosen default, supplied by no request in the fixture.
Smithy grounding: UpdatePipeSourceSqsQueueParameters.BatchSize -> LimitMax10000, @range min 1 max 10000, not @required, no @default; UpdatePipe http PUT /v1/pipes/{Name}, @idempotent; DescribePipe http GET /v1/pipes/{Name} returns SourceParameters: PipeSourceParameters.
No error code or message is involved: both the update and the describe are successful 200 responses.
Affected cluster members (1): pipes-update-keeps-unspecified-fields#task#12.

## Steps to Reproduce
1. Create a pipe with an SQS source whose SourceParameters.SqsQueueParameters.BatchSize is set to a non-default value (the fixture uses 4), plus a role and target.
2. Call UpdatePipe (PUT /v1/pipes/{Name}) on that pipe with the required Name and RoleArn and a SourceParameters payload that does NOT restate SqsQueueParameters.BatchSize (e.g. change only another field).
3. Call DescribePipe (GET /v1/pipes/{Name}) and read $.SourceParameters.SqsQueueParameters.BatchSize.
4. AWS/recorded: the originally configured BatchSize is still reported (4 in the fixture). Emulator: 10 is reported — the omitted member was reset to a default.
5. Equivalent replay: replay fixture pipes-update-keeps-unspecified-fields and inspect step task#12.
