Issue-Source: trace-sweep-divergence
Issue-Trace: acknowledge-dead-letter-queue-records-entry-bounds-refused
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acknowledge-dead-letter-queue-records-entry-bounds-refused acknowledge-dead-letter-queue-records-unknown-queue-not-found acknowledge-dead-letter-records-receipt-handle-length-bounds queue-record-operations-report-unknown-receipt-handles-per-entry acknowledge-dead-letter-queue-records-entry-count-bound acknowledge-dead-letter-records-entry-count-bounds acknowledge-queue-records-entry-count-outside-one-to-ten-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|2xx->2xx|$.Failed[*].ErrorCode
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|2xx->2xx|$.Failed[*]
Issue-Key: kinesis|AcknowledgeQueueRecords|2xx->2xx|$.Failed[*].ErrorCode
Issue-Key: kinesis|AcknowledgeQueueRecords|2xx->2xx|$.Failed[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# Acknowledge queue record batch entries report ResourceNotFoundException instead of InvalidArgumentException for an unissued receipt handle

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeQueueRecords

## Description
This issue bundles 5 net-new root causes, all in the per-entry failure classification of the two acknowledgement operations of the Kinesis queue feature (AcknowledgeQueueRecords and AcknowledgeDeadLetterQueueRecords). In every one of them the HTTP status (200) and the batch envelope are right, but each entry the emulator puts under Failed carries ErrorCode "ResourceNotFoundException" and an emulator-authored ErrorMessage where AWS reports ErrorCode "InvalidArgumentException" and one of its own fixed sentences.

Shared model evidence (smithy_query, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): AcknowledgeQueueRecords/AcknowledgeDeadLetterQueueRecords take QueueARN (required, @length 1..2048, pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$) and Entries (required, @length 1..10), and return required Successful and Failed lists, i.e. the API is shaped around per-entry reporting inside a 200. Shape AcknowledgeQueueRecordsErrorEntry.ErrorCode doc: "A code identifying the type of failure. One of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or InternalFailureException" — so InvalidArgumentException is a modelled per-entry code and the emulator is choosing the wrong one of the four. The message texts themselves are recorded behavior only (the model declares no message text), and in the recordings they are entirely fixed sentences with ONE exception noted in cause 5.

Emulator behavior common to all five causes: ErrorCode "ResourceNotFoundException", ErrorMessage "The receipt handle is not one this queue issued for a record it is tracking." — a sentence AWS never emits, on an error class (resource-not-found) that for a batch entry means the queue itself is gone.

Why (common): a client that branches on a batch entry's ErrorCode sees a resource-not-found class and concludes the queue/record no longer exists, so it aborts or retries the whole batch instead of discarding just that entry; a client or harness that matches AWS's sentence never matches. The emulator also leaks its internal bookkeeping wording into a user-facing message.

Fix (common): the handle-lookup branch of the AcknowledgeQueueRecords and AcknowledgeDeadLetterQueueRecords handlers that constructs the error entry — it must emit ErrorCode InvalidArgumentException and the path-appropriate AWS sentence instead of a not-found classification.

Cause 1 of 5: AcknowledgeDeadLetterQueueRecords, a batch of ten receipt handles the queue never issued.
  AWS:      200; every entry under Failed as ErrorCode "InvalidArgumentException", ErrorMessage "The receipt handle is not valid." (whole message fixed text, no variable part).
  Emulator: 200, but all ten entries carry ErrorCode "ResourceNotFoundException" and "The receipt handle is not one this queue issued for a record it is tracking."
  Traces:   acknowledge-dead-letter-queue-records-entry-bounds-refused#task#5 (cluster of 1).

Cause 2 of 5: AcknowledgeDeadLetterQueueRecords, the single-entry form of the same refusal.
  AWS:      200, one Failed entry, InvalidArgumentException / "The receipt handle is not valid."
  Emulator: ResourceNotFoundException / "The receipt handle is not one this queue issued for a record it is tracking."
  Traces:   acknowledge-dead-letter-queue-records-entry-bounds-refused#task#8 (cluster of 4: also acknowledge-dead-letter-queue-records-unknown-queue-not-found#task#5, acknowledge-dead-letter-records-receipt-handle-length-bounds#task#5, queue-record-operations-report-unknown-receipt-handles-per-entry#task#6).

Cause 3 of 5: AcknowledgeDeadLetterQueueRecords at the lower/upper entry-count edge — the whole Failed list is rebuilt wrongly, so the comparison reports the entries as structurally absent rather than merely re-worded.
  AWS:      200 with Failed = [{ReceiptHandle: <handle from the request>, ErrorCode: "InvalidArgumentException", ErrorMessage: "The receipt handle is not valid."}, ...] — ReceiptHandle is echoed from the request entry, the code and message are fixed.
  Emulator: 200 with the same ReceiptHandle echoed, but ErrorCode "ResourceNotFoundException" and the emulator sentence, for every entry in the batch.
  Traces:   acknowledge-dead-letter-queue-records-entry-count-bound#task#5 (cluster of 2: also acknowledge-dead-letter-records-entry-count-bounds#task#5).

Cause 4 of 5: AcknowledgeQueueRecords (the live, non-dead-letter path) uses a DIFFERENT fixed sentence on AWS, and the emulator collapses both paths onto one message.
  AWS:      200; each Failed entry is ErrorCode "InvalidArgumentException" with ErrorMessage "The input receipt handle is invalid." — note this is the live path's wording, distinct from the dead-letter path's "The receipt handle is not valid." Both are entirely fixed text.
  Emulator: ResourceNotFoundException / "The receipt handle is not one this queue issued for a record it is tracking." on both paths, so the live/dead-letter distinction AWS makes in the message is lost as well as the code.
  Traces:   acknowledge-queue-records-entry-count-outside-one-to-ten-refused#task#5 (cluster of 1).

Cause 5 of 5: AcknowledgeQueueRecords with a syntactically-well-formed but never-issued handle gets a THIRD AWS sentence, the only one in this bundle with a variable part.
  AWS:      200; Failed entry ErrorCode "InvalidArgumentException", ErrorMessage 'The input receipt handle "<receipt-handle>" is not a valid receipt handle.' — the fixed text is 'The input receipt handle "' ... '" is not a valid receipt handle.' and the single variable part is the receipt handle string taken verbatim from the request entry (in this recording the base64 token bm90LWEtcmVjZWlwdC1oYW5kbGU=, which is this run's request value, not part of the requirement).
  Emulator: ResourceNotFoundException / "The receipt handle is not one this queue issued for a record it is tracking." — the handle is not interpolated at all.
  Traces:   queue-record-operations-report-unknown-receipt-handles-per-entry#task#8 (cluster of 1).

Not covered by an open issue carrying these replay keys. The open behavioral issue 20261217T031006Z-kinesis-queues-7-causes-in-the-queue-dead.md describes the same classification fault for the acknowledgement handlers under its Cause 1, but it was filed from the behavioral corpus (Issue-Corpus: simparity-behavioral-aws-v1) and carries no wire fixture/step binding, so none of these five wire clusters is exercised by its replay pointer; it also does not record the three distinct AWS message variants separated above.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, 134 fixtures, 1061 steps, 937 passed, 124 mismatched, score 88.3%). All five clusters are verdict "mismatch" with expected_status 200 / actual_status 200 — only the per-entry ErrorCode/ErrorMessage diverge.

Cause 1 — fixture acknowledge-dead-letter-queue-records-entry-bounds-refused step task#5, divergence key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=200->200|keys=$.Failed[0].ErrorCode,$.Failed[0].ErrorMessage,...,$.Failed[9].ErrorMessage:
  $.Failed[0..9].ErrorCode   expected 'InvalidArgumentException', got 'ResourceNotFoundException'
  $.Failed[0..9].ErrorMessage expected 'The receipt handle is not valid.', got 'The receipt handle is not one this queue issued for a record it is tracking.'

Cause 2 — fixture acknowledge-dead-letter-queue-records-entry-bounds-refused step task#8, key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=200->200|keys=$.Failed[0].ErrorCode,$.Failed[0].ErrorMessage; same expected/actual pair on the single entry; 3 further members in the cluster.

Cause 3 — fixture acknowledge-dead-letter-queue-records-entry-count-bound step task#5, key ...|keys=$.Failed[0],...,$.Failed[9]:
  $.Failed[0] expected {'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.', 'ReceiptHandle': 'never-issued-handle-00'}
              got      {'ReceiptHandle': 'never-issued-handle-00', 'ErrorCode': 'ResourceNotFoundException', 'ErrorMessage': 'The receipt handle is not one this queue issued for a record it is tracking.'}
  (identically for never-issued-handle-01..09; the handle names are this recording's request values.)

Cause 4 — fixture acknowledge-queue-records-entry-count-outside-one-to-ten-refused step task#5, key service=kinesis|AcknowledgeQueueRecords|status=200->200:
  $.Failed[0..9].ErrorCode   expected 'InvalidArgumentException', got 'ResourceNotFoundException'
  $.Failed[0..9].ErrorMessage expected 'The input receipt handle is invalid.', got 'The receipt handle is not one this queue issued for a record it is tracking.'

Cause 5 — fixture queue-record-operations-report-unknown-receipt-handles-per-entry step task#8, key service=kinesis|AcknowledgeQueueRecords|status=200->200|keys=$.Failed[0].ErrorCode,$.Failed[0].ErrorMessage:
  $.Failed[0].ErrorCode    expected 'InvalidArgumentException', got 'ResourceNotFoundException'
  $.Failed[0].ErrorMessage expected 'The input receipt handle "bm90LWEtcmVjZWlwdC1oYW5kbGU=" is not a valid receipt handle.', got 'The receipt handle is not one this queue issued for a record it is tracking.'

Model evidence: smithy_query query=operation operation=AcknowledgeQueueRecords,RestoreDeadLetterQueueRecords — Entries @length 1..10, output Successful+Failed both required; query=shape shape=AcknowledgeQueueRecordsErrorEntry — ErrorCode required with the four-code doc quoted above; InvalidArgumentException and ResourceNotFoundException are both modelled client errors of these operations (httpError 400, defaulted).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Create a stream and a queue on it, wait ACTIVE.
3. Cause 1/2/3: call AcknowledgeDeadLetterQueueRecords on that queue with 1 and with 10 receipt handles the queue never issued. Expect HTTP 200 with every entry under Failed as ErrorCode 'InvalidArgumentException' / ErrorMessage 'The receipt handle is not valid.'; observe ErrorCode 'ResourceNotFoundException' and 'The receipt handle is not one this queue issued for a record it is tracking.'
4. Cause 4: call AcknowledgeQueueRecords with never-issued handles. Expect 'InvalidArgumentException' / 'The input receipt handle is invalid.'
5. Cause 5: call AcknowledgeQueueRecords with one well-formed base64 handle the queue never issued. Expect 'InvalidArgumentException' / 'The input receipt handle "<that handle>" is not a valid receipt handle.' with the handle interpolated.
6. Equivalently replay fixtures acknowledge-dead-letter-queue-records-entry-bounds-refused (task#5, task#8), acknowledge-dead-letter-queue-records-entry-count-bound (task#5), acknowledge-queue-records-entry-count-outside-one-to-ten-refused (task#5) and queue-record-operations-report-unknown-receipt-handles-per-entry (task#8).
