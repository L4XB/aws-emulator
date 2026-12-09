Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__sqs.lifecycle-hook-queue-policy-deny-of-the-role-rejected-until-removed autoscaling__sqs.lifecycle-hook-refused-while-the-queue-policy-denies-its-role-and-accepted-once-removed autoscaling__sqs.notification-configuration-with-a-queue-arn-rejected-while-a-lifecycle-hook-accepts-it autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected
Issue-Key: autoscaling__sqs.lifecycle-hook-queue-policy-deny-of-the-role-rejected-until-removed|_refused#17|AssertionError|raise AssertionError(f"expected a refusal, the call was accepted: {answer!r}")
Issue-Key: autoscaling__sqs.lifecycle-hook-refused-while-the-queue-policy-denies-its-role-and-accepted-once-removed|_refused#26|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: autoscaling__sqs.notification-configuration-with-a-queue-arn-rejected-while-a-lifecycle-hook-accepts-it|run#13|AssertionError|assert masked == want, f"a queue ARN as TopicARN should be refused with {want!r}, got {masked!r}"
Issue-Key: autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected|_refused#18|AssertionError|raise AssertionError(f"expected a refusal, the call was accepted: {answer!r}")
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# autoscaling__sqs: 3 causes — notification-target reachability is never verified, the queue-ARN-as-TopicARN refusal is re-worded, and a predictive-scaling expression with an undefined metric Id is accepted

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLifecycleHook

## Description
Three net-new root causes in the Auto Scaling notification-target and scaling-policy validation surface, grounded in failing behavioral checks under the `autoscaling__sqs` heading. They are independent and each must be closed before this issue is submitted. The Auto Scaling Smithy model was not readable from this checkout (the expected services/service-com-amazonaws-autoscaling-autoscaling/smithy-model/*.json path did not resolve), so the AWS side of each cause is stated as recorded behavior only, taken from the recorded response of each check.

--- Cause 1 of 3: PutLifecycleHook accepts a hook whose target queue's policy explicitly denies the supplied role ---
AWS: recorded behavior only. PutLifecycleHook validates the notification target before storing the hook by publishing a test message to it with the supplied NotificationTargetARN/RoleARN pair. When the target queue's resource policy carries an explicit Deny for that role, the call is REFUSED (a 400 ValidationError whose message is the target-publish failure, fixed text "Unable to publish test message to notification target" followed by the target ARN and the underlying refusal), and no hook is created; once the denying statement is removed, the identical call is accepted and the hook is listed. The refusal is what distinguishes a mis-permissioned hook from a working one at configuration time.
Emulator: answers 200 with an empty body (content-type text/xml, content-length 255) and stores the hook, performing no publish attempt against the target at all. Both checks stop at that accepted call.
Why: the whole value of the hook's target validation is that a mis-permissioned hook is caught when it is configured, not when a scaling event is silently dropped hours later. A caller relying on the refusal to gate its deployment proceeds with a hook that can never deliver, and the negative case is indistinguishable from the positive one.
Fix: the PutLifecycleHook handler's notification-target validation — it must attempt the test publish to the NotificationTargetARN using the supplied RoleARN, evaluate the target queue's resource policy (including explicit Deny statements naming that role), and refuse with the ValidationError target-publish message instead of storing the hook. Related but distinct open issue: 20261209T092330Z-autoscaling-kms-sqs-autoscaling-putlifecyclehook-accepts-a-hook-whose-sse-kms.md covers the same missing test-publish for an SSE-KMS target the role cannot decrypt; this cause is the queue-policy Deny path and is reported separately because the suite lists it under a different heading and a different pair of checks.
Traces: autoscaling__sqs.lifecycle-hook-queue-policy-deny-of-the-role-rejected-until-removed, autoscaling__sqs.lifecycle-hook-refused-while-the-queue-policy-denies-its-role-and-accepted-once-removed.

--- Cause 2 of 3: PutNotificationConfiguration's refusal of a queue ARN as TopicARN is re-worded with an emulator-authored message ---
AWS: recorded behavior only. A notification configuration whose TopicARN is an SQS queue ARN is refused with code ValidationError and the message Auto Scaling surfaces from the downstream SNS call: fixed text "Invalid parameter: TopicArn (Service: Sns, Status Code: 400, Request ID: " + ")" + " (SDK Attempt Count: " + ")", whose only variable parts are the downstream request id and the attempt count (both per-run values). The error code the emulator returns (ValidationError) already matches; only the message diverges. The differential leg of the check is that a lifecycle hook ACCEPTS the same queue ARN as its notification target, so the refusal must be specific to PutNotificationConfiguration's TopicARN.
Emulator: answers ValidationError with its own sentence, "Invalid TopicARN: <the queue ARN supplied>" — a message that names the parameter differently, exposes the supplied value, and carries none of the downstream-service framing AWS passes through.
Why: the message is the only signal distinguishing "Auto Scaling asked SNS and SNS rejected the ARN" from a local parameter check. Clients and operators that match on the "Invalid parameter: TopicArn (Service: Sns ...)" wording — the form every Auto Scaling SDK surfaces — do not recognise the emulator's sentence, and tooling that parses the embedded service/status fields finds nothing.
Fix: the PutNotificationConfiguration handler's TopicARN validation and its error formatter — emit the pass-through SNS ValidationError message with the downstream request id and attempt count filled in from the call it makes.
Traces: autoscaling__sqs.notification-configuration-with-a-queue-arn-rejected-while-a-lifecycle-hook-accepts-it.

--- Cause 3 of 3: PutScalingPolicy accepts a predictive-scaling metric-math expression that references an undefined metric Id ---
AWS: recorded behavior only. A predictive scaling policy whose customized capacity/load metric specification is metric math must have every Id referenced by an Expression defined among the data queries in the same specification. A policy whose expression names an Id that is not defined is REFUSED (a 400 ValidationError) and no policy is created, so nothing is listed and no PolicyARN is returned.
Emulator: answers 200 and creates the policy, returning a PolicyARN of the form arn:aws:autoscaling:<region>:<account>:scalingPolicy:<uuid>:autoScalingGroupName/<group>/policyName/<policy> with an empty Alarms list.
Why: an unresolvable expression cannot be evaluated, so the accepted policy is dead configuration that silently never scales. A caller relying on the refusal to catch a typo in a metric Id at configuration time ships the typo, and the policy exists where AWS would have none — a subsequent describe/delete flow diverges too.
Fix: the PutScalingPolicy handler's predictive-scaling validation — resolve every Id referenced by an Expression against the metric data queries of the same metric specification and refuse the policy with ValidationError when a reference is undefined, before any policy state is written.
Traces: autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): autoscaling__sqs 3/7 (43%), 4 failed. None of these four checks is marked ALREADY FILED or OWNED.

Cause 1 — hook accepted where AWS refuses:
  [mismatch] autoscaling__sqs.lifecycle-hook-queue-policy-deny-of-the-role-rejected-until-removed
    "AssertionError: expected a refusal, the call was accepted: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '255', ...}}}"
    The check's expected refusal text is the target-publish failure, keyed on "Unable to publish test message to notification target".
  [mismatch] autoscaling__sqs.lifecycle-hook-refused-while-the-queue-policy-denies-its-role-and-accepted-once-removed
    "AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}"

Cause 2 — re-worded refusal:
  [mismatch] autoscaling__sqs.notification-configuration-with-a-queue-arn-rejected-while-a-lifecycle-hook-accepts-it
    expected ('ValidationError', 'Invalid parameter: TopicArn (Service: Sns, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)')  [the check masks the per-run request id and attempt count]
    got      ('ValidationError', 'Invalid TopicARN: arn:aws:sqs:us-west-2:000000000000:sim2real-xsvc-asgq-<id>')

Cause 3 — undefined metric Id accepted:
  [mismatch] autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected
    "AssertionError: expected a refusal, the call was accepted: {'PolicyARN': 'arn:aws:autoscaling:us-west-2:000000000000:scalingPolicy:00000004-0000-4000-8000-000000000004:autoScalingGroupName/sim2real-xsvc-pred-asg-<id>/policyName/queue-backlog-typo', 'Alarms': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}"
    required: a 400 ValidationError and no policy created.

Group names, policy names, queue ARNs, request ids and the generated policy ARN quoted are this run's values; the requirements are the refusal (status + code) and, for Cause 2, the message template whose request id and attempt count are per-run.

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Replay the behavioral suite (simparity-behavioral-aws-v1) and look at the `### autoscaling__sqs` section.
3. Cause 1 — re-replay autoscaling__sqs.lifecycle-hook-queue-policy-deny-of-the-role-rejected-until-removed and autoscaling__sqs.lifecycle-hook-refused-while-the-queue-policy-denies-its-role-and-accepted-once-removed: create a queue whose policy explicitly Denies sqs:SendMessage to the hook role, then call PutLifecycleHook with that queue as NotificationTargetARN and that role as RoleARN. The call must be refused with ValidationError whose message is the "Unable to publish test message to notification target" failure and no hook may be created (DescribeLifecycleHooks lists none); after the denying statement is removed the identical call must be accepted and the hook listed.
4. Cause 2 — re-replay autoscaling__sqs.notification-configuration-with-a-queue-arn-rejected-while-a-lifecycle-hook-accepts-it: PutNotificationConfiguration with TopicARN set to an SQS queue ARN. Expect ValidationError with message "Invalid parameter: TopicArn (Service: Sns, Status Code: 400, Request ID: <downstream request id>) (SDK Attempt Count: <n>)"; the same queue ARN used as a lifecycle hook's notification target must still be accepted.
5. Cause 3 — re-replay autoscaling__sqs.predictive-backlog-per-instance-expression-with-undefined-id-rejected: PutScalingPolicy with PolicyType PredictiveScaling whose customized capacity metric specification is metric math containing an Expression referencing an Id that is not defined among its data queries. Expect a 400 ValidationError and no PolicyARN, and DescribePolicies must list no such policy.
