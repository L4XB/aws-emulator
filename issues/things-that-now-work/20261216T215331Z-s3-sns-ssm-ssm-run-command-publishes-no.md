Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sns__ssm.window-run-command-task-writes-output-to-bucket-and-summary-to-topic s3__sns__ssm.send-command-output-reaches-bucket-and-success-reaches-topic s3__sns__ssm.send-command-notification-filtered-to-failed-withholds-success-negative
Issue-Key: s3__sns__ssm.window-run-command-task-writes-output-to-bucket-and-summary-to-topic|run#60|AssertionError|raise AssertionError("no summary for the task's command reached the topic's queue")
Issue-Key: s3__sns__ssm.send-command-output-reaches-bucket-and-success-reaches-topic|run#48|Timeout|for msg in sqs.receive_message(QueueUrl=queue, MaxNumberOfMessages=10,
Issue-Key: s3__sns__ssm.send-command-notification-filtered-to-failed-withholds-success-negative|_drain#40|Timeout|return out
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# s3__sns__ssm: SSM Run Command publishes no command notifications to its NotificationConfig SNS topic (SendCommand and maintenance-window RUN_COMMAND tasks alike)

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1 — Run Command's notification path publishes nothing.
AWS: a command run with NotificationConfig (NotificationArn naming an SNS topic, NotificationType Command, NotificationEvents listing e.g. Success or Failed) publishes a command summary to that topic for each configured event — and only for those events, so a command listing only Failed publishes nothing when it succeeds while its Success-listing twin on the same topic is delivered. The same holds for a RUN_COMMAND task registered on a maintenance window: when the window runs, the task's command publishes its Success summary to the topic (naming the output bucket) as well as writing stdout to S3.
Emulator: recorded behavior only — no summary reaches a queue subscribed to the notification topic in any of the three scenarios: the maintenance-window check fails outright with 'no summary for the task's command reached the topic's queue', and the two SendCommand checks are cut at the 60 s ceiling still waiting.
Why: a client that drives its automation from Run Command notifications (rather than polling ListCommandInvocations) never learns that a command finished, so the event-driven half of an SSM integration cannot run; the negative case — a Failed-only filter withholding a success notice — is equally unverifiable, since nothing is ever published either way.
Fix: the command-notification publish path in the SSM Run Command engine (SendCommand's NotificationConfig and the maintenance-window RUN_COMMAND task that reuses it).
Traces: s3__sns__ssm.window-run-command-task-writes-output-to-bucket-and-summary-to-topic, s3__sns__ssm.send-command-output-reaches-bucket-and-success-reaches-topic, s3__sns__ssm.send-command-notification-filtered-to-failed-withholds-success-negative.

## Evidence
"no summary for the task's command reached the topic's queue" (maintenance-window task); the two SendCommand checks were cut by 'Check timed out after 60.0s' while waiting for the Success summary and for the Failed-filter negative, with no notification observed in any of the three.

## Steps to Reproduce
1. Create a bucket, a topic with a subscribed queue, an instance profile and a managed node.
2. SendCommand(DocumentName='AWS-RunShellScript', OutputS3BucketName=<bucket>, NotificationConfig={'NotificationArn': <topic>, 'NotificationType': 'Command', 'NotificationEvents': ['Success']}) and wait for the summary on the queue — nothing arrives.
3. Repeat with NotificationEvents=['Failed'] on a command that succeeds (nothing should arrive) alongside the Success twin (which should) — neither is distinguishable because nothing is published.
4. RegisterTaskWithMaintenanceWindow(TaskType='RUN_COMMAND', with the same NotificationConfig) on a one-time window and wait for the window to run — stdout is expected in the bucket and a Success summary on the topic; the summary never arrives.
