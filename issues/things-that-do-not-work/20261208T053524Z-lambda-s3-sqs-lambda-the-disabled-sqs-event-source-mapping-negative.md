Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# lambda: the disabled-SQS-event-source-mapping negative scenario never reaches a verdict (check killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1: the disable/re-enable cycle of an SQS event source mapping never converges, so neither the suppression nor the catch-up delivery is observable.
AWS: recorded behavior only — in the recording an enabled SQS event source mapping first delivers (which is how the check measures its own delivery latency), a mapping updated to Enabled=false then delivers nothing for a window sized from that measurement (the message stays on the queue, the function writes no report object to the S3 bucket), and re-enabling it delivers the message that was queued while it was disabled. The whole cycle completes inside the budget.
Emulator: 'Check timed out after 60.0s' — the scenario never reaches the state the recording shows, so the mapping's Enabled transitions produce no observable delivery behaviour at all.
Why: a client cannot rely on Enabled=false to stop delivery or on re-enabling to resume it; an unservable poller is indistinguishable from one that silently drops (or silently delivers) messages, which is exactly the over-permissive risk this negative check exists to exclude.
Fix: the event-source-mapping poller for SQS — its Enabled state transitions and the invocation/delivery path they gate. The replay output gives no narrower diagnosis than 'no verdict within the budget'.
Traces: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

## Evidence
Replay output for the check: 'Error: Check timed out after 60.0s' (SERVICES = lambda, s3, sqs; GROUP overly-permissive). The check creates a bucket, role, queue, function and an enabled mapping, then measures delivery before disabling — no assertion was reached, so no delivery-or-suppression evidence was produced.

## Steps to Reproduce
1. Create an SQS queue, a Lambda function that writes a report object to S3 per record, and an enabled event source mapping (batch size 1).
2. Confirm a first message is delivered, then UpdateEventSourceMapping(Enabled=false) and send another message.
3. Wait a delivery-latency-sized window, then re-enable the mapping. The scenario does not complete within 60 s.
