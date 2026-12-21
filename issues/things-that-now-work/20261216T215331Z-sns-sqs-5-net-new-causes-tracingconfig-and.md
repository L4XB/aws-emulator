Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns__sqs.fifo-topic-set-active-hands-the-fifo-queue-its-own-trace-parent sns__sqs.publisher-trace-header-reaches-the-queue-as-its-aws-trace-header sns__sqs.fifo-topic-standard-queue-subscription-accepts-a-standard-dlq sns__sqs.list-operations-treat-an-empty-next-token-as-the-first-page sns__sqs.source-ip-deny-on-the-publisher-address-rejects-a-direct-send-yet-admits-sns-delivery
Issue-Key: sns|SetTopicAttributes|InvalidParameter
Issue-Key: sns__sqs.publisher-trace-header-reaches-the-queue-as-its-aws-trace-header|run#22|AssertionError|assert delivered is not None, (
Issue-Key: sns__sqs|Subscribe|InvalidParameter
Issue-Key: sns__sqs|ListTopics|InvalidParameter
Issue-Key: sns__sqs.source-ip-deny-on-the-publisher-address-rejects-a-direct-send-yet-admits-sns-delivery|_await_body#22|Timeout|for m in sqs.receive_message(
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# sns__sqs: 5 net-new causes — TracingConfig and an empty NextToken are refused outright, a standard DLQ on a FIFO topic's standard subscriber is refused, no AWSTraceHeader reaches the queue, and the source-IP deny scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetTopicAttributes

## Description
Five independent causes where the emulator refuses calls AWS accepts, or drops data AWS delivers.

Cause 1 of 5 — SetTopicAttributes refuses the TracingConfig attribute.
AWS: SetTopicAttributes(AttributeName='TracingConfig', AttributeValue='Active') on a topic (including a FIFO topic) is accepted and turns on active tracing; GetTopicAttributes then reports TracingConfig. Smithy: SetTopicAttributes takes a free-form attributeName/attributeValue pair and models InvalidParameterException only for attributes the service does not know.
Emulator: refuses with InvalidParameter 400 and the message 'Invalid parameter: AttributeName' — the attribute is treated as unknown.
Why: active tracing cannot be turned on at all, so no X-Ray-related behaviour of a topic can be exercised; the error also names no attribute, so the caller cannot tell which write was rejected.
Fix: the known-attribute table and TracingConfig state in the SNS SetTopicAttributes handler.
Traces: sns__sqs.fifo-topic-set-active-hands-the-fifo-queue-its-own-trace-parent.

Cause 2 of 5 — a publisher trace header is not handed to the subscribed queue.
AWS: when a publisher sends Publish carrying X-Amzn-Trace-Id (Root=...;Parent=...;Sampled=1), the notification SNS writes to a subscribed SQS queue carries the AWSTraceHeader message system attribute, holding the publisher's Root and sampling decision (with the Parent SNS minted when the topic traces actively).
Emulator: the notification arrives with only ApproximateFirstReceiveTimestamp, ApproximateReceiveCount, SenderId and SentTimestamp — no AWSTraceHeader at all.
Why: a consumer that stitches a trace across the publish/deliver hop finds no parent and silently starts a new trace, so end-to-end tracing cannot be tested.
Fix: trace-header propagation in the SNS-to-SQS delivery path (system attributes of the delivered message).
Traces: sns__sqs.publisher-trace-header-reaches-the-queue-as-its-aws-trace-header.

Cause 3 of 5 — a standard DLQ is refused for a standard SQS subscriber on a FIFO topic.
AWS: a FIFO topic accepts a subscription to a STANDARD SQS queue whose Attributes.RedrivePolicy names a STANDARD dead-letter queue: the subscription stores that RedrivePolicy, reads back PendingConfirmation=false for a same-account sqs endpoint, and delivers published messages. The FIFO-DLQ rule applies to FIFO subscribers, not to a standard-queue subscriber.
Emulator: Subscribe is refused InvalidParameter 400 'Invalid parameter: Attributes Reason: RedrivePolicy: must use a FIFO queue as DLQ for a FIFO Subscription to a FIFO Topic.'
Why: a legal fan-out topology (FIFO topic to a standard queue with a standard DLQ) cannot be created, so the whole scenario is unreachable.
Fix: the FIFO/standard pairing rule in the Subscribe RedrivePolicy validation.
Traces: sns__sqs.fifo-topic-standard-queue-subscription-accepts-a-standard-dlq.

Cause 4 of 5 — an empty NextToken is refused instead of being read as the first page.
AWS: SNS list operations treat NextToken='' as absent and return the first page. Smithy: ListTopics.NextToken is an optional nextToken with the @paginated inputToken/outputToken binding; an empty value carries no page cursor.
Emulator: ListTopics with NextToken='' is refused InvalidParameter 400 'Invalid parameter: NextToken'.
Why: SDK/framework paginators and user code that thread a possibly-empty cursor fail on the first call rather than listing.
Fix: NextToken decoding in the SNS list handlers (empty = first page).
Traces: sns__sqs.list-operations-treat-an-empty-next-token-as-the-first-page.

Cause 5 of 5 — the source-IP deny scenario reaches no verdict.
AWS: a queue policy denying the publisher's own address refuses that publisher's direct SendMessage, while the same payload published to the topic is still delivered by SNS from its own address.
Emulator: recorded behavior only — the check is cut at the 60 s ceiling with no verdict, so neither the direct refusal nor the SNS-sourced delivery settles inside the budget.
Why: the aws:SourceIp boundary between a direct send and an SNS delivery cannot be observed at all, so a client cannot tell whether its queue policy admits SNS.
Fix: the SQS queue-policy condition evaluation and the SNS-to-SQS delivery path that must bypass it (whichever of the two never settles).
Traces: sns__sqs.source-ip-deny-on-the-publisher-address-rejects-a-direct-send-yet-admits-sns-delivery.

## Evidence
Cause 1: InvalidParameterException — 'An error occurred (InvalidParameter) when calling the SetTopicAttributes operation: Invalid parameter: AttributeName' for AttributeName='TracingConfig'.
Cause 2: 'expected the traced publish to reach the queue with an AWSTraceHeader system attribute, got attributes ['ApproximateFirstReceiveTimestamp', 'ApproximateReceiveCount', 'SenderId', 'SentTimestamp']'.
Cause 3: InvalidParameterException — 'An error occurred (InvalidParameter) when calling the Subscribe operation: Invalid parameter: Attributes Reason: RedrivePolicy: must use a FIFO queue as DLQ for a FIFO Subscription to a FIFO Topic.' where AWS returns a SubscriptionArn.
Cause 4: InvalidParameterException — 'An error occurred (InvalidParameter) when calling the ListTopics operation: Invalid parameter: NextToken' for NextToken=''.
Cause 5: Check timed out after 60.0s with no assertion reached.

## Steps to Reproduce
1. CreateTopic(.fifo, FifoTopic=true), then SetTopicAttributes(AttributeName='TracingConfig', AttributeValue='Active') — refused.
2. Publish to a topic with header X-Amzn-Trace-Id=Root=...;Parent=...;Sampled=1 and ReceiveMessage(MessageSystemAttributeNames=['AWSTraceHeader']) on the subscribed queue — no AWSTraceHeader.
3. CreateTopic(.fifo), CreateQueue(standard ep + standard dlq), Subscribe(Protocol='sqs', Endpoint=ep_arn, Attributes={'RedrivePolicy': '{"deadLetterTargetArn": "<standard dlq arn>"}'}) — refused.
4. ListTopics(NextToken='') — refused.
5. Put a queue policy denying the publisher's aws:SourceIp, SendMessage directly, then Publish through the topic — the scenario never settles in 60 s.
