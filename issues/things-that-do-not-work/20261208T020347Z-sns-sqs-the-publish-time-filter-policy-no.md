Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed
Issue-Key: sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed|_drain#38|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Commit: 5e2c4374a7fef937db9f793999f2928f525b2ff4

# sns__sqs: the publish-time filter-policy no-retroactive-delivery scenario reaches no verdict — a MessageAttributes FilterPolicy that matches the publish does not produce a timely delivery to the subscribed queue (1 cause)

> _Note: this issue was identified against the code base at commit `5e2c4374a7fef937db9f793999f2928f525b2ff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Cause 1 of 1: with a MessageAttributes-scoped FilterPolicy installed on an sqs-protocol subscription, the scenario that grades SNS's publish-time filter evaluation (a message a filter rejected is never delivered later, even after the filter is widened) never settles: no beat of the sequence produces its expected observation inside the check's window, and the check is cut at the harness ceiling with nothing graded — neither the admit case, the withholding, nor the no-retroactive-delivery claim.

AWS: Smithy (com.amazonaws.sns) Subscribe/SetSubscriptionAttributes model the subscription attributes used here — "FilterPolicy – The simple JSON object that lets your subscriber receive only a subset of messages, rather than receiving every message published to the topic" and "FilterPolicyScope ... MessageAttributes (default) – The filter is applied on the message attributes"; RawMessageDelivery "false" keeps the SNS JSON envelope. Recorded behavior for the delivery effect: Publish with MessageAttributes {"kind": {"DataType": "String", "StringValue": "wanted"}} to a topic whose sqs subscription carries FilterPolicy {"kind": ["wanted"]} is delivered to that queue within seconds (one SQS message whose Body is the SNS envelope and whose envelope Message is the published body verbatim); a publish with StringValue "unwanted" is delivered to an unfiltered twin subscription on the same topic but NOT to the filtered one, and the filtered queue's ApproximateNumberOfMessages* attributes sum to 0; after SetSubscriptionAttributes widens FilterPolicy to {"kind": ["wanted", "unwanted"]}, newly published "unwanted" messages are admitted while the earlier, publish-time-rejected message is never delivered. Each of those barriers settles in seconds on the recording, well inside the suite's 60 s check budget.

Emulator: the check is cut off — "Error: Check timed out after 60.0s" — so no barrier is reached and no assertion is graded. The subscription attributes themselves read back correctly (the FilterPolicy/no-FilterPolicy assertions precede the first delivery barrier and do not fire), so the hang is in the delivery beats, the first of which is the positive control: a publish whose message attribute kind="wanted" matches the narrow policy {"kind": ["wanted"]} must arrive on the subject queue. Hypothesis: the MessageAttributes-scoped filter-policy evaluator on an sqs subscription does not admit a matching publish (or does not admit it promptly), so the subject queue stays empty and the 120 s control poll outlives the check's budget; a slower-than-recorded fan-out to the subscribed queue would produce the same cut.

Why: a subscriber that narrows an SNS subscription with a filter policy receives nothing and no error, and because the matching case cannot be observed either, a client cannot distinguish "my filter policy is wrong" from "attribute-scoped filtering drops everything". It also leaves the stronger guarantee ungraded: if a target ever flushed a message that was rejected at publish time once the policy widened, it would deliver traffic the customer was told had been dropped.

Fix: the SNS Publish fan-out path's per-subscription filter-policy evaluation for FilterPolicyScope=MessageAttributes (match the policy against the publish's MessageAttributes and deliver matching messages to sqs endpoints promptly, evaluating only the incoming message so there is no backlog to flush when the policy is later widened), together with the sqs delivery leg of that path.

Traces: sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed.

## Evidence
Check: sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed [mismatch]

Setup: CreateTopic; two queues, each with a Policy allowing sqs:SendMessage for Service sns.amazonaws.com with ArnEquals aws:SourceArn = the topic; Subscribe the subject queue with Attributes {FilterPolicy: {"kind": ["wanted"]}, RawMessageDelivery: "false"} and the twin queue with {RawMessageDelivery: "false"} and no filter policy.

Expected (AWS): (1) Publish with MessageAttributes kind="wanted" is received on the subject queue within seconds — the positive control; (2) Publish with kind="unwanted" is received on the unfiltered twin but not on the subject, which reports a summed queue depth of 0; (3) after SetSubscriptionAttributes sets FilterPolicy {"kind": ["wanted", "unwanted"]}, a fresh kind="unwanted" publish is received on the subject, while the earlier withheld message is never received.

Actual (emulator): "Error: Check timed out after 60.0s" — the check never reaches any of those assertions, so no verdict exists for the admit, the withholding or the no-retroactive-delivery claim. The nonces, queue names and topic name in any run are per-run values, not requirements.

No open issue carries this check: 20261107T054154Z-lambda-sns-sqs-3-net-new-root-causes.md covers a FilterPolicyScope=MessageBody policy on a lambda-protocol subscription (different scope and different endpoint protocol), and 20261102T093047Z-lambda-sns-3-net-new-root-causes-a.md covers a non-JSON FilterPolicy refusal.

## Steps to Reproduce
1. git_clone the repo, then run_behavioral_suite and re-replay sns__sqs.a-message-filtered-out-at-publish-time-is-never-redelivered-when-the-policy-is-relaxed.
2. sns.CreateTopic; sqs.CreateQueue twice; for each queue read QueueArn and sqs.SetQueueAttributes with a Policy allowing sqs:SendMessage for Service sns.amazonaws.com, Resource = the queue ARN, Condition ArnEquals aws:SourceArn = the topic ARN.
3. sns.Subscribe(TopicArn, Protocol="sqs", Endpoint=<subject queue ARN>, Attributes={"FilterPolicy": "{\"kind\":[\"wanted\"]}", "RawMessageDelivery": "false"}, ReturnSubscriptionArn=True) and sns.Subscribe(... <twin queue ARN> ..., Attributes={"RawMessageDelivery": "false"}).
4. sns.Publish(TopicArn, Message=json of {"nonce": "warm-..."}, MessageAttributes={"kind": {"DataType": "String", "StringValue": "wanted"}}), then sqs.ReceiveMessage(QueueUrl=<subject>, MaxNumberOfMessages=10, WaitTimeSeconds=5) repeatedly: expect the warm-up envelope within seconds. Observed: nothing arrives and the check is killed at its 60 s ceiling before any later beat runs.
5. (Beats that never get exercised today) Publish kind="unwanted" and confirm the twin receives it and the subject does not; SetSubscriptionAttributes(FilterPolicy={"kind":["wanted","unwanted"]}); publish a fresh kind="unwanted" nonce and confirm it is admitted while the earlier withheld nonce never appears.
