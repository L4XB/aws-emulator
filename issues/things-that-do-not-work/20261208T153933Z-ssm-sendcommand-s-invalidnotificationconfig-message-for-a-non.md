Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.send-command-notification-arn-of-another-service-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.send-command-notification-arn-of-another-service-rejected|run#10|AssertionError|assert (code, message) == (
Issue-Commit: a9bef1cf542db1971a477afe2172cabba9e1356a

# ssm: SendCommand's InvalidNotificationConfig message for a non-SNS NotificationArn is still emulator-authored (re-worded, not AWS's text)

> _Note: this issue was identified against the code base at commit `a9bef1cf542db1971a477afe2172cabba9e1356a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
REOPENS 20261127T125407Z-ssm-8-causes-run-command-never-settles-for.md: its fix left the call refused. That issue's Cause 5 named exactly this refusal (SendCommand with a NotificationConfig.NotificationArn that is not an SNS topic ARN) and is marked fixed; the refusal's wording changed but still is not AWS's, so the same check still fails on the same refusal. This is not a new defect.

Cause 1 of 1: the InvalidNotificationConfig refusal message for a NotificationArn belonging to another service is emulator prose.
AWS: Smithy SSM SendCommand models InvalidNotificationConfig (client error, HTTP 400). Recorded behavior for this class: code 'InvalidNotificationConfig' with the message 'NotificationArn is invalid, should be arn:aws:sns:<region>:<accountId>:<topic>.' — the fixed text is 'NotificationArn is invalid, should be arn:aws:sns:' + the request's region + ':<accountId>:<topic>.'; the region segment is the value from the request/endpoint, while the literal '<accountId>' and '<topic>' placeholders are part of AWS's fixed text and are NOT filled in. The same request naming a real SNS topic ARN passes the notification validation and stops only at the absent instance ('InvalidInstanceId' / 'Instances not in a valid state for account'), which the emulator does get right (the control leg of this check passes).
Emulator: code 'InvalidNotificationConfig' (correct) with the message 'One or more configuration items isn't valid. Verify that a valid Amazon Resource Name (ARN) was provided for an Amazon Simple Notification Service topic.' — text AWS does not send for this class.
Why: operators and clients that match on, log, or branch over AWS's refusal text do not recognise the refusal, and the message no longer tells the caller the ARN shape SSM requires.
Fix: the NotificationConfig validator in the SendCommand handler (ops/send_command.rs) must emit AWS's fixed sentence for this class instead of a locally authored one.
Traces: ssm.send-command-notification-arn-of-another-service-rejected.

## Evidence
Check ssm.send-command-notification-arn-of-another-service-rejected:
  AssertionError: an SQS ARN as NotificationArn was refused as ('InvalidNotificationConfig', "One or more configuration items isn't valid. Verify that a valid Amazon Resource Name (ARN) was provided for an Amazon Simple Notification Service topic.")
Expected: ('InvalidNotificationConfig', 'NotificationArn is invalid, should be arn:aws:sns:<region>:<accountId>:<topic>.') with <region> replaced by the request's region and '<accountId>'/'<topic>' kept literal.
The control legs of the check pass: with an SNS topic ARN the request is refused only as ('InvalidInstanceId', 'Instances not in a valid state for account'), before and after the bad-ARN call.

## Steps to Reproduce
1. CreateTopic a topic and create a role Run Command may use to publish to it; CreateDocument a Command document.
2. SendCommand(InstanceIds=['i-0f00000000000000a'], DocumentName=<document>, ServiceRoleArn=<role arn>, NotificationConfig={NotificationArn: <the SNS topic arn>, NotificationEvents: ['All'], NotificationType: 'Command'}) — expect InvalidInstanceId / 'Instances not in a valid state for account'.
3. Repeat with NotificationArn set to 'arn:aws:sqs:<region>:<account>:<same name>'. AWS answers 400 InvalidNotificationConfig 'NotificationArn is invalid, should be arn:aws:sns:<region>:<accountId>:<topic>.'; the emulator answers the same code with 'One or more configuration items isn't valid. ...'.
