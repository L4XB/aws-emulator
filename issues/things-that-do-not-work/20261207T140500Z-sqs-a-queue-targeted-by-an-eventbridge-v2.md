Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: sqs|GetQueueAttributes|2xx->2xx|$
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$
Issue-Related: 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md
Issue-Commit: 5993a0aeb5de2bdbf268ea97c7237e861e69e999

# sqs: a queue targeted by an EventBridge v2 subscriber never receives the published event

> _Note: this issue was identified against the code base at commit `5993a0aeb5de2bdbf268ea97c7237e861e69e999`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
TWO causes, both in this fixture's SQS leg: the queue that is the delivery target of an EventBridge v2 subscriber never holds the published event, so the queue's depth never rises and a receive returns nothing. Both must be closed before this issue is submitted.

Cause 1 of 2 — GetQueueAttributes reports a queue depth that never rises (fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#9).
AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json) GetQueueAttributes takes QueueUrl (@required) plus AttributeNames and returns Attributes (QueueAttributeMap) on 200; ApproximateNumberOfMessages is the attribute carrying the approximate number of messages available for retrieval, as a decimal STRING. Recorded behavior: after an event is published to an event bus whose subscriber targets this queue, the attribute reaches '1' within the fixture's polling window — the poller re-reads the attribute until it reports the delivered message.
Emulator: status is 200 and the shape is right, but $.Attributes.ApproximateNumberOfMessages stays '0' for the whole poll — 37 attempts, capped at 180s — so the value never leaves its empty-queue reading.
Why: a client waiting on queue depth to observe an event-driven delivery (the ordinary way to confirm a fan-out landed) waits out its whole timeout and concludes nothing was delivered; a test gated on depth > 0 can never pass.
Fix: the delivery path that enqueues into SQS and the queue-depth projection it must be visible through — the EventBridge v2 subscriber delivery writer and the SQS queue state/GetQueueAttributes attribute projection (ApproximateNumberOfMessages must count messages actually enqueued, including those enqueued by an in-process delivery from another emulated service).

Cause 2 of 2 — ReceiveMessage returns an empty body where a message is waiting (same fixture, step task#10).
AWS: Smithy ReceiveMessage takes QueueUrl (@required) plus MaxNumberOfMessages, WaitTimeSeconds, VisibilityTimeout and the attribute-name lists, and returns Messages (MessageList) on 200; each Message carries MessageId, ReceiptHandle, MD5OfBody and Body. Recorded behavior: the receive returns exactly one Message for the delivered event, with all four of those members populated (their values are per-run and not asserted).
Emulator: status 200 with an entirely EMPTY body — no Messages member at all — because the queue holds nothing to return.
Why: the consumer of an event-driven workflow gets no message and no receipt handle, so it can neither read the event payload nor delete the message; a client that treats an empty receive as 'nothing happened' silently drops the event.
Fix: same component as cause 1 — once the subscriber delivery actually enqueues the event, ReceiveMessage must serialize the Messages list with MessageId, ReceiptHandle, MD5OfBody and Body.

Shared root: no message is ever enqueued into the target queue for this fixture. The upstream eventbridgev2 CreateEventBus step (task#4) of the same fixture is refused with HTTP 400 and is filed separately under service eventbridgev2, which blocks the subscriber/publish steps; that refusal is the first thing to clear, but these two SQS steps are the observable divergence and must be re-replayed to confirm the queue really does receive and return the delivered event (open issue 20261113T094431Z-eventbridgev2-iam-sns-sqs-... reports that an EventBridge v2 subscriber with an SNS-topic target never delivers, which suggests the delivery path itself may also be at fault for an SQS target; it does not cover these SQS steps).

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#9 (GetQueueAttributes), eventbridgev2-subscriber-delivers-published-event-to-sqs#task#10 (ReceiveMessage).

## Evidence
Both steps come from fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, service sqs, verdict mismatch.

Cause 1 — step task#9, GetQueueAttributes, expected status 200 / actual 200:
  $: poll capped at 180s (expected {'Attributes': {'ApproximateNumberOfMessages': '1'}}, got {'Attributes': {'ApproximateNumberOfMessages': '0'}})
  $.Attributes.ApproximateNumberOfMessages: value_mismatch (expected '1', got '0')
  $.Attributes.ApproximateNumberOfMessages: poll: not in ['1'] after 37 attempt(s) (expected '1', got '0')
The requirement is that the attribute reaches the number of messages actually enqueued (one delivered event => '1'); the literal '1' here is the count for this fixture's single publish, not a constant.

Cause 2 — step task#10, ReceiveMessage, expected status 200 / actual 200:
  $: empty_body (expected {'Messages': [{'Body': '<shaped-not-asserted>', 'MD5OfBody': '<shaped-not-asserted>', 'MessageId': '<shaped-not-asserted>', 'ReceiptHandle': '<shaped-not-asserted>'}]}, got {})
The requirement is the PRESENCE and shape of Messages[0] with MessageId, ReceiptHandle, MD5OfBody and Body; every one of those values is per-run and is not asserted.

Context: the same fixture's eventbridgev2 CreateEventBus step (task#4) returned HTTP 400 instead of 200 and 8 further steps of the fixture were blocked, so nothing was ever published toward this queue.

## Steps to Reproduce
1. Replay fixture eventbridgev2-subscriber-delivers-published-event-to-sqs against the emulator; steps task#9 and task#10 are the SQS leg.
2. Equivalently: create an SQS queue, create an EventBridge v2 event bus and a subscriber whose target is that queue, publish one matching event to the bus, then poll sqs GetQueueAttributes with AttributeNames=[ApproximateNumberOfMessages].
3. Observe ApproximateNumberOfMessages stays '0' (37 polls over 180s) instead of reaching '1'.
4. Call sqs ReceiveMessage on the same QueueUrl and observe a 200 with an empty body instead of a Messages list holding one Message with MessageId, ReceiptHandle, MD5OfBody and Body.
5. Clearing the upstream CreateEventBus 400 (filed under service eventbridgev2) is a prerequisite for steps 2-4 to exercise the delivery path at all; re-replay BOTH task#9 and task#10 afterwards.
