Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sqs.source-ip-deny-on-the-uploader-address-rejects-a-direct-send-yet-admits-the-object-created-event
Issue-Key: s3|PutBucketNotificationConfiguration|InvalidArgument
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# s3__sqs: PutBucketNotificationConfiguration refuses a valid queue destination with InvalidArgument 'Unable to validate the following destination configurations'

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketNotificationConfiguration

## Description
Cause 1 of 1: a queue destination that S3 accepts is rejected as unvalidatable.

AWS: recorded behaviour only for the validation rule (InvalidArgument with message `Unable to validate the following destination configurations` is S3's refusal when the destination queue's policy does not permit s3.amazonaws.com to send to it). When the queue policy does allow the bucket to send — which is the state under test, with only a source-address condition on the direct caller added on top — S3 accepts the configuration.

Emulator: the call was refused: `An error occurred (InvalidArgument) when calling the PutBucketNotificationConfiguration operation: Unable to validate the following destination configurations`, so the notification configuration could never be installed and the rest of the scenario (an uploader-address deny that rejects a direct send while still admitting the ObjectCreated event) is unreachable.

Why: a client that grants the standard s3.amazonaws.com send permission on its queue, plus any additional condition on other principals, cannot configure bucket notifications at all — the central S3-to-SQS wiring step fails.

Fix: the PutBucketNotificationConfiguration handler's destination validation in S3 — evaluate the queue policy for the S3 service principal only, and reserve the InvalidArgument refusal (with the message above) for a policy that genuinely denies it.

Traces: s3__sqs.source-ip-deny-on-the-uploader-address-rejects-a-direct-send-yet-admits-the-object-created-event.

## Evidence
Expected: PutBucketNotificationConfiguration accepted for a queue whose policy permits the bucket to send.
Actual: botocore.exceptions.ClientError: An error occurred (InvalidArgument) when calling the PutBucketNotificationConfiguration operation: Unable to validate the following destination configurations.

## Steps to Reproduce
1. Create a queue and set a Policy allowing s3.amazonaws.com (conditioned on the bucket's ARN/account) to sqs:SendMessage, plus a Deny on the test caller's source address for other principals.
2. Create a bucket and call PutBucketNotificationConfiguration with a QueueConfiguration for s3:ObjectCreated:* naming that queue.
3. The call is refused with InvalidArgument.
