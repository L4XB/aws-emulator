Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.standard-queue-batch-entry-group-id-over-128-characters-rejected sqs.standard-queue-batch-entry-malformed-group-id-rejected sqs.standard-queue-batch-message-group-id-over-128-characters-fails-alone-rejected sqs.send-message-batch-deduplication-id-entry-on-a-standard-queue-rejected sqs.standard-queue-batch-entry-deduplication-id-rejected sqs.standard-queue-batch-entry-with-deduplication-id-fails-alone-rejected sqs.standard-queue-batch-entry-with-deduplication-id-rejected sqs.number-attribute-outside-its-magnitude-range-rejected sqs.fifo-send-with-empty-message-group-id-rejected sqs.standard-queue-ignores-the-receive-attempt-id-a-fifo-queue-replays
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.standard-queue-batch-entry-group-id-over-128-characters-rejected|run#10|AssertionError|assert failures == want, f"the 129-character entry must fail alone as {want!r}, got {failures!r}"
Issue-Key: sqs.standard-queue-batch-entry-malformed-group-id-rejected|run#8|AssertionError|assert got == ("InvalidParameterValue", _ENTRY_REFUSAL), (
Issue-Key: sqs.standard-queue-batch-message-group-id-over-128-characters-fails-alone-rejected|run#10|AssertionError|assert failed == want_failed, (
Issue-Key: sqs|SendMessageBatch|InvalidParameterValue
Issue-Key: sqs.number-attribute-outside-its-magnitude-range-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected SendMessage to be refused, but it was accepted: {result!r}")
Issue-Key: sqs.fifo-send-with-empty-message-group-id-rejected|run#6|AssertionError|assert got == ("MissingParameter", _MISSING_GROUP), f"empty group id refusal was {got!r}"
Issue-Key: sqs|ReceiveMessage|InvalidParameterValue
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# sqs: 5 causes in SendMessageBatch entry validation and message/receive attribute validation

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessageBatch

## Description
Five net-new root causes in the SQS data-plane validation surface, all grounded in failing behavioral checks of the `sqs` suite. They are independent and each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

--- Cause 1 of 5: SendMessageBatch per-entry refusal Message is rendered with SendMessage's single-send template ---
AWS: Smithy: SendMessageBatch answers 200 with `Successful` and `Failed`; a per-entry fault is a BatchResultErrorEntry {Id (required), SenderFault (required), Code (required), Message} whose Message is documented as "A message explaining why the action failed on this entry". For an entry whose MessageGroupId breaks the charset/length rule, the recorded per-entry Message is the bare rule only: fixed text "MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length" — no "Value <v> for parameter <p> is invalid. Reason: " prefix and NO trailing period. Code is InvalidParameterValue and SenderFault is true (both of which the emulator already gets right). The single-send (SendMessage) refusal is the one that carries the prefix and the period; the batch entry must not.
Emulator: puts the single-send text in BatchResultErrorEntry.Message, e.g. "Value <group-id> for parameter MessageGroupId is invalid. Reason: MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length." — the request's group-id value and the parameter name are interpolated in and a period is appended. Observed for a malformed group id ("shard 4") and for a 129-character group id, both in a batch where the sibling entry succeeds.
Why: a batch failure is reported inside a 200 response, so Message is the only diagnosis the caller has for that entry. A client that matches the entry explanation (or renders it to an operator) sees text that never occurs on AWS's batch path, and a sender that echoes the entry message into its own API surface leaks the submitted value, which AWS deliberately omits from the entry form.
Fix: the SendMessageBatch entry-validation path's serializer for BatchResultErrorEntry.Message — it must emit the bare rule sentence for the entry form rather than reusing the SendMessage refusal formatter.
Traces: sqs.standard-queue-batch-entry-group-id-over-128-characters-rejected, sqs.standard-queue-batch-entry-malformed-group-id-rejected, sqs.standard-queue-batch-message-group-id-over-128-characters-fails-alone-rejected.

--- Cause 2 of 5: a MessageDeduplicationId on a standard-queue batch entry rejects the WHOLE batch instead of failing that entry alone ---
AWS: Smithy: SendMessageBatch output members Successful and Failed are both required, and the modelled top-level errors are the batch-level faults only (EmptyBatchRequest, TooManyEntriesInBatchRequest, BatchEntryIdsNotDistinct, InvalidBatchEntryId, BatchRequestTooLong, addressing/auth/KMS). A per-entry parameter that is wrong for the queue type is NOT one of them: the recorded behavior is 200, the offending entry in `Failed` with Code InvalidParameterValue, SenderFault true, and Message "The request include parameter that is not valid for this queue type" (fixed text; nothing variable), while every sibling entry in the same batch is accepted and appears in `Successful`.
Emulator: refuses the entire call with a top-level 400 InvalidParameterValue, message "Value <dedup-id> for parameter MessageDeduplicationId is invalid. Reason: The request include parameter that is not valid for this queue type." Nothing is enqueued, including the legitimate sibling entries. Three checks never get past the raised ClientError, and the fourth observes the whole-batch refusal where a per-entry failure was required.
Why: partial-batch semantics are the contract of SendMessageBatch. A client that submits one bad entry among good ones loses the good ones and sees a top-level exception instead of a Failed list, so it has no way to retry only the offending entry; batch senders built on AWS's semantics silently drop messages.
Fix: the SendMessageBatch handler's per-entry validation — queue-type parameter checks (MessageDeduplicationId/MessageGroupId on a standard queue) must be evaluated per entry and reported in `Failed`, not raised as a request-level error.
Traces: sqs.send-message-batch-deduplication-id-entry-on-a-standard-queue-rejected, sqs.standard-queue-batch-entry-deduplication-id-rejected, sqs.standard-queue-batch-entry-with-deduplication-id-fails-alone-rejected, sqs.standard-queue-batch-entry-with-deduplication-id-rejected.

--- Cause 3 of 5: a Number message attribute outside the legal magnitude range is accepted ---
AWS: Smithy: SendMessage.MessageAttributes -> MessageBodyAttributeMap of MessageAttributeValue, whose required DataType documents the logical types String, Number and Binary and states that for Number you must use StringValue; the developer guide (sqs-message-metadata) bounds a Number attribute's magnitude to [10^-128, 10^126). The recorded refusal is 400 InvalidParameterValue with message "Message (user) attribute '<attribute-name>' number value [<value>] must be between 10^-128 and 10^126." — fixed text "Message (user) attribute '", "' number value [", "] must be between 10^-128 and 10^126.", with the attribute name and the value taken verbatim from the request. Nothing is enqueued. The nearest legal neighbours (9.9E125, -9.9E125, 1E-128, -1E-128) are accepted and read back in positional notation.
Emulator: accepts every out-of-range magnitude — 1E126, -1E126, 1E-129 and -1E-129 all answer 200 with a MessageId and MD5OfMessageAttributes, so the message is enqueued.
Why: a producer that relies on SQS to reject an out-of-range numeric attribute ships it, and consumers that parse the attribute as a bounded number read a value AWS would never have delivered; the error class the producer tests for never appears.
Fix: the SendMessage handler's MessageAttributes validation — add the magnitude range check for DataType Number (and the identical check on the SendMessageBatch entry path), emitting the message above.
Traces: sqs.number-attribute-outside-its-magnitude-range-rejected.

--- Cause 4 of 5: an EMPTY MessageGroupId on a FIFO queue is reported as a malformed value instead of a missing parameter ---
AWS: Smithy: SendMessage.MessageGroupId is an optional String member whose requiredness is conditional on the queue being FIFO, so the absence case is a service-side check, not a model constraint. The recorded refusal for MessageGroupId="" is code MissingParameter with message "The request must contain the parameter MessageGroupId." — entirely fixed text, no variable part: an empty string is treated as the parameter not having been supplied.
Emulator: answers InvalidParameterValue with "Value  for parameter MessageGroupId is invalid. Reason: MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length." — it routes the empty string through the charset/length validator (and interpolates an empty value into the message), so both the error code and the message are the wrong class.
Why: clients branch on the error code. A sender that handles MissingParameter by filling in a group id sees an InvalidParameterValue it classifies as a malformed-value fault and does not retry, and the message tells it to fix a charset problem in a value it never set.
Fix: the SendMessage handler's FIFO parameter validation — an absent OR empty MessageGroupId must take the missing-parameter branch (MissingParameter) before the charset/length branch is reached.
Traces: sqs.fifo-send-with-empty-message-group-id-rejected.

--- Cause 5 of 5: ReceiveRequestAttemptId is validated on a STANDARD queue, where AWS ignores it ---
AWS: Smithy: ReceiveMessage.ReceiveRequestAttemptId is a plain optional String member with no length or pattern constraint in the model; its documented meaning applies to FIFO queues only. Recorded behavior: on a standard queue the token is ignored — it is neither used to replay a batch nor validated, so even a 129-character token answers 200 (with no messages when all are in flight). The same 129-character token on a FIFO twin IS refused, 400 InvalidParameterValue, "Value <token> for parameter ReceiveRequestAttemptId is invalid. Reason: ReceiveRequestAttemptId can only include alphanumeric and punctuation characters. 1 to 128 in length." (fixed text with the request's token interpolated).
Emulator: applies the FIFO charset/length validation on a standard queue too and raises InvalidParameterValue with that message for the 129-character token, so the standard-queue leg of the check dies on an exception.
Why: a client that passes one receive-attempt token to both standard and FIFO queues (common in shared polling code) is refused on the standard queue where AWS answers normally, turning a successful poll into a hard client error.
Fix: the ReceiveMessage handler's parameter validation — gate the ReceiveRequestAttemptId charset/length check (and its replay bookkeeping) on the queue being FIFO, and ignore the member entirely for standard queues.
Traces: sqs.standard-queue-ignores-the-receive-attempt-id-a-fifo-queue-replays.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): 1869/2071 passed; service heading `### sqs`. None of the eleven checks below is marked ALREADY FILED or OWNED.

Cause 1 — wrong per-entry Message text:
  [mismatch] sqs.standard-queue-batch-entry-malformed-group-id-rejected
    expected ('InvalidParameterValue', 'MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length')
    got      ('InvalidParameterValue', 'Value shard 4 for parameter MessageGroupId is invalid. Reason: MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length.')
  [mismatch] sqs.standard-queue-batch-entry-group-id-over-128-characters-rejected
    expected Failed == [('overlimit', 'InvalidParameterValue', 'MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length', True)]
    got      [('overlimit', 'InvalidParameterValue', 'Value tenant/qqq…z for parameter MessageGroupId is invalid. Reason: MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length.', True)]
  [mismatch] sqs.standard-queue-batch-message-group-id-over-128-characters-fails-alone-rejected — same divergence, 129-character group id.
  (The group-id values quoted are this run's fixtures; the requirement is the template, not these strings.)

Cause 2 — whole-batch rejection:
  [error] sqs.send-message-batch-deduplication-id-entry-on-a-standard-queue-rejected
    botocore ClientError (InvalidParameterValue) calling SendMessageBatch: "Value tok-8e0b1f9d for parameter MessageDeduplicationId is invalid. Reason: The request include parameter that is not valid for this queue type."
  [error] sqs.standard-queue-batch-entry-deduplication-id-rejected — same, value invoice-0091.
  [error] sqs.standard-queue-batch-entry-with-deduplication-id-rejected — same, value order-7731-attempt-1.
  [mismatch] sqs.standard-queue-batch-entry-with-deduplication-id-fails-alone-rejected
    "SendMessageBatch was refused as a whole instead of per entry: {'Message': 'Value only-fifo-queues-take-this for parameter MessageDeduplicationId is invalid. Reason: The request include parameter that is not valid for this queue type.', 'Code': 'InvalidParameterValue', 'QueryErrorCode': 'InvalidParameterValueException', 'Type': 'Sender'}"
    required: 200 with that entry in Failed, Code InvalidParameterValue, SenderFault true, Message "The request include parameter that is not valid for this queue type".

Cause 3 — range check missing:
  [mismatch] sqs.number-attribute-outside-its-magnitude-range-rejected
    "expected SendMessage to be refused, but it was accepted: {'MD5OfMessageBody': …, 'MessageId': …, 'ResponseMetadata': {'HTTPStatusCode': 200, …}}"
    required per refused value v in (1E126, -1E126, 1E-129, -1E-129): ('InvalidParameterValue', "Message (user) attribute 'amount' number value [v] must be between 10^-128 and 10^126."), while 9.9E125 / -9.9E125 / 1E-128 / -1E-128 stay accepted.

Cause 4 — wrong error class for an empty group id:
  [mismatch] sqs.fifo-send-with-empty-message-group-id-rejected
    expected ('MissingParameter', 'The request must contain the parameter MessageGroupId.')
    got      ('InvalidParameterValue', 'Value  for parameter MessageGroupId is invalid. Reason: MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length.')

Cause 5 — FIFO-only validation applied to a standard queue:
  [error] sqs.standard-queue-ignores-the-receive-attempt-id-a-fifo-queue-replays
    botocore ClientError (InvalidParameterValue) calling ReceiveMessage on the STANDARD queue: "Value tttt…t (129 chars) for parameter ReceiveRequestAttemptId is invalid. Reason: ReceiveRequestAttemptId can only include alphanumeric and punctuation characters. 1 to 128 in length."
    required: 200 (no Messages, both messages in flight) on the standard queue; the identical refusal only on the FIFO twin.

No part of any required message is a per-run value: request ids, hosts, ports and timestamps appear nowhere in them. The attribute names, group ids and tokens quoted are the request's own values filling the template.

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Replay the behavioral suite (simparity-behavioral-aws-v1) and look at the `### sqs` section.
3. Cause 1 — re-replay sqs.standard-queue-batch-entry-malformed-group-id-rejected, sqs.standard-queue-batch-entry-group-id-over-128-characters-rejected and sqs.standard-queue-batch-message-group-id-over-128-characters-fails-alone-rejected: SendMessageBatch to a STANDARD queue with one entry carrying a malformed (space-bearing) MessageGroupId, or one 129 characters long, and one valid sibling entry. Expect 200, the sibling in Successful, and the offending entry in Failed with Code InvalidParameterValue, SenderFault true and Message exactly "MessageGroupId can only include alphanumeric and punctuation characters. 1 to 128 in length" (no value/parameter prefix, no trailing period).
4. Cause 2 — re-replay the four dedup-id checks: SendMessageBatch to a STANDARD queue with one entry carrying MessageDeduplicationId and one valid sibling. Expect 200, the sibling in Successful, the dedup entry in Failed with Message "The request include parameter that is not valid for this queue type" — not a top-level 400 InvalidParameterValue.
5. Cause 3 — re-replay sqs.number-attribute-outside-its-magnitude-range-rejected: SendMessage with MessageAttributes {"amount": {DataType: "Number", StringValue: "1E126"}} (then -1E126, 1E-129, -1E-129). Each must be refused 400 InvalidParameterValue with "Message (user) attribute 'amount' number value [<the value sent>] must be between 10^-128 and 10^126." and nothing enqueued; 9.9E125, -9.9E125, 1E-128 and -1E-128 must still be accepted and read back in positional notation.
6. Cause 4 — re-replay sqs.fifo-send-with-empty-message-group-id-rejected: SendMessage to a .fifo queue with MessageGroupId="". Expect code MissingParameter and message "The request must contain the parameter MessageGroupId."
7. Cause 5 — re-replay sqs.standard-queue-ignores-the-receive-attempt-id-a-fifo-queue-replays: ReceiveMessage on a STANDARD queue with a 129-character ReceiveRequestAttemptId must answer 200 and ignore the token; the same token on a FIFO queue must still be refused with the ReceiveRequestAttemptId charset/length message.
