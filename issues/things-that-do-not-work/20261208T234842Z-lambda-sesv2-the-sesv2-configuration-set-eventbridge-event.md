Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sesv2.sesv2-eventbridge-rule-missing-resource-policy-negative lambda__sesv2.sesv2-eventbridge-wrong-event-pattern-negative
Issue-Key: lambda__sesv2.sesv2-eventbridge-rule-missing-resource-policy-negative|_drain_for#10|Timeout|resp = sqs.receive_message(
Issue-Key: lambda__sesv2.sesv2-eventbridge-wrong-event-pattern-negative|_drain_for#11|Timeout|resp = sqs.receive_message(
Issue-Commit: 3380d8ce27dcc13133db8100e45726018285743b

# lambda__sesv2: the SESv2 configuration-set EventBridge event-destination negatives never reach a verdict — both checks are cut off at the 60 s budget

> _Note: this issue was identified against the code base at commit `3380d8ce27dcc13133db8100e45726018285743b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEmail

## Description
Cause 1 of 1: a SendEmail through a configuration set whose event destination is EventBridge produces no observable "Email Sent" event, so neither the negative legs nor their positive controls ever settle. Two checks are grounded in this one cause.

AWS: recorded behavior only — the recording completes both flows, and the model states nothing about the timing. The behavior the recording shows: CreateConfigurationSetEventDestination with an EventBridgeDestination and MatchingEventTypes [SEND] makes a subsequent SendEmail through that configuration set publish one event onto the default event bus with source "aws.ses" and detail-type "Email Sent". An EventBridge rule whose pattern matches that source/detail-type, with a Lambda target that holds a lambda:InvokeFunction grant for principal events.amazonaws.com scoped to the rule ARN, invokes the target. Two refusals of delivery are expected and are what these checks grade: a matching rule whose Lambda target has NO such grant invokes nothing, and a rule whose detail-type does not match (for example ["Email Clicked"] for a plain SendEmail) invokes nothing even when the grant is present. In both checks a positive control on the SAME rule/target then does invoke, proving only the grant or only the pattern blocked delivery.

Emulator: neither check captured anything. Both report only `Error: Check timed out after 60.0s`. Hypothesis (neither the model nor the recording states which): SESv2 emits no event at all for an EventBridge event destination, so each check's positive control polls its relay queue to the end of the budget and the absence legs — bounded at 75 s of draining each, already longer than the whole budget the emulator leaves them — can never complete either.

Why: a client wiring SES delivery events to EventBridge receives nothing, and the over-permissive case it most needs covered (a Lambda target invoked without an EventBridge invoke grant, or on a non-matching pattern) is ungraded, so an emulator that wrongly invoked the target would look the same as one that correctly did not.

Fix: the SESv2 send path's event-destination publication — a configuration set with an EventBridgeDestination matching SEND must emit the aws.ses / "Email Sent" event onto the default bus on SendEmail — together with the EventBridge rule-to-Lambda-target delivery path's resource-policy check for principal events.amazonaws.com.

Traces: lambda__sesv2.sesv2-eventbridge-rule-missing-resource-policy-negative and lambda__sesv2.sesv2-eventbridge-wrong-event-pattern-negative. Not covered by the open 20261107T091747Z-lambda-sesv2-five-cloudformation-deployed-sesv2-lambda-checks.md (CloudFormation-deployed SESv2+Lambda stacks, different checks and replay keys), nor by 20261026T065823Z-sesv2-sns-sqs-ses-publishes-no-events-to.md (SNS event destination) or 20261026T031713Z-cloudwatch-ses-sesv2-createconfigurationseteventdestination-is-an-unimplemented-scaffold.md (CloudWatch destination); none of those carries either replay key here.

## Evidence
Expected (AWS / the recording): after CreateConfigurationSetEventDestination with an EventBridgeDestination for [SEND] and a SendEmail through that configuration set —
- rule matching {"source":["aws.ses"],"detail-type":["Email Sent"]} with a Lambda target and NO lambda AddPermission for events.amazonaws.com: the relay queue drains empty; after AddPermission on the same rule/target a resend yields a relayed event.
- rule matching {"source":["aws.ses"],"detail-type":["Email Clicked"]} with the grant present: the relay queue drains empty; a second rule on the same function whose pattern matches yields a relayed event.

Actual (emulator): neither leg nor control was observed. Both checks output only:
  Error: Check timed out after 60.0s

## Steps to Reproduce
1. Verify a sender identity; create an SQS relay queue, an execution role and a python Lambda that relays its event into that queue.
2. CreateConfigurationSet and CreateConfigurationSetEventDestination with an EventBridgeDestination, MatchingEventTypes [SEND].
3. PutRule with {"source":["aws.ses"],"detail-type":["Email Sent"]} and PutTargets naming the Lambda; deliberately omit lambda AddPermission for events.amazonaws.com (check 1). For check 2, use detail-type ["Email Clicked"] WITH the AddPermission.
4. SendEmail to success@simulator.amazonses.com through the configuration set.
5. Drain the relay queue and assert no event; then add the grant (check 1) / add a matching rule (check 2), resend, and assert an event arrives.
6. Observe that neither leg completes and both checks are cut off at the 60 s budget.
7. Re-replay both check ids in trace_ids.
