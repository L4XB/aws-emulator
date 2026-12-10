Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.esm-filter-criteria-non-matching-not-invoked
Issue-Key: lambda__sqs.esm-filter-criteria-non-matching-not-invoked|_collect#14|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 848570be60eeb13bb48a88256b8b6d180480e71c

# lambda__sqs: an SQS event source mapping with FilterCriteria reaches no verdict — the matching record is never delivered and the check is killed at the 60 s budget

> _Note: this issue was identified against the code base at commit `848570be60eeb13bb48a88256b8b6d180480e71c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1: an SQS event source mapping created with FilterCriteria never delivers the MATCHING record to its sink function, so neither the positive arm (the matching record is invoked and forwarded) nor either negative arm (the non-matching record is never handed to the function, and the filtered-out record is still consumed/deleted from the source queue) is ever graded. The check spends its whole budget before any assertion is reached and is killed with the single diagnostic `Error: Check timed out after 60.0s`. Failing check: lambda__sqs.esm-filter-criteria-non-matching-not-invoked.

Note on existing issues: no open issue under the `lambda__sqs` heading carries this check. The nearest relatives describe the same family under OTHER headings and do not cover it: 20261208T220732Z-dynamodb-lambda-sqs-2-net-new-causes-a.md (dynamodb__lambda__sqs — a Streams ESM with FilterCriteria and an SQS ESM deliver nothing), 20261024T102105Z-kms-lambda-sqs-lambda-event-source-mappings-never-deliver-sqs-messages.md, 20261029T072249Z-kms-lambda-sqs-an-enabled-sqs-event-source.md, 20261125T101001Z-events-lambda-sqs-an-enabled-sqs-event-source-13dbc6.md and 20261208T132500Z-events-lambda-sqs-an-sqs-event-source-mapping--r5.md. Under this heading, open issue 20261209T095639Z-lambda-sqs-event-source-mappings-on-an-sqs-queue-accept.md is about stream-only parameters being ACCEPTED on a queue mapping (a validation gap), not about delivery, and 20261110T232651Z-lambda-sqs-2-net-new-causes-asynchronous-invocations.md is about async retry/destination records. This cause is filed so the replay key this run produced is carried by an open issue.

AWS: recorded behavior only for the data-plane trajectory; the control-plane shape is modeled. Smithy: Lambda CreateEventSourceMapping (POST /2015-03-31/event-source-mappings, 202) takes `EventSourceArn` (Arn, @length 0..10000), `FunctionName` (required), `BatchSize` (@range 1..10000) and `FilterCriteria`, and answers EventSourceMappingConfiguration carrying `UUID`, `State`, `StateTransitionReason`, `LastProcessingResult`, `FilterCriteria` and `FilterCriteriaError`; its modeled errors are InvalidParameterValueException (400), ResourceConflictException (409), ResourceNotFoundException (404), ServiceException (500), TooManyRequestsException (429). In AWS, once the mapping reports State `Enabled` its poller calls sqs:ReceiveMessage on the mapped queue, evaluates each message against FilterCriteria, invokes the function with the `aws:sqs` event containing ONLY the matching records, and deletes BOTH the matching records (after a successful invoke) and the filtered-out records from the source queue, so ApproximateNumberOfMessages returns to 0 even for messages that never reached the function.

Emulator: nothing is delivered. The replay output for the check is exactly `Error: Check timed out after 60.0s` — no refusal, no error code and no non-2xx anywhere; the control-plane calls are accepted and the data never moves. The check's own assertions (`control: the matching message must be delivered to the function and forwarded to the output queue`, `FilterCriteria did not suppress the invocation`, `the filtered-out record was not consumed from the source queue`) are never printed because the budget is exhausted first. Hypothesis: either no poller is attached to a queue-sourced mapping at all, or the poller is attached but never receives/deletes, so the filter path is unreachable; the first of the check's own waits (CreateEventSourceMapping polled past IAM propagation, then the 150 s wait for the control record) is where the budget goes.

Why: a client that wires an SQS-triggered Lambda with FilterCriteria sees a mapping reporting a healthy `Enabled` state while no message is ever processed — silent data loss instead of a reported failure. Worse, the two behaviours a filter depends on are both unobservable: that a non-matching message is NOT handed to the function, and that a filtered-out message is still removed from the queue rather than left to redeliver forever.

Fix: the Lambda event-source-mapping poller for SQS sources — receiving from the queue named by EventSourceArn, evaluating FilterCriteria per message, batching only the matching records into the `aws:sqs` invoke event, and deleting both invoked and filtered-out messages from the source queue — together with whatever leaves an `Enabled` queue mapping without a running poller.

Traces: lambda__sqs.esm-filter-criteria-non-matching-not-invoked (verdict mismatch, killed at the 60 s budget before any assertion).

## Evidence
Expected (AWS): after CreateEventSourceMapping(EventSourceArn=<in-queue ARN>, FunctionName=<fn>, BatchSize=10, FilterCriteria={"Filters":[{"Pattern":"{\"body\":{\"kind\":[\"wanted\"]}}"}]}) reaches State `Enabled` and two messages are sent to the queue (one with body kind="unwanted", one with body kind="wanted"): the kind="wanted" message is delivered to the function and forwarded to the output queue; the kind="unwanted" message never appears in the function's batch; and the source queue's ApproximateNumberOfMessages returns to "0" because the filtered-out message is consumed by the poller anyway.

Actual: verdict `mismatch`, and the only detail reported is `Error: Check timed out after 60.0s`. No message is ever forwarded to the output queue, so the check never gets past its first assertion; no AWS call is refused (no error code, no non-2xx) — the failure is a complete absence of delivery, not a wrong answer.

## Steps to Reproduce
1. Create two SQS queues: an input queue with VisibilityTimeout=60 and an output queue.
2. Create a Python Lambda whose handler sends each `event['Records'][*]['body']` to the output queue, with an execution role granting sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the input queue and sqs:SendMessage on the output queue, and OUT_URL in its environment.
3. lambda CreateEventSourceMapping with EventSourceArn = the input queue ARN, FunctionName = that function, BatchSize=10 and FilterCriteria = {"Filters":[{"Pattern":"{\"body\":{\"kind\":[\"wanted\"]}}"}]}; poll until State is `Enabled`.
4. sqs SendMessage of {"kind":"unwanted","marker":"suppressed"} and then {"kind":"wanted","marker":"control"} to the input queue.
5. Poll the output queue for the body whose marker is "control": it never arrives, and the check is killed at its 60 s budget here.
6. The remaining contract (no "suppressed" body ever forwarded, and the input queue draining to ApproximateNumberOfMessages "0") is therefore never graded.
