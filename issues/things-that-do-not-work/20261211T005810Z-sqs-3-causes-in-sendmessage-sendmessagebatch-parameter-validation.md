Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.standard-queue-message-group-id-validated sqs.fifo-token-ids-limited-to-128-printable-characters-rejected sqs.send-message-batch-every-entry-invalid-answers-with-all-failed-rejected
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.standard-queue-message-group-id-validated|_error#6|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: sqs.fifo-token-ids-limited-to-128-printable-characters-rejected|run#5|AssertionError|assert (err.get("Code"), err.get("Message")) == (
Issue-Key: sqs.send-message-batch-every-entry-invalid-answers-with-all-failed-rejected|run#11|AssertionError|assert rows.get(eid) == row, f"entry {eid!r}: Failed row {rows.get(eid)!r}, expected {row!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 90ee453a5a6f9092a083fef9794b943e0992df05

# sqs: 3 causes in SendMessage/SendMessageBatch parameter validation — MessageGroupId unvalidated on standard queues, an explicit empty MessageDeduplicationId read as absent, and a non-AWS DelaySeconds message in a Failed batch row

> _Note: this issue was identified against the code base at commit `90ee453a5a6f9092a083fef9794b943e0992df05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
THREE net-new root causes, grounded in the three failing checks under the `### sqs` heading of this replay that are marked neither ALREADY FILED nor OWNED (every other failure under that heading IS owned and was skipped). All three live in SQS's send-path parameter validation, which is why they are bundled under one service; a fixer must close all three before submitting.

=== Cause 1 of 3: SendMessage on a STANDARD queue accepts a MessageGroupId outside the documented 1-128 alphanumeric/punctuation form, and enqueues the message ===

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) models SendMessageRequest.MessageGroupId as a plain `String` with no @length or @pattern trait, so the rule is in its documentation, which the model carries verbatim: "MessageGroupId is an attribute used in Amazon SQS FIFO (First-In-First-Out) and standard queues … In standard queues, using MessageGroupId enables fair queues" and "The length of MessageGroupId is 128 characters. Valid values: alphanumeric characters and punctuation (!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~)." The rule therefore applies on a standard queue exactly as it does on a FIFO one. Recorded behavior: a SendMessage to a standard queue whose MessageGroupId is outside that form is REFUSED with HTTP 400, error code `InvalidParameterValue`, SenderFault, and the message template `Value <MessageGroupId> for parameter MessageGroupId is invalid. Reason: MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length.` — the text outside `<MessageGroupId>` is fixed exactly as quoted, and `<MessageGroupId>` is the value taken verbatim from the request (for the empty id it renders as nothing, giving `Value  for parameter …`). An id of exactly 128 characters and an all-punctuation id are ACCEPTED and come back verbatim as the message's MessageGroupId system attribute, and nothing refused is ever enqueued.

Emulator: no validation runs on a standard queue at all. SendMessage with a 129-character MessageGroupId answers HTTP 200 carrying MD5OfMessageBody and a MessageId (content-type application/x-amz-json-1.0), and the refused body is enqueued — so the two later rows of the same rule (the empty id and an id containing a space) are not even reached.

Why: a client that uses MessageGroupId on a standard queue to get fair queues per tenant is told its tenant tag was accepted when AWS would have refused it. The tag is then unusable as an identity — nothing guarantees the value a consumer reads back is one AWS would have stored — and a producer that relies on the refusal to catch a malformed tenant id (an un-truncated identifier, a value with embedded whitespace) silently publishes poisoned messages instead of failing fast.

Fix: SendMessage's input validation in the sqs service crate — the MessageGroupId token validation that exists today for FIFO queues must also run for standard queues, ahead of any enqueue, and must refuse with the code and message template above.

Traces: sqs.standard-queue-message-group-id-validated.

=== Cause 2 of 3: an explicitly supplied EMPTY MessageDeduplicationId on a FIFO queue is diagnosed as "not provided" instead of as an invalid value ===

AWS: Smithy models SendMessageRequest.MessageDeduplicationId as a plain `String`; its documentation states "The maximum length of MessageDeduplicationId is 128 characters. MessageDeduplicationId can contain alphanumeric characters (a-z, A-Z, 0-9) and punctuation (!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~)", and separately that "If you don't provide a MessageDeduplicationId and the queue doesn't have ContentBasedDeduplication set, the action fails with an error". These are two DIFFERENT refusals: the content-based-deduplication complaint belongs to the member being ABSENT, while a member that is PRESENT but outside the documented form is an invalid value. Recorded behavior: a MessageDeduplicationId that is present and empty is refused with code `InvalidParameterValue` and the message template `Value <MessageDeduplicationId> for parameter MessageDeduplicationId is invalid. Reason: MessageDeduplicationId can only include alphanumeric and punctuation characters. 1 to 128 in length.` — fixed text exactly as quoted, with the request's value filling `<MessageDeduplicationId>` (empty here, so the sentence reads `Value  for parameter MessageDeduplicationId is invalid. …`).

Emulator: the code `InvalidParameterValue` matches but the message does not: the emulator answers `{'Message': 'The queue should either have ContentBasedDeduplication enabled or MessageDeduplicationId provided explicitly', 'Code': 'InvalidParameterValue', 'QueryErrorCode': 'InvalidParameterValueException', 'Type': 'Sender'}` — i.e. it treats an empty string as the member being absent and falls straight to the content-based-deduplication branch. The neighbouring rows of the same rule DO pass (a 129-character id and an id containing a space are both refused with AWS's wording), so the defect is isolated to the present-but-empty value.

Why: a client whose deduplication token comes out of its own data (a request id, a hash, a column) and arrives empty is told its QUEUE is misconfigured rather than that its VALUE is bad. It will chase ContentBasedDeduplication on the queue instead of fixing the token it sent, and a retry with the same empty token keeps producing the same misleading diagnosis.

Fix: SendMessage's validation in the sqs service crate — distinguish an absent MessageDeduplicationId from one that is present and empty, and validate the token's form (1..=128, alphanumeric or punctuation) BEFORE the content-based-deduplication fallback decides anything.

Traces: sqs.fifo-token-ids-limited-to-128-printable-characters-rejected.

=== Cause 3 of 3: the SendMessageBatch Failed row for an out-of-range DelaySeconds carries a message that is not AWS's sentence ===

AWS: Smithy documents SendMessageBatchRequestEntry.DelaySeconds as "The length of time, in seconds, for which a specific message is delayed. Valid values: 0 to 900." A batch whose every entry is invalid still answers HTTP 200 with Successful omitted and one BatchResultErrorEntry per entry under its own Id; for an entry whose DelaySeconds is out of range that row carries Code `InvalidParameterValue`, SenderFault `true`, and Message `Value <DelaySeconds> for parameter DelaySeconds is invalid. Reason: DelaySeconds must be >= 0 and <= 900.` — the text around it is fixed exactly as quoted (note the `Value … for parameter … is invalid. Reason: ` envelope and the closing period), and `<DelaySeconds>` is the value taken from that entry.

Emulator: the status, the all-failed shape, the Code and SenderFault all match; only the sentence diverges. The row comes back as `('InvalidParameterValue', 'DelaySeconds must be >= 0 and <= 900', True)` — the `Value <v> for parameter DelaySeconds is invalid. Reason: ` prefix and the trailing period are both missing, so the message names neither the parameter nor the rejected value. (The sibling row in the same batch, `EmptyValue` / `No Value Found for SendMessageBatchRequestEntry.1.MessageBody.`, matches, so the envelope is present elsewhere in the same handler.)

Why: a batch producer surfaces or logs the per-entry Message to tell an operator which field of which entry was rejected and with what value; AWS's sentence carries both, the emulator's carries neither. Clients that match the message text (or scrape the rejected value out of it) to build a retry of only the repairable entries cannot do so.

Fix: the per-entry validation of SendMessageBatch in the sqs service crate — build the DelaySeconds refusal with the same `Value <value> for parameter <name> is invalid. Reason: <reason>.` envelope the other InvalidParameterValue refusals use.

Traces: sqs.send-message-batch-every-entry-invalid-answers-with-all-failed-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 1878/2071 passed (90.7%), 158 mismatched, 35 errored, 0 skipped, bootstrap_signal false. Under `### sqs`, 23 checks failed; 20 are marked OWNED by open issues and were skipped, and the three below are not.

Cause 1 — MessageGroupId unvalidated on a standard queue:
[mismatch] sqs.standard-queue-message-group-id-validated
  File "check_sqs_standard_queue_message_group_id_validated.py", line 47, in run
  AssertionError: expected the call to be refused, but it succeeded: {'MD5OfMessageBody': 'ab72fbb6c9588c253dd9a94f52658959', 'MessageId': '1b1a06f7-46ae-473c-90ea-2eec1d999edd', 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.0', ...}}}
EXPECTED (AWS): SendMessage(QueueUrl=<standard queue>, MessageBody='refused-too-long', MessageGroupId='g'*129) refused HTTP 400 with Code 'InvalidParameterValue' and Message `Value ggg…g for parameter MessageGroupId is invalid. Reason: MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length.`; nothing enqueued. The same queue must ACCEPT MessageGroupId 'g'*128 and 'tenant:a/b-c_d.e!' and return them verbatim in the MessageGroupId system attribute (those two rows passed).
ACTUAL (emulator): HTTP 200 with a MessageId; the message is enqueued. The MessageId, MD5 and request id above are per-run values and are not part of the requirement.

Cause 2 — present-but-empty MessageDeduplicationId read as absent:
[mismatch] sqs.fifo-token-ids-limited-to-128-printable-characters-rejected
  File "check_sqs_fifo_token_ids_limited_to_128_printable_characters_rejected.py", line 56, in run
  AssertionError: MessageDeduplicationId of 0 chars '' answered {'Message': 'The queue should either have ContentBasedDeduplication enabled or MessageDeduplicationId provided explicitly', 'Code': 'InvalidParameterValue', 'QueryErrorCode': 'InvalidParameterValueException', 'Type': 'Sender'}
EXPECTED (AWS): on a FIFO queue created with Attributes {FifoQueue: 'true'} and ContentBasedDeduplication NOT set, SendMessage(MessageGroupId='g', MessageDeduplicationId='') refused with Code 'InvalidParameterValue' and Message `Value  for parameter MessageDeduplicationId is invalid. Reason: MessageDeduplicationId can only include alphanumeric and punctuation characters. 1 to 128 in length.`
ACTUAL (emulator): Code matches; the Message is the content-based-deduplication sentence, i.e. the empty value is treated as the member being absent. The preceding rows of the same loop — MessageGroupId 'g'*129, 'g g', and MessageDeduplicationId 'd'*129, 'd d' — were all refused with AWS's wording and passed.

Cause 3 — SendMessageBatch DelaySeconds message:
[mismatch] sqs.send-message-batch-every-entry-invalid-answers-with-all-failed-rejected
  File "check_sqs_send_message_batch_every_entry_invalid_answers_with_all_failed_rejected.py", line 84, in run
  AssertionError: entry 'too-late': Failed row ('InvalidParameterValue', 'DelaySeconds must be >= 0 and <= 900', True), expected ('InvalidParameterValue', 'Value 901 for parameter DelaySeconds is invalid. Reason: DelaySeconds must be >= 0 and <= 900.', True)
EXPECTED (AWS): SendMessageBatch with Entries [{Id:'blank', MessageBody:''}, {Id:'too-late', MessageBody:'refused-delayed', DelaySeconds:901}, {Id:'ctrl-char', MessageBody:'refused-\x07-bell'}] answers with Successful omitted and three Failed rows; the 'too-late' row is (Code 'InvalidParameterValue', Message `Value 901 for parameter DelaySeconds is invalid. Reason: DelaySeconds must be >= 0 and <= 900.`, SenderFault true) — 901 being the value from the entry.
ACTUAL (emulator): the row's Code and SenderFault match; the Message is the bare reason clause with no `Value <v> for parameter DelaySeconds is invalid. Reason: ` prefix and no closing period. The 'blank' row matched exactly ('EmptyValue', 'No Value Found for SendMessageBatchRequestEntry.1.MessageBody.', True), so the 'ctrl-char' row and the downstream legs (the three legal neighbours enqueuing exactly themselves, and the queue reporting 0 visible / 1 delayed) were not reached.

## Steps to Reproduce
Build and boot the emulator from this checkout, then re-replay the three check ids in trace_ids (report heading `sqs`). All three must pass; three distinct causes must be closed.

Cause 1 directly:
1. CreateQueue a STANDARD queue (no FifoQueue attribute).
2. SendMessage(QueueUrl=<url>, MessageBody='max-length', MessageGroupId='g'*128) and SendMessage(..., MessageBody='punctuation', MessageGroupId='tenant:a/b-c_d.e!') — both must be accepted.
3. SendMessage(..., MessageBody='refused-too-long', MessageGroupId='g'*129): expect HTTP 400 InvalidParameterValue with `Value <the 129-char value> for parameter MessageGroupId is invalid. Reason: MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length.`. Observed: HTTP 200 with a MessageId.
4. Repeat with MessageGroupId='' and MessageGroupId='tenant a' — both must be refused with the same code and the same template filled with that value.
5. ReceiveMessage with MessageSystemAttributeNames=['MessageGroupId'] until drained: the queue must hold exactly the two accepted bodies with their group ids verbatim, and nothing refused.

Cause 2 directly:
1. CreateQueue <name>.fifo with Attributes {FifoQueue:'true'} and no ContentBasedDeduplication.
2. SendMessage(QueueUrl=<url>, MessageBody='refused', MessageGroupId='g', MessageDeduplicationId=''): expect InvalidParameterValue with `Value  for parameter MessageDeduplicationId is invalid. Reason: MessageDeduplicationId can only include alphanumeric and punctuation characters. 1 to 128 in length.`. Observed: InvalidParameterValue with 'The queue should either have ContentBasedDeduplication enabled or MessageDeduplicationId provided explicitly'.
3. Omit MessageDeduplicationId entirely from the same call: THAT is the request the content-based-deduplication sentence belongs to, and it must keep answering it.
4. Confirm the neighbours still hold: MessageDeduplicationId 'd'*129 and 'd d' refused with the invalid-value template, 'd'*128 and the all-punctuation value accepted and returned verbatim.

Cause 3 directly:
1. CreateQueue a standard queue.
2. SendMessageBatch(QueueUrl=<url>, Entries=[{Id:'blank', MessageBody:''}, {Id:'too-late', MessageBody:'refused-delayed', DelaySeconds:901}, {Id:'ctrl-char', MessageBody:'refused-\x07-bell'}]).
3. Read the Failed row with Id 'too-late': expect Code 'InvalidParameterValue', SenderFault true and Message `Value 901 for parameter DelaySeconds is invalid. Reason: DelaySeconds must be >= 0 and <= 900.`. Observed: Message 'DelaySeconds must be >= 0 and <= 900'.
4. Also confirm the 'ctrl-char' row is (InvalidMessageContents, `Invalid binary character '#x7' was found in the message body, the set of allowed characters is #x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF].`, true) — unreached today — and that the legal neighbours (' ', DelaySeconds 900, 'accepted-\t-tab') all succeed, leaving the queue at 0 visible and 1 delayed message.
