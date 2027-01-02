Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling
Issue-Key: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling|run#41|AssertionError|assert time.monotonic() >= window_end, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions com.amazonaws.sqs#AmazonSQS
Issue-Commit: 69e137ad8296741ecd0a9c9447070408db167b73

# sqs__stepfunctions: after an SDK DeleteMessageBatch task, the read-back cannot confirm the deletion — the kept message's return and the deleted message's visibility window do not line up with the per-receive VisibilityTimeout the queue was asked for

> _Note: this issue was identified against the code base at commit `69e137ad8296741ecd0a9c9447070408db167b73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
One net-new root cause under the suite heading `### sqs__stepfunctions`, grounded in the failing check in trace_ids, which the replay did not mark ALREADY FILED or OWNED. The heading scored 11/12.

=== Cause 1 of 1: the message-visibility clock the emulator applies to a ReceiveMessage that overrides VisibilityTimeout does not match the one AWS applies, so a post-delete read-back over that window cannot complete ===
AWS: ReceiveMessage.VisibilityTimeout (Smithy: NullableInteger, no modeled range here) overrides the queue's default for the messages returned by that one call: each returned message becomes invisible for exactly that many seconds counted from the receive, and becomes receivable again when it lapses unless it was deleted. MaxNumberOfMessages=10 lets one call return every available message, and WaitTimeSeconds=5 makes the call block up to 5 s for them. So after a DeleteMessageBatch that deletes one of two held messages, a reader polling across the other's visibility window sees the untouched message return once its timeout lapses and never sees the deleted one. DeleteMessageBatch itself behaved correctly here (Successful=['live'], Failed=[{'Id':'stale','Code':'ReceiptHandleIsInvalid','Message':'The input receipt handle is invalid.','SenderFault':true}]) — all assertions up to the read-back passed.
Emulator: the read-back loop — which polls ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=5) until the kept message reappears AND the deleted message's own 20 s visibility window (as timed from the receive that handed out its handle) has lapsed — ran out of its bounded budget before that window closed: `AssertionError: the read-back ended before the deleted message's visibility timeout lapsed`. The kept message did come back and the deleted one did not, so the deletion itself is not contradicted; what diverges is the visibility clock around it. Hypothesis (neither the model nor the recording states the cause): the per-receive VisibilityTimeout=20 override is not applied to the messages that call returned, so the drop message was re-delivered on later polls of the first receive loop and pushed the window's end past the point AWS puts it; alternatively the emulator's own latency on the preceding steps (the state machine create and the warm-up EXPRESS execution, which the check retries while a fresh role settles) consumed the budget the read-back needs. Both are emulator-side timing of the same window.
Why: a client that deletes part of a received batch and then re-reads the queue to confirm — the standard way to verify a partial-batch delete — cannot establish that the surviving message returns exactly when its visibility lapses and the deleted one never does; visibility windows that do not follow the requested VisibilityTimeout also break every consumer that sizes its processing time from it.
Fix: the SQS crate's ReceiveMessage handler and the queue state's per-message visibility bookkeeping — the VisibilityTimeout supplied on a receive must set the returned messages' invisibility deadline from that receive — and the long-poll (WaitTimeSeconds) wait that governs how many polls a reader needs.
Traces (check ids): sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1580/1650 passed (95.8%); `### sqs__stepfunctions` scored 11/12 with this one failure.

- sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling [mismatch]: AssertionError: the read-back ended before the deleted message's visibility timeout lapsed (check line 185).
- Everything before the read-back matched: the stale-handle-only batch execution SUCCEEDED, both messages were received with VisibilityTimeout=20, and the mixed batch returned Successful=[{'Id':'live'}] with Failed=[{'Id':'stale','Code':'ReceiptHandleIsInvalid','Message':'The input receipt handle is invalid.','SenderFault':True}].
- The failing assertion is the window guard that makes the final 'the deleted message did not come back' check meaningful: the loop exits only once the kept message has returned AND `time.monotonic() >= drop_hidden_until + 5`, where drop_hidden_until is set to (the receive that returned the drop message) + 20 s, the VisibilityTimeout that receive asked for. The exact seconds and the message bodies are per-run values; the requirement is that a message returned by a receive with VisibilityTimeout=N is invisible for N seconds measured from that receive and then receivable again.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. Create a queue, SendMessage two distinct bodies, then ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=5, VisibilityTimeout=20) until both receipt handles are held; note that AWS returns both in one call and re-delivers neither inside those 20 s.
3. Run an EXPRESS state machine whose single task is the SQS SDK integration DeleteMessageBatch with entries [{Id:'live', ReceiptHandle:<the first body's handle>}, {Id:'stale', ReceiptHandle:'not-a-handle-this-queue-issued'}]; the execution SUCCEEDS with that Successful/Failed split.
4. Poll ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=5) across the next 25 s: the untouched message must reappear once its own 20 s visibility lapses, and the deleted one must never reappear — on the emulator the window from step 2 has not lapsed by the time the bounded read-back ends.
