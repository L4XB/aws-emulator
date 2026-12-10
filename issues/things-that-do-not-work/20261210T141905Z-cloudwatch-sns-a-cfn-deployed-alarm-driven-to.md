Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery
Issue-Key: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery|_poll_for_notification#21|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: e820faef5d2a09202f966768a9707d0d62656018

# cloudwatch__sns: a CFN-deployed alarm driven to ALARM by SetAlarmState delivers no AlarmActions notification through its SNS topic to SQS, so the topic-policy negative-delivery scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `e820faef5d2a09202f966768a9707d0d62656018`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetAlarmState

## Description
Cause 1 of 1: a CloudFormation-deployed AWS::CloudWatch::Alarm whose AlarmActions name an SNS topic with an SQS subscription produces NO notification when SetAlarmState drives it to ALARM. The check that grades the SNS topic-policy publish boundary therefore never reaches either of its assertions and is cut at the harness deadline.

NOTE: this re-observes the still-open issue 20261126T150900Z-cloudwatch-sns-the-cfn-deployed-alarm-sns-sqs.md, which carries the same check id but was NOT marked OWNED/ALREADY FILED by this replay (its recorded Issue-Key frame no longer matches the replay key), so it is filed again here rather than dropped. A fixer should close the two together.

AWS: Smithy (com.amazonaws.cloudwatch) SetAlarmState — input AlarmName (required, length 1..255), StateValue (required, enum), StateReason (required, length 0..1023), StateReasonData (length 0..4000); output is empty (HTTP 200, empty body); the only modeled errors are InvalidFormatFault (awsQueryError InvalidFormat, 400) and ResourceNotFound (404). Its documentation states that temporarily setting the state invokes the action configured for that state — "if your alarm is configured to send an Amazon SNS message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an SNS message". So on AWS the control stack (topic with the default policy) yields, within seconds, one SQS message whose Body is the SNS envelope and whose envelope Message parses to alarm JSON with AlarmName = the alarm's name (a request value) and NewStateValue = "ALARM" (fixed text for this transition); the twin stack, whose AWS::SNS::TopicPolicy grants only SNS:Subscribe/SNS:Receive/SNS:GetTopicAttributes and omits Publish, yields nothing because the topic policy refuses CloudWatch's publish.

Emulator: both SetAlarmState calls are accepted (200, empty body — that part matches), but no notification is ever observed on EITHER queue. The control queue's repeated ReceiveMessage long-polls return no message at all, so the positive-control assertion ("positive control: expected the notification to be delivered") is never reached and the negative assertion ("expected NO delivery when the SNS topic's access policy omits Publish permission") is never graded; the replay reports only `Error: Check timed out after 60.0s`. The alarm -> SNS -> SQS chain settles on nothing, so whether the restrictive topic policy is honoured or ignored is unobservable.

Why: a client using the standard CloudWatch alerting path (AlarmActions -> SNS topic -> SQS subscriber), deployed by CloudFormation, gets silence: alerting looks configured and is inert, and no test of a topic policy that withholds Publish can distinguish a correctly blocked publish from a never-attempted one, so an overly-permissive publish would also go unnoticed.

Fix: the CloudWatch alarm state-transition / action-invocation path (SetAlarmState must invoke the actions configured for the new state and publish to every ARN in AlarmActions), the SNS publish path's topic-policy authorization for the cloudwatch service principal, and the CFN AWS::CloudWatch::Alarm / AWS::SNS::TopicPolicy resource handlers that must make the deployed alarm's actions and the deployed topic policy effective.

Traces: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery.

## Evidence
Expected (AWS): after cloudwatch.SetAlarmState(AlarmName=<control alarm>, StateValue="ALARM", StateReason=...), sqs.ReceiveMessage on the control stack's queue returns, within seconds, one message whose Body is an SNS envelope whose "Message" field parses to JSON containing AlarmName = <control alarm> and NewStateValue = "ALARM"; the restricted stack's queue (AWS::SNS::TopicPolicy omitting Publish) stays empty for the whole absence window.

Actual (emulator): SetAlarmState returns 200 for both alarms, and neither queue ever yields a message. Replay output under '### cloudwatch__sns': '[mismatch] cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery — Error: Check timed out after 60.0s'. No delivery, no absence verdict; the control poll (90 s budget) returns nothing.

## Steps to Reproduce
1. cloudformation.CreateStack with a template containing AWS::SQS::Queue, AWS::SNS::Topic, AWS::SNS::Subscription (Protocol "sqs", Endpoint = Fn::GetAtt Queue.Arn), an AWS::SQS::QueuePolicy allowing sqs:SendMessage from Principal Service sns.amazonaws.com, and an AWS::CloudWatch::Alarm with AlarmActions = [{"Ref": "Topic"}], Namespace "sim2real/behavioral", MetricName "check", Statistic Average, Period 60, EvaluationPeriods 1, Threshold 1, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching; Outputs QueueUrl/TopicArn. Wait for CREATE_COMPLETE.
2. Deploy a second, identical stack that additionally declares an AWS::SNS::TopicPolicy on its topic granting only SNS:Subscribe, SNS:Receive and SNS:GetTopicAttributes (no SNS:Publish).
3. cloudwatch.SetAlarmState(AlarmName=<restricted stack's alarm>, StateValue="ALARM", StateReason="negative: no publish permission").
4. cloudwatch.SetAlarmState(AlarmName=<control stack's alarm>, StateValue="ALARM", StateReason="positive control").
5. sqs.ReceiveMessage(QueueUrl=<control stack's QueueUrl>, MaxNumberOfMessages=10, WaitTimeSeconds=5) in a loop: expect one SNS envelope whose Message has NewStateValue="ALARM". Observed: no message on either queue until the check's deadline.
