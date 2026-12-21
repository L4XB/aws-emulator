Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.sqs#AmazonSQS
Issue-Commit: ca4d1e1d75b33638d12ffcc5d0c0730e3fb85f62

# redshift__sqs: an EventBridge target refused for a missing SQS queue policy is dead-lettered with ERROR_CODE 'NO_RESOURCE' instead of 'NO_PERMISSIONS'

> _Note: this issue was identified against the code base at commit `ca4d1e1d75b33638d12ffcc5d0c0730e3fb85f62`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: when a rule target's SQS queue carries no resource policy admitting events.amazonaws.com, EventBridge dead-letters the undeliverable event with the wrong ERROR_CODE message attribute. No open issue covers it: the two other redshift__sqs failures in this run are owned by 20261204T022259Z-redshift-sqs-a-withevent-true-data-api-statement.md, which is about the Data API's WithEvent=true event never being published, not about the dead-letter envelope's classification.
AWS: an event matched by a rule whose target cannot be written because the target queue's policy does not allow sqs:SendMessage for events.amazonaws.com is sent to the target's DeadLetterConfig.Arn queue, carrying message attributes that classify the failure — RULE_ARN (the matching rule), TARGET_ARN, ERROR_CODE and ERROR_MESSAGE. For an authorization failure the ERROR_CODE is the fixed token 'NO_PERMISSIONS'; 'NO_RESOURCE' is the token for a target that does not exist. Recorded behavior only — the EventBridge Smithy model describes DeadLetterConfig but not the dead-letter message attributes.
Emulator: the dead-letter message itself is produced and RULE_ARN is correct, but ERROR_CODE is 'NO_RESOURCE' — the target queue exists and was found; only the resource policy was missing, and granting that policy afterwards lets an identical event reach the target. So the emulator classifies an authorization refusal as a missing resource.
Why: a client triaging dead-lettered events keys on ERROR_CODE to tell 'the target is gone' from 'the target denied me'; reporting NO_RESOURCE for a policy gap points the operator at recreating a queue that is in fact present and healthy, and hides the actual permission defect.
Fix: the EventBridge target delivery/dead-letter component — the failure classifier that fills the ERROR_CODE attribute must map an SQS resource-policy denial to NO_PERMISSIONS and reserve NO_RESOURCE for a target that cannot be resolved.
Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

## Evidence
Expected: the DLQ message's MessageAttributes.ERROR_CODE.StringValue == 'NO_PERMISSIONS' (fixed token; the request/state-derived parts of the envelope are RULE_ARN/TARGET_ARN). Actual: AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE' (check line 61). RULE_ARN on the same message matched the rule, and after SetQueueAttributes granted events.amazonaws.com sqs:SendMessage the identical event was delivered to the target queue, confirming the queue existed throughout.

## Steps to Reproduce
Create two standard queues (a DLQ and a target). Grant only the DLQ a policy allowing events.amazonaws.com sqs:SendMessage scoped to the rule ARN; leave the target queue policy-less. PutRule with an event pattern, PutTargets with Arn=<target queue arn>, DeadLetterConfig={Arn:<dlq arn>} and RetryPolicy={MaximumRetryAttempts:0,MaximumEventAgeInSeconds:60}. PutEvents a matching event and ReceiveMessage on the DLQ with MessageAttributeNames=['All']: inspect ERROR_CODE.
