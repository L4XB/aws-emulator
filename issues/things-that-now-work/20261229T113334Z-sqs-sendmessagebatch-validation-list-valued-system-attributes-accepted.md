Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-message-system-attribute-list-values
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-message-system-attribute-list-values sqs-fifo-batch-entry-missing-group-id-refuses-the-batch
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|SendMessageBatch|4xx->2xx|$.__type
Issue-Key: sqs|SendMessageBatch|4xx->2xx|$.message
Issue-Key: sqs|SendMessageBatch|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: sqs|SendMessageBatch|4xx->2xx|status
Issue-Key: sqs|SendMessageBatch|4xx->4xx|$.__type
Issue-Key: sqs|SendMessageBatch|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*]
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# sqs SendMessageBatch validation: list-valued system attributes accepted and missing MessageGroupId misclassified

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessageBatch

## Description
SendMessageBatch does not refuse the batch requests AWS refuses, and when it does refuse one it picks the wrong error class. 3 causes, all on the SQS batch-send path.

Cause 1 of 3 — SendMessageBatch accepts a message system attribute carrying StringListValues instead of refusing the request UnsupportedOperation.
AWS: Smithy: MessageSystemAttributeValue.StringListValues (target StringList) is documented "Not implemented. Reserved for future use."; SendMessageBatch declares `com.amazonaws.sqs#UnsupportedOperation` (awsQueryError code `AWS.SimpleQueueService.UnsupportedOperation`, httpResponseCode 400). Recorded behavior: a SendMessageBatch whose entry sets a MessageSystemAttributes value with a non-empty StringListValues is refused WHOLESALE with HTTP 400, `__type` `com.amazonaws.sqs#UnsupportedOperation`, header `x-amzn-query-error: AWS.SimpleQueueService.UnsupportedOperation;Sender`, and message `Message attribute list values in SendMessageBatch operation are not supported.` — entirely fixed text that names the OPERATION the request was sent to (the SendMessage sibling of this message names SendMessage), with no per-entry Failed row and no attribute name interpolated.
Emulator: answers HTTP 200 and sends the message; no `__type`, no message, no `x-amzn-query-error` header.
Why: a client sending list-valued system attributes in a batch is told the send succeeded where AWS refuses the whole batch, so the message enters the emulator's queue and the client's error path for unsupported attribute shapes is never exercised. The emulator's SendMessage sibling of this fault is reported under open issue `20261218T012245Z-sqs-queue-url-addressing-inverts-invalidaddress-and-queuedoesnotexist.md`, which carries the SendMessage step's key but not this SendMessageBatch step's: the batch operation is accepted outright, a different defect from the SendMessage wording.
Fix: SendMessageBatch's request validation in the sqs service crate — reject the whole request with UnsupportedOperation when any entry's MessageSystemAttributes value carries StringListValues (or BinaryListValues), before any entry is enqueued.
Traces: sqs-message-system-attribute-list-values#task#4.

Cause 2 of 3 — the message accepted by Cause 1 is then delivered by ReceiveMessage.
AWS: recorded behavior only: because the batch of Cause 1 is refused, nothing is enqueued and the ReceiveMessage that follows returns only the messages that were legitimately sent — the recording carries exactly one message (the scalar-valued AWSTraceHeader send), with its Body, MD5OfBody, MessageId, ReceiptHandle and Attributes.AWSTraceHeader.
Emulator: ReceiveMessage returns an EXTRA message — the one the refused batch wrongly enqueued (replay reports `$.Messages[0]: extra`), with the batch entry's Body and its AWSTraceHeader attribute.
Why: queue contents diverge from AWS after any batch AWS would have rejected: a consumer receives a message that does not exist on AWS, so a drain/count assertion on the queue disagrees. Follow-on of Cause 1 — closing Cause 1 restores this step, but it must be re-replayed to confirm.
Fix: no separate fix expected; SendMessageBatch validation (Cause 1).
Traces: sqs-message-system-attribute-list-values#task#6.

Cause 3 of 3 — a FIFO batch entry with no MessageGroupId is refused with the wrong error class and query-error code.
AWS: Smithy: SendMessageBatch's input entry carries MessageGroupId as an optional member (it is required only by FIFO semantics, not by a @required trait), so the refusal is a value-level one, not a missing-parameter one. Recorded behavior: a SendMessageBatch against a FIFO queue in which an entry omits MessageGroupId is refused with HTTP 400, `__type` `com.amazon.coral.service#InvalidParameterValueException` and header `x-amzn-query-error: InvalidParameterValue;Sender` — the whole batch is refused, and the status and message text already match.
Emulator: refuses with HTTP 400 but classifies it as `com.amazon.coral.service#MissingRequiredParameterException` with header `x-amzn-query-error: MissingParameter;Sender`.
Why: the error CLASS is what SDKs and retry/branching logic switch on: a client catching InvalidParameterValue (or inspecting `x-amzn-query-error`) for a FIFO grouping fault sees MissingParameter instead and takes the wrong branch, even though the HTTP status and message agree.
Fix: SendMessageBatch's FIFO entry validation in the sqs service crate — raise the InvalidParameterValue class (query-error `InvalidParameterValue;Sender`) for a missing MessageGroupId on a FIFO queue rather than the missing-parameter class.
Traces: sqs-fifo-batch-entry-missing-group-id-refuses-the-batch#task#2 (and #task#3).

## Evidence
Replay of trace_set simparity-wire-aws-v1 (emulator up):

Cause 1 — sqs-message-system-attribute-list-values#task#4 SendMessageBatch:
  expected status 400, got 200
  $.__type: expected 'com.amazonaws.sqs#UnsupportedOperation', got None
  $.message: expected 'Message attribute list values in SendMessageBatch operation are not supported.', got None
  $headers.x-amzn-query-error: expected 'AWS.SimpleQueueService.UnsupportedOperation;Sender', got None

Cause 2 — sqs-message-system-attribute-list-values#task#6 ReceiveMessage:
  status 200 both; $.Messages[0]: extra
  expected the scalar-trace message only {'Attributes': {'AWSTraceHeader': 'Root=...;Parent=...;Sampled=0'}, 'Body': 'trace scalar only', 'MD5OfBody': ..., 'MessageId': ..., 'ReceiptHandle': '<shaped-not-asserted>'}
  got an additional message with Body 'batch trace scalar' — the entry the refused batch wrongly enqueued

Cause 3 — sqs-fifo-batch-entry-missing-group-id-refuses-the-batch#task#2 (also #task#3) SendMessageBatch:
  status 400 both
  $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.service#MissingRequiredParameterException'
  $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'MissingParameter;Sender'

Smithy model (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json):
  MessageSystemAttributeValue$StringListValues — doc: "Not implemented. Reserved for future use."
  SendMessageBatch errors include UnsupportedOperation {awsQueryError AWS.SimpleQueueService.UnsupportedOperation, httpResponseCode 400}
  SendMessageBatchRequestEntry's MessageGroupId is not @required — the FIFO rule is a value-level constraint

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture sqs-message-system-attribute-list-values to step task#4 — SendMessageBatch with an entry whose MessageSystemAttributes value sets StringListValues. Observe HTTP 200 instead of 400 UnsupportedOperation ('Message attribute list values in SendMessageBatch operation are not supported.').
4. Cause 2: continue that fixture to task#6 — ReceiveMessage returns the extra message the refused batch enqueued, where the recording has only the scalar-attribute message.
5. Cause 3: replay fixture sqs-fifo-batch-entry-missing-group-id-refuses-the-batch, step task#2 — SendMessageBatch to a FIFO queue with an entry lacking MessageGroupId. The refusal is 400 but carries __type MissingRequiredParameterException / x-amzn-query-error 'MissingParameter;Sender' instead of InvalidParameterValueException / 'InvalidParameterValue;Sender'.
