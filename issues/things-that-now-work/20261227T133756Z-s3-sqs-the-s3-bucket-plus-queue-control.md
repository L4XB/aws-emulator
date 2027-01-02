Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sqs.deploy-s3-3-drift-versioning-suspended-out-of-band s3__sqs.deploy-s3-3-notification-nonexistent-queue-rollback-rejected s3__sqs.deploy-s3-3-notification-queue-without-policy-rollback-rejected
Issue-Key: s3__sqs.deploy-s3-3-drift-versioning-suspended-out-of-band|run#11|AssertionError|assert desc["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: s3__sqs.deploy-s3-3-notification-nonexistent-queue-rollback-rejected|run#16|AssertionError|assert len(b_failed) == 1, (
Issue-Key: s3__sqs.deploy-s3-3-notification-queue-without-policy-rollback-rejected|run#20|AssertionError|assert len(b_failed) == 1, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 2396f6455a10da867f6627dcb8dc4f0da5d4ada9

# s3__sqs: the S3-bucket-plus-queue control stack rolls back on the SigV4 'expecting us-east-1' Region gate, so no bucket resource event is ever recorded for the notification-rollback checks

> _Note: this issue was identified against the code base at commit `2396f6455a10da867f6627dcb8dc4f0da5d4ada9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 3 failing checks.

Cause 1 of 1: the AWS::S3::Bucket resource of every stack in this service fails to create because the emulator's S3 refuses the handler's CreateBucket whose SigV4 credential scope names the caller's own Region, so the stack rolls back on the FIRST bucket and the second bucket's own CREATE_FAILED event never appears.
AWS: S3 authorizes a SigV4 request when the credential-scope Region equals the Region of the addressed bucket, so an AWS::S3::Bucket with no NotificationConfiguration reaches CREATE_COMPLETE and the control stack settles CREATE_COMPLETE. When a second bucket declares a NotificationConfiguration naming a queue that does not exist, or a queue whose policy does not grant s3.amazonaws.com SendMessage, only that bucket fails: DescribeStackEvents carries exactly one CREATE_FAILED event for that logical resource with the notification-specific reason ("Unable to validate the following destination configurations"), and the stack rolls back. AuthorizationHeaderMalformed (HTTP 400, <Code>AuthorizationHeaderMalformed</Code>, message "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'" — fixed text with both Regions taken from the request and from the bucket's stored location) is AWS's answer only when the two Regions differ. Smithy: s3 CreateBucket carries no us-east-1-only constraint.
Emulator: the first AWS::S3::Bucket is refused 400 AuthorizationHeaderMalformed "expecting 'us-east-1'", so the control stack settles ROLLBACK_COMPLETE with reason None instead of CREATE_COMPLETE, and in the two notification checks the stack never reaches the second bucket — DescribeStackEvents carries zero CREATE_FAILED events for it, where exactly one with the destination-validation reason is required.
Why: a client cannot deploy an S3-notification-to-SQS template at all, and the one diagnostic it would use to find out why — the per-resource CREATE_FAILED event naming the unvalidatable destination — is absent, so the real notification misconfiguration is indistinguishable from a bucket that was never attempted.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison (the Region recorded at create time and the comparison the request authorizer makes), plus CloudFormation's AWS::S3::Bucket handler and the stack-event recording for the resource that actually failed. Related open issue 20261227T121157Z-cloudformation-s3-every-s3-call-the-emulator-makes.md records the same signing cause, but its replay list names only cloudformation__s3.* checks and does not cover these.
Traces: s3__sqs.deploy-s3-3-drift-versioning-suspended-out-of-band, s3__sqs.deploy-s3-3-notification-nonexistent-queue-rollback-rejected, s3__sqs.deploy-s3-3-notification-queue-without-policy-rollback-rejected

## Evidence
s3__sqs.deploy-s3-3-drift-versioning-suspended-out-of-band:
  expected: control stack CREATE_COMPLETE
  actual:   AssertionError: control stack ended 'ROLLBACK_COMPLETE' (reason None); expected CREATE_COMPLETE

s3__sqs.deploy-s3-3-notification-nonexistent-queue-rollback-rejected and .deploy-s3-3-notification-queue-without-policy-rollback-rejected:
  expected: exactly one CREATE_FAILED stack event for the notification bucket (logical id BucketB)
  actual:   AssertionError: expected exactly one CREATE_FAILED event for BucketB, got []

## Steps to Reproduce
In a Region other than us-east-1: (a) CreateStack on a template with a single plain AWS::S3::Bucket — DescribeStacks reports ROLLBACK_COMPLETE, not CREATE_COMPLETE; (b) CreateStack on a template with two buckets where the second carries a NotificationConfiguration pointing at a queue ARN that does not exist — DescribeStackEvents carries no CREATE_FAILED event for the second bucket's logical id, because the stack already failed on the first bucket's CreateBucket with AuthorizationHeaderMalformed "expecting 'us-east-1'".
