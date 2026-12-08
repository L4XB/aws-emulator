Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sesv2.sesv2-eventbridge-rule-missing-resource-policy-negative lambda__sesv2.sesv2-eventbridge-wrong-event-pattern-negative
Issue-Key: lambda__sesv2.sesv2-eventbridge-rule-missing-resource-policy-negative|_drain_for#10|Timeout|resp = sqs.receive_message(
Issue-Key: lambda__sesv2.sesv2-eventbridge-wrong-event-pattern-negative|_drain_for#11|Timeout|resp = sqs.receive_message(
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# sesv2 -> EventBridge -> Lambda: both negative-delivery scenarios reach no verdict (checks killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEmail

## Description
Cause 1 of 2: the missing-lambda:InvokeFunction-grant negative scenario never converges.
AWS: recorded behavior only — in the recording, a SESv2 send through a configuration set with an EventBridge event destination emits an 'Email Sent' event (source aws.ses); an EventBridge rule whose Lambda target has NO lambda:InvokeFunction grant for events.amazonaws.com never invokes it, and after AddPermission is granted on the same rule and target the next matching event DOES invoke it (the relay function writes to its queue). Both legs complete inside the budget.
Emulator: 'Check timed out after 60.0s' — no invocation, no refusal and no event evidence are produced, so the grant boundary is unobservable.
Why: a caller cannot tell whether the target permission is enforced, ignored, or whether SES events are emitted at all; the positive control never arrives either, so nothing downstream of a SESv2 send can be relied on.
Fix: the SESv2 configuration-set EventBridge event emission and the EventBridge rule-target invocation path (including the Lambda resource-policy check for principal events.amazonaws.com). The replay output gives no narrower diagnosis than 'no verdict within the budget'.
Traces: lambda__sesv2.sesv2-eventbridge-rule-missing-resource-policy-negative.

Cause 2 of 2: the wrong-event-pattern negative scenario never converges.
AWS: recorded behavior only — in the recording, a rule whose pattern requires a detail-type SES does not emit for a plain SendEmail ('Email Clicked') does not invoke its permitted Lambda target, while a second rule on the same function whose pattern matches ('Email Sent') does, proving only the pattern mismatch blocked delivery.
Emulator: 'Check timed out after 60.0s' — the matching rule's delivery (the positive control) never arrives, so the pattern-mismatch contract cannot be graded.
Why: pattern matching on SES events is unverifiable; a rule that matches everything and a pipeline that delivers nothing look the same to a client.
Fix: same components as cause 1 — SESv2 event emission into EventBridge and EventBridge pattern matching/target delivery for aws.ses events.
Traces: lambda__sesv2.sesv2-eventbridge-wrong-event-pattern-negative.

Open issue 20261107T091747Z-lambda-sesv2-five-cloudformation-deployed-sesv2-lambda-checks.md reports CloudFormation-deployed SESv2 Lambda checks not completing; it does not carry these two checks' replay keys, so they are filed here.

## Evidence
Both checks report only 'Error: Check timed out after 60.0s' in the replay output. lambda__sesv2.sesv2-eventbridge-rule-missing-resource-policy-negative (GROUP permission-boundary) creates a verified sender identity, relay queue/role/function, a configuration set with an EventBridge destination for SEND and a rule, then waits for the ungranted-then-granted differential. lambda__sesv2.sesv2-eventbridge-wrong-event-pattern-negative does the same with a mismatched rule ('Email Clicked') plus a matching rule. Neither reached an assertion.

## Steps to Reproduce
1. Verify a sender identity; create a relay SQS queue, role and Lambda; create a SESv2 configuration set with an EventBridge event destination enabled for SEND.
2. Cause 1: create an EventBridge rule on {source: aws.ses, detail-type: Email Sent} targeting the function WITHOUT a lambda:InvokeFunction grant for events.amazonaws.com, SendEmail through the configuration set, then add the grant and send again.
3. Cause 2: create a rule on detail-type 'Email Clicked' and a second rule on 'Email Sent', both targeting the permitted function, then SendEmail.
4. Both scenarios run past 60 s without producing any delivery or non-delivery evidence.
