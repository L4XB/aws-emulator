Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-queue-records-queue-arn-pattern-refused
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused kinesis-dead-letter-visibility-queue-arn-off-pattern-refused acknowledge-dead-letter-queue-records-entry-bounds-refused acknowledge-dead-letter-records-receipt-handle-length-bounds
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.message
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|4xx->4xx|$.message
Issue-Key: kinesis|AcknowledgeDeadLetterQueueRecords|4xx->4xx|$.message
Issue-Related: 20261218T190917Z-kinesis-queue-api-input-refusals-come-from-the-wrong.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: d97c545d0560bab5e1195e4e9486afa5adda4ba2

# Dead-letter and queue ARN and entry refusals still answer the wrong error family (4 causes)

> _Note: this issue was identified against the code base at commit `d97c545d0560bab5e1195e4e9486afa5adda4ba2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveQueueRecords

## Description
This issue bundles 4 net-new root causes that share one fault: for the kinesis queue / dead-letter-queue APIs, an input refusal is emitted by the WRONG validation layer, so the response's error code ($.__type) and its message template both come from the wrong family. Two causes run one way (a defect AWS reports in the generic pre-dispatch constraint pass as ValidationException is instead refused by the handler's own ARN parser as InvalidArgumentException) and two run the other way (a defect AWS reports at the handler's parameter layer as InvalidArgumentException is instead refused by the generic constraint pass as ValidationException). In all four the HTTP status 400 is correct; only the code and message diverge.

Shared model evidence (smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,AcknowledgeDeadLetterQueueRecords, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN is required on all four operations and targets the QueueARN string with @length 1..2048 and @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$ ; Entries is required with @length 1..10, and the acknowledge entry's ReceiptHandle targets ReceiptHandle (@length 1..1024). The modelled error set of every one of the four operations is AccessDeniedException / InternalFailureException / InvalidArgumentException / ResourceNotFoundException / ThrottlingException (plus the KMS* errors on ReceiveQueueRecords) — ValidationException appears in NONE of them, because it is the protocol-level constraint error AWS raises ahead of handler dispatch. That is exactly why ValidationException is the right answer for a modelled-constraint miss AWS polices generically and the wrong answer for a rule the handler owns. The concrete message texts below are recorded behavior only (no model trait states them).

Two message templates are in play and must not be swapped. (a) Generic constraint refusal: __type 'ValidationException', message "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must <constraint clause>" — the fixed text, with the camelCase wire member path (e.g. 'queueARN') and a constraint clause restating the modelled trait as its only variable parts; AWS does not interpolate the offending value. (b) Handler parameter refusal: __type 'InvalidArgumentException', message "Value for parameter <MemberName> is invalid. Reason: <reason clause>." — the fixed text, with the member named in API casing (QueueARN, Entries.ReceiptHandle) and a per-defect reason clause ('account ID must be 12 digits.', 'must have length less than or equal to 1024.') taken from the request and the modelled bound.

Why (common): $.__type is the field clients branch on, and SDK error-shape matching (botocore errorfactory, typed Java/Go exceptions) binds to it. A client that retries or reports differently for InvalidArgumentException than for ValidationException takes the wrong branch on every one of these inputs — and in causes 1 and 2 the emulator hands back a code that is not even in the operation's modelled error set in the position AWS uses it. The messages are equally unmatchable by text, and in cause 4 the emulator additionally echoes the caller's whole over-long (>1 KiB) receipt handle back, which AWS withholds.

Fix (common): the ordering and ownership of the two validation stages for the queue and dead-letter queue operations. The modelled @length/@pattern constraint pass must run on the request before the handler executes and emit ValidationException with template (a); rules the handler owns (ARN form beyond the loose pattern, per-entry parameter checks) must emit InvalidArgumentException with template (b). Today the queue handlers' own ARN parser pre-empts the constraint pass on ReceiveQueueRecords/UpdateQueueRecordsVisibility, while on UpdateDeadLetterQueueRecordsVisibility and AcknowledgeDeadLetterQueueRecords the constraint pass pre-empts the handler's parameter check. Hypothesis: the dividing line is per-operation in AWS rather than global, so the fix is in each operation's input-validation entry point, not in one shared toggle.

Cause 1 of 4: ReceiveQueueRecords with a QueueARN that violates the member's modelled @pattern (here an ARN whose resource segment does not start with 'queue/').
  AWS:      400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+" — fixed text plus the member path 'queueARN' and the pattern restated from the model; no value echoed. Smithy: ReceiveQueueRecords.QueueARN @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$, modelled errors exclude ValidationException. Message text: recorded behavior only.
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." — the handler's own ARN parser answered first, with the parameter-style template.
  Why:      the caller is told its argument is semantically invalid instead of that it failed a declared constraint, so a client branching on ValidationException for malformed input never matches.
  Fix:      run the QueueARN @pattern/@length constraint pass ahead of ReceiveQueueRecords' handler ARN parsing (the operation's input validation).
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 (cluster of 2: also #task#9).

Cause 2 of 4: UpdateQueueRecordsVisibility with a QueueARN that violates the same modelled @pattern.
  AWS:      400, 'ValidationException', "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+". Smithy: same QueueARN traits; modelled errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling only.
  Emulator: 400, 'InvalidArgumentException', "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
  Why:      same as cause 1; because ValidationException is not in this operation's modelled set precisely for being pre-dispatch, the swap also erases the layer distinction a client uses to tell a malformed request from a rejected argument.
  Fix:      the same constraint-pass ordering in UpdateQueueRecordsVisibility's input validation.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#8 (cluster of 2: also #task#9).

Cause 3 of 4: UpdateDeadLetterQueueRecordsVisibility with a QueueARN whose account segment is not 12 digits — the mirror-image swap.
  AWS:      400, __type 'InvalidArgumentException', message 'Value for parameter QueueARN is invalid. Reason: account ID must be 12 digits.' — fixed text with the member in API casing (QueueARN) and the reason clause naming the specific defect; no value echoed. Smithy: UpdateDeadLetterQueueRecordsVisibility.QueueARN required, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; InvalidArgumentException is modelled, ValidationException is not. Message text: recorded behavior only.
  Emulator: 400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+" — the generic constraint template, for a defect this operation reports from its handler.
  Why:      a client gets an unmodelled error class for this operation and loses the actionable reason ('account ID must be 12 digits') that tells it which ARN segment to correct.
  Fix:      UpdateDeadLetterQueueRecordsVisibility's input validation must classify the ARN defect itself and emit the parameter template, not defer to the generic @pattern pass.
  Traces:   kinesis-dead-letter-visibility-queue-arn-off-pattern-refused#task#5.

Cause 4 of 4: AcknowledgeDeadLetterQueueRecords with an entry whose ReceiptHandle exceeds 1024 characters — the same mirror-image swap, plus an echoed value.
  AWS:      400, __type 'InvalidArgumentException', message 'Value for parameter Entries.ReceiptHandle is invalid. Reason: must have length less than or equal to 1024.' — fixed text with the member named in API casing (Entries.ReceiptHandle) and the bound 1024 taken from the model's @length; the offending handle is NOT echoed and the entry index is NOT named. Smithy: AcknowledgeDeadLetterQueueRecordsRequestEntry.ReceiptHandle required, @length 1..1024; InvalidArgumentException modelled, ValidationException not. Message text: recorded behavior only.
  Emulator: 400, __type 'ValidationException', message "1 validation error detected: Value '<the caller's entire over-long handle>' at 'entries.1.member.receiptHandle' failed to satisfy constraint: Member must have length less than or equal to 1024" — generic constraint template, with an indexed lowercase member path and the whole rejected value interpolated.
  Why:      a batching client branching on InvalidArgumentException for a bad entry sees a request-level ValidationException instead, and the response echoes back a >1 KiB value AWS withholds.
  Fix:      move the entry ReceiptHandle length check out of the request-level constraint pass into AcknowledgeDeadLetterQueueRecords' per-entry input validation, emitting the parameter template.
  Traces:   acknowledge-dead-letter-queue-records-entry-bounds-refused#task#9 (cluster of 3: also acknowledge-dead-letter-records-receipt-handle-length-bounds#task#6 and #task#7).

Note on existing issues: open issue 20261218T190917Z-kinesis-queue-api-input-refusals-come-from-the-wrong.md describes the same family for causes 1, 2 and 4, but this replay reports those clusters as NOT owned by it (owned_by empty) and the emulator's reason clause has drifted (now "resource must start with 'queue/'" where that issue recorded 'invalid ARN.'), so these keys are unclaimed and cause 3 (UpdateDeadLetterQueueRecordsVisibility) is not in it at all. 20261217T044347Z-kinesis-validationexception-constraint-messages-interpolate-the-offending-value-where.md covers only value interpolation WITHIN an otherwise correct ValidationException, and 20261217T044347Z-kinesis-malformed-queue-arns-that-satisfy-their-constraints-are.md covers ARNs that PASS the @pattern and are then mis-answered ResourceNotFoundException — neither covers a refusal emitted in the wrong error family, and neither carries these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 134 fixtures, 1061 steps, 1010 passed, 51 mismatched, score 95.2%, emulator_up true, bootstrap_signal false. All four clusters below: verdict mismatch, expected_status 400, actual_status 400 — the status is right, $.__type and/or $.message diverge. None carries a stub_path; all four report owned_by [].

Cause 1 — fixture kinesis-receive-queue-records-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'ValidationException', got 'InvalidArgumentException'
  $.message expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
            got      "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
  1 further cluster member: #task#9.

Cause 2 — fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message: identical expected/actual pair to cause 1, on UpdateQueueRecordsVisibility. 1 further cluster member: #task#9.

Cause 3 — fixture kinesis-dead-letter-visibility-queue-arn-off-pattern-refused, step task#5, divergence_key service=kinesis|UpdateDeadLetterQueueRecordsVisibility|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ValidationException'
  $.message expected 'Value for parameter QueueARN is invalid. Reason: account ID must be 12 digits.'
            got      "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"

Cause 4 — fixture acknowledge-dead-letter-queue-records-entry-bounds-refused, step task#9, divergence_key service=kinesis|AcknowledgeDeadLetterQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ValidationException'
  $.message expected 'Value for parameter Entries.ReceiptHandle is invalid. Reason: must have length less than or equal to 1024.'
            got      "1 validation error detected: Value 'rrrr…<the caller's entire 1025-character handle>' at 'entries.1.member.receiptHandle' failed to satisfy constraint: Member must have length less than or equal to 1024"
  2 further cluster members: acknowledge-dead-letter-records-receipt-handle-length-bounds#task#6 and #task#7.
  The repeated-character handle ('rrrr…') is this fixture's filler value, not part of the requirement: the requirement is that AWS names the member (Entries.ReceiptHandle) and the modelled bound (1024) and echoes no value at all.

Model evidence: smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,AcknowledgeDeadLetterQueueRecords model_path=services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — QueueARN required on all four, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; Entries required @length 1..10; modelled errors = AccessDeniedException, InternalFailureException, InvalidArgumentException, ResourceNotFoundException, ThrottlingException (plus KMSAccessDenied/Disabled/InvalidState/NotFound/OptInRequired/Throttling on ReceiveQueueRecords). ValidationException is in no operation's error list.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call ReceiveQueueRecords with a QueueARN that does not match ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$ (e.g. an ARN whose resource segment is not 'queue/<name>'). Expect HTTP 400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+" with no echoed value; observe __type 'InvalidArgumentException' with "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
3. Cause 2: repeat step 2 against UpdateQueueRecordsVisibility with any single Entries element.
4. Cause 3: call UpdateDeadLetterQueueRecordsVisibility with a QueueARN whose account segment is not 12 digits. Expect HTTP 400, __type 'InvalidArgumentException', message 'Value for parameter QueueARN is invalid. Reason: account ID must be 12 digits.'; observe __type 'ValidationException' with the generic regular-expression-pattern message.
5. Cause 4: call AcknowledgeDeadLetterQueueRecords on an existing queue with an Entries element whose ReceiptHandle is 1025 characters. Expect HTTP 400, __type 'InvalidArgumentException', message 'Value for parameter Entries.ReceiptHandle is invalid. Reason: must have length less than or equal to 1024.'; observe __type 'ValidationException' with "1 validation error detected: Value '<the whole handle>' at 'entries.1.member.receiptHandle' …".
6. Equivalently replay fixtures kinesis-receive-queue-records-queue-arn-pattern-refused (task#8), kinesis-update-queue-records-visibility-queue-arn-pattern-refused (task#8), kinesis-dead-letter-visibility-queue-arn-off-pattern-refused (task#5) and acknowledge-dead-letter-queue-records-entry-bounds-refused (task#9), asserting $.__type and $.message on each.
