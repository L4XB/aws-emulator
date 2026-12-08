Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__lambda__sqs.cli-delete-event-source-mapping-stops-polling
Issue-Key: events__lambda__sqs.cli-delete-event-source-mapping-stops-polling|_drain_queue_for#23|Timeout|time.sleep(interval_s)
Issue-Commit: c930132b07862879c695d17df5576b4fdcac02a6

# events__lambda__sqs: an SQS event-source mapping reporting State "Enabled" never polls or invokes, so `delete-event-source-mapping` stops-polling reaches no verdict (killed at the 60 s bound)

> _Note: this issue was identified against the code base at commit `c930132b07862879c695d17df5576b4fdcac02a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
One root cause.

Cause 1 of 1: a Lambda event-source mapping whose EventSourceArn is an SQS queue is accepted, and GetEventSourceMapping reports State "Enabled", but nothing ever calls ReceiveMessage on the source queue or invokes the function. The check's own positive control (one message relayed by the handler to a sink queue before the delete) therefore never completes, and the run is killed at the harness's 60 s bound before any post-delete requirement is graded. Failing check: events__lambda__sqs.cli-delete-event-source-mapping-stops-polling.

AWS: Smithy (services/service-com-amazonaws-lambda-awsgirapiservice) models CreateEventSourceMapping -> EventSourceMappingConfiguration (UUID, EventSourceArn, FunctionArn, BatchSize, State), DeleteEventSourceMapping on /2015-03-31/event-source-mappings/{UUID}, and UpdateEventSourceMapping with the modeled ResourceNotFoundException (client error, HTTP 404). The polling runtime itself is AWS-documented behavior, not modeled: once a mapping reports State "Enabled", Lambda's managed poller receives from the source queue and invokes the function with an event whose `Records` list holds at most BatchSize entries, each carrying `body` equal to the SendMessage MessageBody, plus messageId, eventSource "aws:sqs" and eventSourceARN; successfully processed messages are deleted from the source queue. After DeleteEventSourceMapping the poller stops: a message sent afterwards is never relayed, stays receivable on the source queue, and the sink's ApproximateNumberOfMessages stays "0"; GetEventSourceMapping and UpdateEventSourceMapping on that UUID are refused 404 ResourceNotFoundException whose message is the fixed text "The resource you requested does not exist." The requirement is that rule (poll-and-invoke while Enabled, stop on delete, 404 with that exact message afterwards); the UUID, queue URLs, function name, BatchSize=1 and the `before-`/`after-` marker bodies are per-run values taken from the request.

Emulator: `aws lambda create-event-source-mapping --function-name <fn> --event-source-arn <source queue arn> --batch-size 1` succeeds and the mapping reaches State "Enabled" (the check's GetEventSourceMapping poll returns), but no invoke ever happens — the sink queue the relay handler writes to stays empty indefinitely. The positive-control drain loop (ReceiveMessage with WaitTimeSeconds=5, matching Records[0].body == the first marker) never matches and the suite reports "Error: Check timed out after 60.0s". Consequently none of the post-delete behavior is exercised: not the 404 ResourceNotFoundException "The resource you requested does not exist." on UpdateEventSourceMapping, not the held absence window that reconfirms the UUID stays gone, not the sink's ApproximateNumberOfMessages == "0", and not that the post-delete body remains receivable on the source queue.

Why: a client wiring SQS to Lambda gets a resource that advertises an Enabled, fully configured poller doing no work — the source queue silently accumulates messages and the handler never runs. For negative coverage it is worse: "deletion stops polling" can never be observed, because the control it is calibrated against never fires, so a real regression in the delete path is indistinguishable from today's behavior.

Fix: the Lambda event-source-mapping poller runtime for SQS sources (the poll loop, BatchSize batching, the aws:sqs record-envelope construction, the synchronous invoke and delete-on-success) and its teardown on DeleteEventSourceMapping; until something actually drives the mapping, the State reported by the CreateEventSourceMapping/GetEventSourceMapping handlers must not be "Enabled".

Traces: events__lambda__sqs.cli-delete-event-source-mapping-stops-polling. Related open issues, named for the fixer and NOT owning this check's replay key (the suite reported this check unowned, so it is filed here as its own work item): 20261125T101001Z-events-lambda-sqs-an-enabled-sqs-event-source-13dbc6.md and 20261030T191609Z-events-lambda-sqs-an-enabled-sqs-event-source.md describe the same never-invoking SQS ESM for this very check, and 20261027T180000Z-lambda-an-sqs-event-source-mapping-never-consumes-or-delivers.md the same runtime gap; they should be closed together with this one.

## Evidence
Failing check: events__lambda__sqs.cli-delete-event-source-mapping-stops-polling — verdict `mismatch`, detail "Error: Check timed out after 60.0s".

Expected (AWS): after create-event-source-mapping reports State "Enabled", one `aws sqs send-message --message-body <marker1>` to the source queue causes exactly one invoke of the relay handler, which forwards json.dumps(event) to the sink queue, so the sink yields a message whose JSON body has Records[0].body == <marker1>. Then `aws lambda delete-event-source-mapping --uuid <uuid>` makes GetEventSourceMapping/UpdateEventSourceMapping(UUID=<uuid>, BatchSize=2) answer HTTP 404 ResourceNotFoundException with Message exactly "The resource you requested does not exist."; a second send-message is never relayed (sink GetQueueAttributes ApproximateNumberOfMessages == "0") and that second body stays receivable on the source queue.

Actual (emulator): the create is accepted, GetEventSourceMapping reports State "Enabled", and the sink queue never produces any message. The positive-control ReceiveMessage loop never matches and the check is killed at the 60 s budget inside it, leaving every post-delete assertion unevaluated. The UUID, queue URLs, function name and the `before-`/`after-` marker strings are per-run generated values and are not part of the requirement; the requirement is that an Enabled SQS mapping relays one record per sent message, that deletion stops it, and that the UUID then answers 404 with that fixed message text.

## Steps to Reproduce
1. CreateQueue twice (a `source` and a `sink`); read each QueueArn with GetQueueAttributes.
2. CreateRole trusting lambda.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source queue and sqs:SendMessage on the sink queue; attach AWSLambdaBasicExecutionRole.
3. CreateFunction (python3.12) whose handler calls sqs.send_message(QueueUrl=os.environ["SINK_QUEUE_URL"], MessageBody=json.dumps(event)); wait for function_active_v2.
4. `aws lambda create-event-source-mapping --function-name <fn> --event-source-arn <source queue arn> --batch-size 1`; poll GetEventSourceMapping until State == "Enabled".
5. `aws sqs send-message --queue-url <source url> --message-body before-X`.
6. Poll ReceiveMessage on the sink queue. Expected: one message whose JSON body has Records[0].body == "before-X". Observed: the sink stays empty and the check times out at 60 s.
7. (Never reached) `aws lambda delete-event-source-mapping --uuid <uuid>`; UpdateEventSourceMapping on that UUID must answer 404 ResourceNotFoundException "The resource you requested does not exist."; a second send-message must not reach the sink (ApproximateNumberOfMessages "0") and must remain receivable on the source queue.
