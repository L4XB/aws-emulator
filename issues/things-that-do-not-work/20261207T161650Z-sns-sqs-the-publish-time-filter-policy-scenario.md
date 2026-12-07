Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed
Issue-Key: sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed|_drain#38|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Commit: 23dc2beacf401bd1a002d5649082bf3a91e773fc

# sns__sqs: the publish-time filter-policy scenario (a withheld message must never be redelivered after the policy is widened) reaches no verdict — the check is cut at the 60 s ceiling

> _Note: this issue was identified against the code base at commit `23dc2beacf401bd1a002d5649082bf3a91e773fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
One net-new root cause, grounded in one failing check the suite lists under `sns__sqs`. The check is not marked ALREADY FILED or OWNED in the replay report.

Cause 1 of 1: the SNS subscription-filter-policy lifecycle (narrow policy admits its own kind -> a non-matching publish is withheld -> SetSubscriptionAttributes widens the policy -> the widened policy admits NEW messages while the earlier withheld one never comes back) never settles: the check performs all of its SNS/SQS configuration successfully and is then killed by the harness at 60.0 s with none of its delivery beats satisfied, so not one of its claims can be evaluated. Failing check: sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed.

AWS: recorded behavior only for the timings; the structure is modelled. SNS evaluates a subscription's FilterPolicy against the INCOMING message at publish time, so a message a filter rejected is dropped and there is no backlog to flush later. Concretely the recording requires: (1) with FilterPolicy {"kind":["wanted"]} on the subject subscription and an unfiltered twin subscription on the same topic, a Publish carrying MessageAttributes {kind: String "wanted"} is delivered to BOTH queues; (2) a Publish with kind="unwanted" is delivered to the unfiltered twin and withheld from the subject, whose queue also reports ApproximateNumberOfMessages* all zero; (3) after SetSubscriptionAttributes(AttributeName="FilterPolicy") widens it to {"kind":["wanted","unwanted"]}, GetSubscriptionAttributes reports the widened policy and new kind="unwanted" publishes are admitted (AWS documents up to ~15 minutes of filter-policy propagation, which the check absorbs by re-publishing a fresh nonce on every attempt); (4) the message rejected in step 2 is NEVER delivered afterwards, nor is the already-delivered warm-up message delivered a second time.

Emulator: CreateTopic, CreateQueue x2, SetQueueAttributes (queue policies allowing sns.amazonaws.com under ArnEquals aws:SourceArn), Subscribe with Attributes {FilterPolicy, RawMessageDelivery} and the GetSubscriptionAttributes read-backs all succeed, and the run is then cut at the harness ceiling: `Error: Check timed out after 60.0s`, with no assertion failure reported, i.e. one of the delivery waits never completed. The earliest such wait is the positive control of beat 1 (the narrow policy admitting kind=wanted to the subject queue, up to 120 s), and the next is the restore beat's probe loop after the widening (up to 900 s); the ceiling makes every one of the four requirements above unobservable. Hypothesis (stated neither by the model nor by the recording): since 85 of the 86 sns__sqs checks pass, plain topic→queue fan-out is working, so the stalled wait is most likely the filtered subscription's delivery decision — either the narrow policy never admitting its own kind, or the widened policy never taking effect after SetSubscriptionAttributes.

Why: filter policies are the mechanism customers use to drop messages they were told would be dropped. With this scenario unable to reach a verdict, the emulator gives no evidence that a filtered subscription delivers matching messages at all, that a non-matching message is withheld rather than queued, or — the claim that matters most — that a message rejected at publish time is not replayed into the customer's queue once the policy is relaxed. A client that relies on "rejected means gone" cannot tell a working emulator from one holding messages.

Fix: SNS's publish-time subscription-filter evaluation and the subscription delivery path it drives (including SetSubscriptionAttributes(FilterPolicy) taking effect for subsequent publishes), in the sns service's Publish/SetSubscriptionAttributes handlers and the topic→SQS delivery component — the subscription/queue configuration surface the check uses is already correct.

Traces: sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed.

## Evidence
Replay report (suite simparity-behavioral-aws-v1):
  [mismatch] sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed — Error: Check timed out after 60.0s

The check's own budgets exceed the harness ceiling (beat-1 and beat-2 polls 120 s each, the post-widening probe loop _POLICY_PROPAGATION_WAIT_S = 900 s, declared worst case 1200 s), so the kill at 60 s means a delivery wait was still unsatisfied; no AssertionError was produced, so no divergence in a VALUE was reached.

Assertions that were therefore never evaluated:
  - beat 1 (positive control): the narrow policy {"kind": ["wanted"]} admitted kind=wanted to the subject queue, and the subject queue carried exactly [warm].
  - beat 2: the unfiltered twin received the kind=unwanted publish (proving the publish reached SNS), the subject queue received nothing during a hold of 3x the measured latency, and GetQueueAttributes reported ApproximateNumberOfMessages + ...NotVisible + ...Delayed == 0.
  - beat 3: GetSubscriptionAttributes reported the widened FilterPolicy {"kind": ["wanted", "unwanted"]} after SetSubscriptionAttributes, and at least one fresh kind=unwanted probe publish was then admitted.
  - the claim: the withheld message is absent from everything the subject queue ever received, the warm-up message is not delivered twice, and the final queue depth is 0.

Calls that DID succeed before the stall (so the divergence is isolated to filtered delivery, not to configuration): CreateTopic with Tags, CreateQueue x2 with tags, GetQueueAttributes QueueArn, SetQueueAttributes Policy allowing Principal {Service: sns.amazonaws.com} sqs:SendMessage under ArnEquals aws:SourceArn=<topic>, Subscribe(Protocol=sqs, ReturnSubscriptionArn=true) for a subject subscription with Attributes {FilterPolicy: {"kind":["wanted"]}, RawMessageDelivery: "false"} and for an unfiltered twin, and the GetSubscriptionAttributes read-backs asserting the subject stored that FilterPolicy and the twin stored none.

Context: 85/86 sns__sqs checks pass, so unfiltered topic→queue delivery works in this emulator; the stalled wait is in the filtered subscription's path.

## Steps to Reproduce
1. CreateTopic. CreateQueue twice (subject, twin) and set each queue's Policy to allow Principal {Service: sns.amazonaws.com} sqs:SendMessage under ArnEquals aws:SourceArn = the topic ARN.
2. Subscribe the subject queue with Attributes {FilterPolicy: '{"kind":["wanted"]}', RawMessageDelivery: "false"} and the twin queue with {RawMessageDelivery: "false"} only; confirm via GetSubscriptionAttributes that the subject stored the policy and the twin stored none.
3. Publish Message={"nonce": "warm-..."} with MessageAttributes {kind: {DataType: String, StringValue: "wanted"}} and ReceiveMessage the subject queue.
   Expected: the warm-up nonce is delivered to the subject queue (and to the twin).
   Emulator: this wait does not complete inside the suite's 60 s ceiling — the check is killed with no verdict.
4. Publish the same shape with kind="unwanted": the twin must receive it; the subject must receive nothing for a hold of several times the measured delivery latency and must report ApproximateNumberOfMessages/NotVisible/Delayed all 0.
5. SetSubscriptionAttributes(SubscriptionArn=<subject>, AttributeName="FilterPolicy", AttributeValue='{"kind":["wanted","unwanted"]}'); re-read it, then publish FRESH kind="unwanted" nonces on a loop.
   Expected: a new probe nonce is admitted; the nonce withheld in step 4 is never delivered, the warm-up nonce is never delivered twice, and the final queue depth is 0.
