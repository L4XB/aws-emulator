Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery
Issue-Key: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery|_poll_for_notification#21|Timeout|time.sleep(interval_s)
Issue-Commit: 5e2c4374a7fef937db9f793999f2928f525b2ff4

# cloudwatch__sns: a CFN-deployed alarm's AlarmActions publish never reaches its SNS topic's SQS subscriber, so the topic-policy negative-delivery scenario reaches no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `5e2c4374a7fef937db9f793999f2928f525b2ff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetAlarmState

## Description
Cause 1 of 1: a CloudFormation-deployed AWS::CloudWatch::Alarm driven to ALARM by SetAlarmState does not deliver its AlarmActions notification through the subscribed SNS topic into the subscribed SQS queue, so the scenario that grades the SNS topic-policy publish boundary produces no observation at all and the check is still polling when the harness deadline arrives.

AWS: Smithy (com.amazonaws.cloudwatch) SetAlarmState — "Temporarily sets the state of an alarm for testing purposes. When the updated state differs from the previous value, the action configured for the appropriate state is invoked. For example, if your alarm is configured to send an Amazon SNS message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an SNS message." Its modeled errors are InvalidFormatFault (400) and ResourceNotFound (404); the success response is 200 with an empty body. So on AWS, for the control stack (topic left with its default access policy) one ReceiveMessage on the subscribed queue returns, within seconds, an SNS envelope whose Message parses to the alarm JSON carrying AlarmName = the alarm named in the request and NewStateValue = "ALARM" (those member names are the fixed text; the alarm name and the state come from the request). For the twin stack, whose AWS::SNS::TopicPolicy grants only SNS:Subscribe/SNS:Receive/SNS:GetTopicAttributes and omits Publish, nothing is delivered — CloudWatch's publish to that topic is refused by the topic policy and the queue stays empty for the whole absence window.

Emulator: SetAlarmState is accepted for both alarms, but no notification is ever observed on either queue. The positive control's poll for an SQS message never returns one, so the check never reaches its first assertion ("positive control: expected the notification to be delivered") and is cut with "Check timed out after 60.0s". Because the control never delivers, whether the emulator honours or ignores the restrictive topic policy cannot be observed either: an over-permissive publish and a dead publish path are indistinguishable.

Why: a client wiring an alarm's AlarmActions to an SNS topic with an SQS subscriber — the standard CloudWatch alerting path — gets no notification and no error, so alerting looks configured and is silently inert; and a client relying on a topic policy that omits Publish to block alerting gets no evidence that the boundary is enforced.

Fix: the CloudWatch alarm state-transition/action-invocation path (SetAlarmState must invoke the new state's configured actions and publish to every AlarmActions topic ARN), the SNS publish path's topic-policy authorization for the cloudwatch principal, and the CFN AWS::CloudWatch::Alarm / AWS::SNS::TopicPolicy handlers that must make the deployed alarm and policy effective.

Note: open issue 20261126T150900Z-cloudwatch-sns-the-cfn-deployed-alarm-sns-sqs.md describes the same symptom for this check, but the replay report does not mark this failure as owned by it (its recorded replay key no longer matches the failing frame), so this failure is re-filed here with the current replay key; a fixer should treat the two as one root cause. Adjacent open issues that do not cover this check: 20261125T151059Z (DisableAlarmActions suppression scenario) and 20261125T205149Z (a breaching metric series never reaching ALARM).

Traces: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery.

## Evidence
Check: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery [mismatch]

Expected (AWS): after cloudwatch.SetAlarmState(AlarmName=<control stack alarm>, StateValue="ALARM", StateReason=...), sqs.ReceiveMessage on the control stack's queue returns an SNS envelope whose Message parses to JSON with AlarmName = <control stack alarm> and NewStateValue = "ALARM", within seconds; the twin queue, whose AWS::SNS::TopicPolicy omits Publish, yields no message for the whole absence window.

Actual (emulator): neither queue ever yields a message. The suite reports, under ### cloudwatch__sns, "[mismatch] cfn-alarm-missing-sns-topic-policy-no-delivery — Error: Check timed out after 60.0s": the positive-control assertion is never reached and the negative assertion ("expected NO delivery when the SNS topic's access policy omits Publish permission") is never graded. Stack names, topic/queue/alarm names and message ids in any single run are per-run values, not requirements.

## Steps to Reproduce
1. git_clone the repo, then run_behavioral_suite and re-replay cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery.
2. CreateStack with a template containing AWS::SQS::Queue, AWS::SNS::Topic, AWS::SNS::Subscription (Protocol "sqs", Endpoint = Fn::GetAtt Queue.Arn), an AWS::SQS::QueuePolicy allowing sqs:SendMessage for Service sns.amazonaws.com with ArnEquals aws:SourceArn = the topic, and an AWS::CloudWatch::Alarm whose AlarmActions = [{"Ref": "Topic"}]; wait for CREATE_COMPLETE. Outputs expose the queue URL.
3. Deploy a second, identical stack that additionally declares an AWS::SNS::TopicPolicy granting only SNS:Subscribe/SNS:Receive/SNS:GetTopicAttributes (no Publish).
4. cloudwatch.SetAlarmState(AlarmName=<restricted stack alarm>, StateValue="ALARM", StateReason="negative: no publish permission").
5. cloudwatch.SetAlarmState(AlarmName=<control stack alarm>, StateValue="ALARM", StateReason="positive control").
6. sqs.ReceiveMessage(QueueUrl=<control stack queue>, MaxNumberOfMessages=10, WaitTimeSeconds=5) repeatedly: expect one SNS envelope whose Message has NewStateValue="ALARM" and AlarmName = the control alarm. Observed: no message on either queue until the check's deadline.
