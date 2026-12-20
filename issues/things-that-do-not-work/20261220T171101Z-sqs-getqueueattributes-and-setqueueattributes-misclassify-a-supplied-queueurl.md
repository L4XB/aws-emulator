Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-queue-url-forms-resolution-and-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-queue-url-forms-resolution-and-refusals sqs-set-queue-attributes-queue-arn-as-url-rejected
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|GetQueueAttributes|4xx->4xx|$.message
Issue-Related: 20261127T152653Z-sqs-dispatches-signed-requests-with-origin-or-padded.md
Issue-Related: 20261218T012245Z-sqs-queue-url-addressing-inverts-invalidaddress-and-queuedoesnotexist.md
Issue-Related: 20261220T171101Z-sqs-multi-fault-attribute-refusals-name-the-wrong.md
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 18ac3eb46a6eba46fa6b85a2ee6aab5408a01585

# sqs: GetQueueAttributes and SetQueueAttributes misclassify a supplied QueueUrl (3 causes)

> _Note: this issue was identified against the code base at commit `18ac3eb46a6eba46fa6b85a2ee6aab5408a01585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueueAttributes

## Description
Three independent root causes in how the attribute operations classify the QueueUrl they are given: an unusable address is reported as a missing queue, a well-formed address naming no queue is reported as an unusable address, and a queue ARN passed as a QueueUrl is reported as a missing queue. Each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

Related open issue 20261218T012245Z-sqs-queue-url-addressing-inverts-invalidaddress-and-queuedoesnotexist.md describes the same inversion and names these fixtures in its prose, but the replay reports NO owner for the three clusters below — their replay keys are not carried by it (it owns only the SendMessage cluster, sqs-queue-url-forms-resolution-and-refusals#task#3), so re-replaying that issue's key does not exercise the GetQueueAttributes or SetQueueAttributes steps filed here. They are filed with their own keys so a fixer's verification actually runs them.

--- Cause 1 of 3: GetQueueAttributes answers QueueDoesNotExist where AWS answers InvalidAddress ---
AWS: Smithy models the two refusals distinctly and binds both to GetQueueAttributes: InvalidAddress is a client error with httpError 404 and awsQueryError code InvalidAddress (httpResponseCode 404), doc "The specified ID is invalid."; QueueDoesNotExist is httpError 400 with awsQueryError code AWS.SimpleQueueService.NonExistentQueue, doc "Ensure that the QueueUrl is correct and that the queue has not been deleted.". Recorded behavior for a QueueUrl value that is not a usable queue address for this endpoint: 404 / __type com.amazonaws.sqs#InvalidAddress / x-amzn-query-error "InvalidAddress;Sender" / message "The address <address> is not valid for this endpoint." — fixed text "The address " and " is not valid for this endpoint.", the variable part being the address the caller supplied.
Emulator: 400 / __type com.amazonaws.sqs#QueueDoesNotExist / x-amzn-query-error "AWS.SimpleQueueService.NonExistentQueue;Sender" / "The specified queue does not exist." for that same input.
Why: the two classes carry different HTTP statuses (404 vs 400) and opposite client remediations. A caller that mis-formed its queue URL is told the queue is gone and goes looking for a deleted or recreatable queue instead of correcting the address, and SDK retry classifiers that treat NonExistentQueue differently from an addressing fault take the wrong branch.
Fix: the shared QueueUrl resolution/parsing component the attribute handlers call — an address that is not usable for this endpoint must raise InvalidAddress (404) with the supplied address interpolated, not QueueDoesNotExist.
Traces: sqs-queue-url-forms-resolution-and-refusals#task#2.

--- Cause 2 of 3: GetQueueAttributes answers InvalidAddress where AWS answers QueueDoesNotExist ---
AWS: for the opposite input — a well-formed queue address that simply names no existing queue — the recording is 400 / __type com.amazonaws.sqs#QueueDoesNotExist / x-amzn-query-error "AWS.SimpleQueueService.NonExistentQueue;Sender" / the entirely fixed message "The specified queue does not exist.", matching the Smithy awsQueryError binding (AWS.SimpleQueueService.NonExistentQueue, 400).
Emulator: 404 / __type com.amazonaws.sqs#InvalidAddress / "InvalidAddress;Sender" / "The address <endpoint root> is not valid for this endpoint." — and the address it names is the bare endpoint root rather than the QueueUrl the caller supplied.
Why: with Cause 1 this shows the classifier is wrong in both directions, so no client can distinguish a malformed address from a missing queue in either case; the message also fails to echo the offending value, leaving an operator nothing to correct.
Fix: the same resolution component — a syntactically valid address that resolves to no queue must raise QueueDoesNotExist (400), and any InvalidAddress message must interpolate the address actually supplied.
Traces: sqs-queue-url-forms-resolution-and-refusals#task#8 (2 steps, with #task#10).

--- Cause 3 of 3: SetQueueAttributes takes a queue ARN as a QueueUrl and refuses it as a missing queue ---
AWS: Smithy binds InvalidAddress (404, awsQueryError InvalidAddress) to SetQueueAttributes alongside QueueDoesNotExist (400). Recorded behavior when the queue's ARN is passed in QueueUrl: 404 / __type com.amazonaws.sqs#InvalidAddress / x-amzn-query-error "InvalidAddress;Sender" / "The address <the ARN supplied> is not valid for this endpoint." — the variable part is the caller's own value, so the ARN is echoed verbatim.
Emulator: 400 / __type com.amazonaws.sqs#QueueDoesNotExist / "AWS.SimpleQueueService.NonExistentQueue;Sender" / "The specified queue does not exist.".
Why: passing an ARN where a queue URL is required is among the most common SQS client mistakes; being told the queue does not exist hides the real fault entirely, and the status (400 rather than 404) is wrong for every SDK error classifier.
Fix: the QueueUrl parser used by SetQueueAttributes must recognise an ARN as a non-address value and refuse it with InvalidAddress carrying that ARN verbatim.
Traces: sqs-set-queue-attributes-queue-arn-as-url-rejected#task#2.

## Evidence
Wire corpus replay (simparity-wire-aws-v1): emulator_up true, bootstrap_signal false, 1006/1129 steps passed, 122 mismatched, score 89.1%. None of the three clusters below carries a stub_path or an owned_by.

Cause 1 — [mismatch] sqs-queue-url-forms-resolution-and-refusals#task#2, GetQueueAttributes, status expected 404, got 400:
  $.__type: expected 'com.amazonaws.sqs#InvalidAddress', got 'com.amazonaws.sqs#QueueDoesNotExist'
  $.message: expected 'The address <address> is not valid for this endpoint.', got 'The specified queue does not exist.'
  $headers.x-amzn-query-error: expected 'InvalidAddress;Sender', got 'AWS.SimpleQueueService.NonExistentQueue;Sender'

Cause 2 — [mismatch] sqs-queue-url-forms-resolution-and-refusals#task#8 (and #task#10), GetQueueAttributes, status expected 400, got 404:
  $.__type: expected 'com.amazonaws.sqs#QueueDoesNotExist', got 'com.amazonaws.sqs#InvalidAddress'
  $.message: expected 'The specified queue does not exist.', got 'The address <endpoint root> is not valid for this endpoint.'
  $headers.x-amzn-query-error: expected 'AWS.SimpleQueueService.NonExistentQueue;Sender', got 'InvalidAddress;Sender'

Cause 3 — [mismatch] sqs-set-queue-attributes-queue-arn-as-url-rejected#task#2, SetQueueAttributes, status expected 404, got 400:
  $.__type: expected 'com.amazonaws.sqs#InvalidAddress', got 'com.amazonaws.sqs#QueueDoesNotExist'
  $.message: expected 'The address arn:aws:sqs:<region>:<account>:<queue-name> is not valid for this endpoint.', got 'The specified queue does not exist.'
  $headers.x-amzn-query-error: expected 'InvalidAddress;Sender', got 'AWS.SimpleQueueService.NonExistentQueue;Sender'

The host:port, region, account id and queue names in the recorded addresses are this run's and are not part of the requirement; the requirements are the status, the __type, the x-amzn-query-error code and the message template with the caller's own supplied address interpolated.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1 — re-replay sqs-queue-url-forms-resolution-and-refusals#task#2: GetQueueAttributes with a QueueUrl that is not a usable queue address for the endpoint; expect 404 / com.amazonaws.sqs#InvalidAddress / x-amzn-query-error 'InvalidAddress;Sender' / 'The address <the value supplied> is not valid for this endpoint.'
4. Cause 2 — re-replay sqs-queue-url-forms-resolution-and-refusals#task#8 and #task#10: GetQueueAttributes with a well-formed queue address naming no queue; expect 400 / com.amazonaws.sqs#QueueDoesNotExist / 'AWS.SimpleQueueService.NonExistentQueue;Sender' / 'The specified queue does not exist.'
5. Cause 3 — re-replay sqs-set-queue-attributes-queue-arn-as-url-rejected#task#2: SetQueueAttributes with the queue's ARN as QueueUrl; expect 404 InvalidAddress echoing that ARN in the message.
6. Re-replay the full corpus to confirm the four steps clustered under these three keys pass.
