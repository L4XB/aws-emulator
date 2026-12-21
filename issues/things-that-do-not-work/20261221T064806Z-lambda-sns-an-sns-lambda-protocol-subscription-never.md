Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sns.lambda-success-sample-rate-zero-invokes-the-function-but-logs-no-delivery lambda__sns.resubscribing-a-function-with-another-filter-policy-rejected
Issue-Key: lambda__sns.lambda-success-sample-rate-zero-invokes-the-function-but-logs-no-delivery|run#35|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: lambda__sns.resubscribing-a-function-with-another-filter-policy-rejected|_latency#27|AssertionError|raise AssertionError(f"the matching message reached the function within {budget:.0f}s: no")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 94b85f328a492d75ad73508963f1cd29ddec3a52

# lambda__sns: an SNS lambda-protocol subscription never invokes the subscribed function, while delivery-status logging reports SUCCESS/202 against the function ARN

> _Note: this issue was identified against the code base at commit `94b85f328a492d75ad73508963f1cd29ddec3a52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Cause 1 of 1: SNS accepts a `lambda`-protocol subscription and accepts publishes to the topic, but the subscribed Lambda function is never actually invoked — nothing the handler prints ever appears in the function's own log group `/aws/lambda/<function>`. Failing check ids: lambda__sns.lambda-success-sample-rate-zero-invokes-the-function-but-logs-no-delivery, lambda__sns.resubscribing-a-function-with-another-filter-policy-rejected.

AWS: Smithy (com.amazonaws.sns) — Subscribe.Protocol accepts `lambda` and Subscribe.Endpoint is then the function ARN; Publish on a topic with such a subscription causes SNS to call lambda:Invoke asynchronously on that function with an event carrying `Records[].Sns` (MessageId, TopicArn, Message, MessageAttributes). The model itself says nothing further about the delivery mechanics, so for the invocation itself this is recorded behavior only: the recording shows the function handler running once per matching publish and emitting its own CloudWatch Logs lines in `/aws/lambda/<function>`, with `Records[0].Sns.MessageId` equal to the MessageId Publish returned and `Records[0].Sns.TopicArn` equal to the publishing topic. The recording also shows the topic's delivery-status record (written under `sns/<region>/<account>/<topic-name>` when LambdaSuccessFeedbackRoleArn is set and LambdaSuccessFeedbackSampleRate is 100) reading status SUCCESS, delivery.destination = the function ARN and delivery.statusCode = 202 — i.e. AWS logs a 202 only because it really did hand the message to Lambda.

Emulator: the subscribe, add_permission, publish and get_topic_attributes calls all succeed, and in the sample-rate check the emulator even writes the rate-100 delivery-status record with status=SUCCESS, destination=<function ARN>, statusCode=202 — but the function never runs. The check's poll of the function's log group finds no `sampled-record` line for either the rate-0 or the rate-100 message and fails with `AssertionError: the function did not receive both messages: zero=False full=False`. The second check reaches the same wall from the other direction: after the conflicting-resubscribe refusal is correctly served and the stored FilterPolicy is correctly preserved, the message matching the kept FilterPolicy never produces a `lane-record` line, and the check fails with `AssertionError: the matching message reached the function within <budget>s: no`. (In that run the remaining budget had already collapsed, so only one poll was taken; the sample-rate check polls the same path to its full 180 s deadline and still sees nothing, which is what grounds the cause.)

Why: a client that wires a Lambda function to an SNS topic — the standard SNS fan-out-to-function pattern — gets no execution at all. Worse, the emulator's delivery-status log asserts SUCCESS with HTTP 202 against the function ARN, so monitoring built on those records reports healthy delivery for messages that were never delivered. Any application logic, filter-policy behaviour, or downstream effect that depends on the function running is silently absent, and a client cannot even detect the gap from the delivery-status feed.

Fix: the SNS publish/delivery path for the `lambda` protocol — the component that resolves a subscription's endpoint to a Lambda function and performs the asynchronous invoke, plus the delivery-status writer that must only emit a SUCCESS/202 record once that invoke was actually accepted. The subscription store, the refusal semantics and the filter-policy evaluation observed in these two checks are already correct; what is missing is the invoke itself.

Traces: lambda__sns.lambda-success-sample-rate-zero-invokes-the-function-but-logs-no-delivery (assertion at check line 240, `the function did not receive both messages: zero=False full=False`, reached only after the rate-100 SUCCESS/202 record was served); lambda__sns.resubscribing-a-function-with-another-filter-policy-rejected (assertion at check line 140 via line 220, `the matching message reached the function within -2s: no`).

## Evidence
Expected (AWS, per the recording): publishing to a topic with a `lambda`-protocol subscription invokes the function, which logs one line per record into /aws/lambda/<function> carrying the published MessageId and the publishing TopicArn; a rate-100 LambdaSuccessFeedback record reads status=SUCCESS, delivery.destination=<function ARN>, delivery.statusCode=202 and corresponds to a real invoke.

Actual (emulator): Subscribe(Protocol=lambda, Endpoint=<function ARN>) returns a SubscriptionArn and Publish returns a MessageId with HTTP 200, and the delivery-status record is written as status=SUCCESS / destination=<function ARN> / statusCode=202, but the function's log group contains no handler output for any published MessageId.
  - lambda__sns.lambda-success-sample-rate-zero-invokes-the-function-but-logs-no-delivery: `AssertionError: the function did not receive both messages: zero=False full=False` after polling to the 180 s deadline.
  - lambda__sns.resubscribing-a-function-with-another-filter-policy-rejected: `AssertionError: the matching message reached the function within -2s: no` — the kept-lane publish produced no `lane-record` line.

No invocation-side divergence is reported for the control plane in either check: add_permission, subscribe (including the identical-policy idempotent resubscribe returning the same SubscriptionArn), the InvalidParameter refusal for a conflicting FilterPolicy, GetSubscriptionAttributes and ListSubscriptionsByTopic all answered as AWS does.

## Steps to Reproduce
1. Create an IAM role trusted by lambda.amazonaws.com with AWSLambdaBasicExecutionRole attached, and create a python3.13 Lambda function whose handler prints one JSON line per `event['Records']` entry including `record['Sns']['MessageId']` and `record['Sns']['TopicArn']`; wait for function_active_v2.
2. Create an SNS topic. Call lambda:AddPermission(FunctionName=<fn>, StatementId=from-topic, Action=lambda:InvokeFunction, Principal=sns.amazonaws.com, SourceArn=<topic ARN>).
3. Call sns:Subscribe(TopicArn=<topic>, Protocol='lambda', Endpoint=<function ARN>, ReturnSubscriptionArn=True).
4. Call sns:Publish(TopicArn=<topic>, Message='probe') and note the MessageId.
5. Poll logs:FilterLogEvents(logGroupName='/aws/lambda/<fn>', filterPattern='"<MessageId>"'). Observed: no events, indefinitely — the function was never invoked. Expected: one handler line naming that MessageId and the topic ARN.
6. For the false-SUCCESS half: create the topic with Attributes LambdaSuccessFeedbackRoleArn=<sns-trusted role allowing logs:CreateLogGroup/CreateLogStream/PutLogEvents> and LambdaSuccessFeedbackSampleRate='100', repeat steps 3-4, then read the group `sns/<region>/<account>/<topic-name>`. Observed: a record with status=SUCCESS, delivery.destination=<function ARN>, delivery.statusCode=202 even though step 5 shows the function never ran.
