Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.queue-mapping-with-a-starting-position-rejected-while-the-plain-mapping-relays lambda__sqs.queue-mapping-with-a-retry-attempt-limit-rejected-while-the-plain-mapping-relays lambda__sqs.bisect-on-error-update-of-a-live-queue-mapping-rejected-and-the-mapping-keeps-relaying
Issue-Key: lambda__sqs.queue-mapping-with-a-starting-position-rejected-while-the-plain-mapping-relays|_refusal#23|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: lambda__sqs.queue-mapping-with-a-retry-attempt-limit-rejected-while-the-plain-mapping-relays|_refusal#23|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: lambda__sqs.bisect-on-error-update-of-a-live-queue-mapping-rejected-and-the-mapping-keeps-relaying|_refusal#34|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# Event-source mappings on an SQS queue accept stream-only parameters (StartingPosition, MaximumRetryAttempts, BisectBatchOnFunctionError)

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1: the event-source-mapping handlers do not reject parameters that only apply to stream sources when the source is an SQS queue.

AWS: StartingPosition, StartingPositionTimestamp, MaximumRetryAttempts, MaximumRecordAgeInSeconds, BisectBatchOnFunctionError, ParallelizationFactor and TumblingWindowInSeconds are stream-source parameters (Kinesis/DynamoDB streams, MSK); for an SQS event source they are not supported, and CreateEventSourceMapping/UpdateEventSourceMapping carrying one is refused with InvalidParameterValueException (Smithy: lambda CreateEventSourceMapping errors InvalidParameterValueException httpError 400; the message names the unsupported parameter for an SQS event source). The plain mapping without those parameters is created and relays messages.
Emulator: all three requests are accepted with HTTP 202 and the mapping is created/updated with the stream-only member echoed back - StartingPosition 'TRIM_HORIZON', MaximumRetryAttempts 2, BisectBatchOnFunctionError true - on a mapping whose EventSourceArn is an SQS queue.
Why: a client believes it configured retry/bisect/starting-position semantics for its queue; none of them can apply, so the mapping behaves differently from what was asked with no error anywhere, and a configuration AWS rejects deploys here (CloudFormation/CDK templates then diverge between AWS and the emulator).
Fix: the CreateEventSourceMapping / UpdateEventSourceMapping input validation - gate the stream-only members on the resolved event-source type and refuse with InvalidParameterValueException (400) naming the offending parameter.
Traces: the three failing checks below (two creates and one update of a live mapping).

## Evidence
- lambda__sqs.queue-mapping-with-a-starting-position-rejected-while-the-plain-mapping-relays: AssertionError: the request was expected to be refused but was accepted: {... 'HTTPStatusCode': 202 ... 'StartingPosition': 'TRIM_HORIZON', 'EventSourceArn': 'arn:aws:sqs:us-west-2:<acct>:<queue>', 'State': 'Creating' ...}
- lambda__sqs.queue-mapping-with-a-retry-attempt-limit-rejected-while-the-plain-mapping-relays: ... 'MaximumRetryAttempts': 2 ... accepted with 202.
- lambda__sqs.bisect-on-error-update-of-a-live-queue-mapping-rejected-and-the-mapping-keeps-relaying: ... 'BisectBatchOnFunctionError': True, 'State': 'Updating' ... accepted with 202.

Expected in each case: a 400 InvalidParameterValueException naming the unsupported parameter, with the mapping unchanged and still relaying. The UUIDs, queue and function ARNs are per-run values.

## Steps to Reproduce
1. Create a queue and a function.
2. CreateEventSourceMapping(EventSourceArn=<queue arn>, FunctionName=<fn>, StartingPosition='TRIM_HORIZON') - must be refused.
3. CreateEventSourceMapping(..., MaximumRetryAttempts=2) - must be refused.
4. Create a plain SQS mapping, then UpdateEventSourceMapping(UUID, BisectBatchOnFunctionError=True) - must be refused and the mapping must keep relaying.
