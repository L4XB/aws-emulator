Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: b2bi__events.transformer-job-completion-event-carries-job-and-file-attributes b2bi__events.transformer-job-acknowledgement-events-name-997-and-ta1-files b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed b2bi__events.capability-split-announces-a-validated-completion-for-each-transaction
Issue-Key: b2bi__events.transformer-job-completion-event-carries-job-and-file-attributes|_drain#38|Timeout|got = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Key: b2bi__events.transformer-job-acknowledgement-events-name-997-and-ta1-files|_drain#38|Timeout|got = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Key: b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed|_drain#41|Timeout|got = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Key: b2bi__events.capability-split-announces-a-validated-completion-for-each-transaction|_awaited#52|Timeout|time.sleep(1.0)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.b2bi#B2BI com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 8cd8a08ca5350a26a9ba2671420fe9f098c25692

# b2bi: 2 causes — no EventBridge events are published for transformer jobs, and a file dropped for an EDI capability is never processed

> _Note: this issue was identified against the code base at commit `8cd8a08ca5350a26a9ba2671420fe9f098c25692`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTransformerJob

## Description
Two independent defects in B2B Data Interchange's eventing/processing surface. Every one of the four b2bi__events checks hangs polling for a b2bi event that never arrives and is cut off by the harness's 60s check cap; each check first proves the EventBridge rule and its SQS target deliver (a probe event put on the same rule reaches the queue) before any b2bi work is started, so the missing deliveries are b2bi's, not the rule's. The open issue 20261217T035410Z-b2bi-s3-b2bi-3-net-new-causes-starttransformerjob-validation-message.md covers the transformer job's S3 SIDE (validation message, output-document naming, missing .997/.TA1 ACK objects) and does not cover either cause below, which are about the EventBridge announcements and the capability-driven ingestion path.

Cause 1 of 2: B2BI publishes no EventBridge events for transformer jobs.
AWS: recorded behavior only (B2BI's events are not in the Smithy model; see https://docs.aws.amazon.com/b2bi/latest/userguide/eventbridge.html). A transformer job announces itself on the DEFAULT event bus with `source` `aws.b2bi`, carrying the transformer ARN (and, for partnership-driven work, the partnership ARN) in `resources`, as these detail-types: `Transformation Completed` when a job succeeds, whose `detail` names `transformer-job-id`, the `input-file-s3-attributes` (bucket, object-key, object-size-bytes) and `output-file-s3-attributes` of the document written, plus `ack-generation-status` `COMPLETED`; `Acknowledgement Completed` once per acknowledgement written, whose `detail` carries `ack-x12-type` (`X12_997` and `TA1`) and names the exact ACK/ object; and `Transformation Failed` when the input is not a parseable X12 interchange, reporting FILE_TRANSFORM_FAILED and naming no output.
Emulator: no event with `source` `aws.b2bi` ever reaches a rule matching that source and the transformer ARN — not a Completed, not an Acknowledgement Completed, not a Failed one — for the whole polling budget; the checks are cut off at the harness cap with nothing received. (The job itself does reach a terminal status, so the gap is the announcement, not the job; if a fixer finds the job also never leaves `running` in this path, that is the same cause's other end.)
Why: the standard B2BI integration pattern is an EventBridge rule on `aws.b2bi` that drives the next step of the EDI pipeline (archiving, partner notification, failure alerting). With no events published, that pipeline never runs and a failed interchange is never alerted on — the consumer sees silence, indistinguishable from no file having arrived.
Fix: the transformer-job runner's terminal-state hook — it must publish the Transformation Completed / Transformation Failed / Acknowledgement Completed events (with their detail and resources) onto the default event bus.
Traces: b2bi__events.transformer-job-completion-event-carries-job-and-file-attributes, b2bi__events.transformer-job-acknowledgement-events-name-997-and-ta1-files, b2bi__events.unparseable-input-job-emits-transformation-failed-not-completed.

Cause 2 of 2: an EDI file dropped into an INBOUND capability's input location is never processed.
AWS: recorded behavior only (https://docs.aws.amazon.com/b2bi/latest/userguide/edi-split-overview.html). With an active transformer whose advancedOptions set `x12.splitOptions.splitBy = TRANSACTION`, an INBOUND edi capability pointing at `inputLocation`/`outputLocation`, and a partnership binding that capability to a profile, an object written under `<inputLocation key>/<tradingPartnerId>/` is picked up automatically: each transaction set in the interchange becomes its own split, written under the partner's output prefix, and is announced by a `Transformation Completed` event whose `detail.split-attributes` carries `split-number`, `total-split-count` and `split-is-valid`, with `validation-status` `SUCCEEDED`; the original file additionally gets one X12_997 and one TA1 acknowledgement, each announced by an `Acknowledgement Completed` event naming the ORIGINAL file (never a split) and written as `<output prefix>ACK/<file>.997` and `<file>.TA1`.
Emulator: dropping the interchange produces nothing observable — no split output objects under the partner's output prefix, no ACK objects, and no event of any detail-type for that object key, across three drops and the whole budget.
Why: the capability/partnership path is how EDI is ingested in production (files land in S3 from the trading partner, not via an API call); a client gets no transformed output and no notification at all, and cannot tell a dropped file from an unprocessed one.
Fix: the capability's S3 ingestion watcher — the component that matches an object under `inputLocation/<tradingPartnerId>/` to its partnership's capability, runs the transformer with its split options, writes the splits and acknowledgements, and emits the corresponding events (shared with cause 1).
Traces: b2bi__events.capability-split-announces-a-validated-completion-for-each-transaction.

## Evidence
All four checks: `Error: Check timed out after 60.0s`, each while polling for b2bi events after setup had already proven the rule works.

Cause 1 — expected on the default bus, source `aws.b2bi`, resources containing the transformer ARN: `Transformation Completed` with `detail.transformer-job-id`, `input-file-s3-attributes`, `output-file-s3-attributes`, `ack-generation-status: COMPLETED`; `Acknowledgement Completed` with `detail.ack-x12-type` in {X12_997, TA1} naming `<outputLocation key>ACK/<output name>.997` / `.TA1`; `Transformation Failed` (and no Completed) for an unparseable input. Got: no `aws.b2bi` event at all — the harness's drain of the rule's queue returns only its own probe/marker events, so the event-selection helpers return empty for the full budget.

Cause 2 — expected two `Transformation Completed` events with `split-attributes = {split-number: 1|2, total-split-count: 2, split-is-valid: true}` and `validation-status: SUCCEEDED`, each split's output holding exactly one of the two orders in the interchange, plus `Acknowledgement Completed` events for X12_997 and TA1 naming the original dropped object. Got: nothing — no split objects under `outbox/<tradingPartnerId>/`, no `outbox/<tradingPartnerId>/ACK/` objects, and no event whose `detail.input-file-s3-attributes.object-key` is the dropped key.

## Steps to Reproduce
Cause 1:
1. Create a bucket; upload one X12 4010 850 interchange at `incoming/order-7740.edi`.
2. CreateTransformer (inputConversion X12 / X12_850 / VERSION_4010, mapping JSONATA `$`), then UpdateTransformer status=active.
3. PutRule on the default bus with pattern {"source": ["aws.b2bi"], "resources": [<transformerArn>]}, PutTargets an SQS queue (with a queue policy allowing events.amazonaws.com), and confirm the rule delivers by putting a probe event on the same source/resources.
4. StartTransformerJob(inputFile={bucket, 'incoming/order-7740.edi'}, outputLocation={bucket, 'translated/'}), poll GetTransformerJob to a terminal status, then drain the queue: no `Transformation Completed` and no `Acknowledgement Completed` event ever arrives.
5. Repeat with an input that is not a valid X12 interchange: no `Transformation Failed` event arrives either.

Cause 2:
6. With the same bucket (EventBridge notifications enabled) and a transformer whose advancedOptions set x12.splitOptions.splitBy=TRANSACTION, CreateProfile, CreateCapability (type edi, INBOUND, inputLocation `inbox`, outputLocation `outbox`, that transformerId) and CreatePartnership binding the capability to the profile.
7. PutObject an interchange batching two 850 transactions at `inbox/<tradingPartnerId>/batch-5512-1.edi`.
8. Drain the rule's queue and list `outbox/<tradingPartnerId>/`: no split outputs, no ACK/ objects and no events for that key.
