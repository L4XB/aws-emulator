Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__kms__sqs.lifecycle-hook-to-kms-queue-rejected-until-the-role-may-use-the-key
Issue-Key: autoscaling__kms__sqs.lifecycle-hook-to-kms-queue-rejected-until-the-role-may-use-the-key|_refused#15|AssertionError|raise AssertionError(f"expected a refusal, the call was accepted: {answer!r}")
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# autoscaling PutLifecycleHook accepts a hook whose SSE-KMS target queue the supplied role cannot decrypt — no test-message publish is attempted against the queue's key

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLifecycleHook

## Description
Cause 1 of 1: PutLifecycleHook does not weigh the notification target's own encryption against the role it is handed, so a hook AWS refuses is stored and reported successful.

AWS: recorded behavior only for the message text (the Auto Scaling model declares only the query-protocol common `ValidationError` for this operation). PutLifecycleHook PUBLISHES a test notification (`"Event": "autoscaling:TEST_NOTIFICATION"`) to `NotificationTargetARN` while assuming `RoleARN`, and refuses the whole call when that publish fails. When the target is an SQS queue with SSE-KMS under a customer managed key and the role may `sqs:SendMessage` but holds no `kms:GenerateDataKey`/`kms:Decrypt` on that key, the publish fails and the call is refused HTTP 400, `Error.Code` `ValidationError`, with the message:
  `Unable to publish test message to notification target <NotificationTargetARN> using IAM role <RoleARN>. Please check your target and role configuration and try to put lifecycle hook again.`
The fixed text is `Unable to publish test message to notification target `, ` using IAM role `, and `. Please check your target and role configuration and try to put lifecycle hook again.`; the two variable parts are the `NotificationTargetARN` and `RoleARN` the request carried. The refusal is total: no hook is stored (DescribeLifecycleHooks still lists only the previously created ones) and nothing lands in the encrypted queue. Granting the role `kms:GenerateDataKey` and `kms:Decrypt` on the queue's key makes the identical call succeed and the test notification arrive.

Emulator: the call is ACCEPTED — HTTP 200 with an empty `PutLifecycleHookResponse` (`{'ResponseMetadata': {... 'HTTPStatusCode': 200, 'content-type': 'text/xml', 'content-length': '255' ...}}`) — so no refusal is raised at all. The positive control in the same check passes (a hook to an UNencrypted queue is accepted and its TEST_NOTIFICATION is delivered), which shows the test-publish path exists and works; what is missing is the key-permission leg of it: the target queue's `KmsMasterKeyId` is never resolved, and the assumed role's permissions on that key are never evaluated, so the publish that AWS fails here is treated as successful.

Why: a client that relies on PutLifecycleHook as the validation point for a lifecycle hook gets a 200 for a hook that can never deliver. The misconfiguration is discovered only much later, when a real scaling transition drops its notification instead of at the API call that AWS designed to catch it — and the stored hook makes DescribeLifecycleHooks report a working target that is not one.

Fix: the PutLifecycleHook handler's validation/test-publish step — the test notification must be published to the target as the supplied role, which means resolving an SQS target's `KmsMasterKeyId` and evaluating the role's `kms:GenerateDataKey`/`kms:Decrypt` on it (the same gate SQS applies to a SendMessage on an encrypted queue), and refusing `ValidationError` with the message above, before the hook is stored.

Traces: autoscaling__kms__sqs.lifecycle-hook-to-kms-queue-rejected-until-the-role-may-use-the-key (fails at line 232 of the check, `_refused(lambda: asg.put_lifecycle_hook(**sealed_hook))`).

## Evidence
Setup: a customer managed KMS key <keyArn>; a plain queue and a queue created with Attributes={"KmsMasterKeyId": <keyArn>}; a role trusted by autoscaling.amazonaws.com with an inline policy allowing only sqs:SendMessage and sqs:GetQueueUrl on both queue ARNs (no KMS permissions); a zero-capacity Auto Scaling group.
Positive control (passes): PutLifecycleHook(NotificationTargetARN=<plainQueueArn>, RoleARN=<roleArn>) is accepted and an autoscaling:TEST_NOTIFICATION for the group arrives in the plain queue.

The diverging call: PutLifecycleHook(AutoScalingGroupName=<group>, LifecycleHookName="to-sealed-queue", LifecycleTransition="autoscaling:EC2_INSTANCE_TERMINATING", NotificationTargetARN=<sealedQueueArn>, RoleARN=<roleArn>)

  expected: HTTP 400, Error.Code "ValidationError", Error.Message
    "Unable to publish test message to notification target <sealedQueueArn> using IAM role <roleArn>. Please check your target and role configuration and try to put lifecycle hook again."
    then DescribeLifecycleHooks lists only ["to-plain-queue"], and the encrypted queue reports
    ApproximateNumberOfMessages == "0" and ApproximateNumberOfMessagesNotVisible == "0".

  actual: HTTP 200, no error:
    AssertionError: expected a refusal, the call was accepted: {'ResponseMetadata': {'RequestId': '...', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '255', ...}, 'RetryAttempts': 0}}
  (the RequestId and date in that dict are per-run values and are not part of the requirement; the 200 status and the absence of any ValidationError are.)

Restore leg (never reached): after adding an inline policy allowing kms:GenerateDataKey and kms:Decrypt on <keyArn>, the identical PutLifecycleHook must be accepted and the TEST_NOTIFICATION must arrive in the encrypted queue carrying AccountId == <account>.

## Steps to Reproduce
1. kms:CreateKey -> <keyId>; kms:DescribeKey -> <keyArn>.
2. sqs:CreateQueue <plain> with no attributes; sqs:CreateQueue <sealed> with Attributes={"KmsMasterKeyId": <keyArn>}; read both QueueArns.
3. iam:CreateRole <role> trusting Service autoscaling.amazonaws.com for sts:AssumeRole; iam:PutRolePolicy allowing ONLY ["sqs:SendMessage","sqs:GetQueueUrl"] on the two queue ARNs (no kms:* at all).
4. Create a launch template and an Auto Scaling group with MinSize=0/MaxSize=1/DesiredCapacity=0.
5. autoscaling:PutLifecycleHook(LifecycleHookName="to-plain-queue", LifecycleTransition="autoscaling:EC2_INSTANCE_LAUNCHING", NotificationTargetARN=<plainQueueArn>, RoleARN=<roleArn>) and confirm the TEST_NOTIFICATION arrives (positive control).
6. autoscaling:PutLifecycleHook(LifecycleHookName="to-sealed-queue", LifecycleTransition="autoscaling:EC2_INSTANCE_TERMINATING", NotificationTargetARN=<sealedQueueArn>, RoleARN=<roleArn>).
   Observe HTTP 200 instead of 400 ValidationError, and DescribeLifecycleHooks now listing "to-sealed-queue".
7. Add kms:GenerateDataKey + kms:Decrypt on <keyArn> to the role and repeat step 6: AWS now accepts it and the test notification arrives in <sealed>.
