Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: b2bi__events.capability-split-announces-a-validated-completion-for-each-transaction b2bi__events.transformer-job-acknowledgement-events-name-997-and-ta1-files b2bi__events.transformer-job-completion-event-carries-job-and-file-attributes b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed
Issue-Key: b2bi__events.capability-split-announces-a-validated-completion-for-each-transaction|_awaited#52|Timeout|time.sleep(1.0)
Issue-Key: b2bi__events.transformer-job-acknowledgement-events-name-997-and-ta1-files|_awaited#38|Timeout|time.sleep(1.0)
Issue-Key: b2bi__events.transformer-job-completion-event-carries-job-and-file-attributes|_awaited#38|Timeout|time.sleep(1.0)
Issue-Key: b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed|_awaited#41|Timeout|time.sleep(1.0)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.b2bi#B2BI com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# b2bi__events: transformer/capability job lifecycle events are never published, so every B2BI eventing scenario runs out its budget

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTransformerJob

## Description
Cause 1 of 1: a B2BI transformer job driven to completion publishes none of its lifecycle events to EventBridge, so every check that waits on one exhausts its 60 s budget with no verdict.

AWS: recorded behavior only. The recordings show that a StartTransformerJob run publishes a transformation-completed event (and a transformation-failed event when the input is unparseable, never a completed one) carrying the job and file attributes — jobId, the input/output S3 keys and the validation status — and that a capability that splits a multi-transaction file announces one validated completion per transaction plus acknowledgement events naming the generated 997 and TA1 files.

Emulator: none of these events ever reaches the subscribing rule; all four scenarios are killed at the 60 s cap ('Check timed out after 60.0s') without the awaited event ever arriving. The four checks differ only in which attribute of the published event they then inspect, so they share one cause: the B2BI event publisher emits nothing.

Why: any workflow that reacts to EDI processing — picking up the transformed output, routing a failure, or collecting the 997/TA1 acknowledgements — never fires, and a client polling for the terminal job state via events waits forever.

Fix: the B2BI transformer-job state machine and its EventBridge publisher (the handlers behind StartTransformerJob / the capability split path) — they must emit the transformation completed/failed and acknowledgement events.

Traces: the four failing checks below.

## Evidence
Expected: a transformation-completed event per job (and transformation-failed, not completed, for an unparseable input), carrying job and file attributes, validation-status SUCCEEDED, plus per-transaction completions and 997/TA1 acknowledgement events for a split capability.
Actual: all four checks fail with 'Check timed out after 60.0s' — no B2BI event ever reaches the rule.

## Steps to Reproduce
1. Create a B2BI profile, transformer and capability with an S3 input/output bucket.
2. Put a rule for the B2BI event source on the default bus targeting a queue.
3. StartTransformerJob on a valid X12 file, then on an unparseable one, then on a multi-transaction file through the splitting capability.
4. Read the queue — no completion, failure or acknowledgement event is ever delivered.
