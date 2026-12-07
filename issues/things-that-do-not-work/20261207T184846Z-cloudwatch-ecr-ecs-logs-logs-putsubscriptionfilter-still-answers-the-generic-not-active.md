Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver
Issue-Key: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver|run#17|AssertionError|assert bad_msg.startswith(prefix) and bad_msg.endswith(suffix), (
Issue-Commit: 80a2f1e0888d559131ffeb0ea49084f2653ee45a

# logs PutSubscriptionFilter still answers the generic "not ACTIVE" sentence for a delivery role that may not kinesis:PutRecord, instead of the authorization detail

> _Note: this issue was identified against the code base at commit `80a2f1e0888d559131ffeb0ea49084f2653ee45a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
REOPENS 20261129T191834Z-cloudwatch-ecr-ecs-logs-logs-putsubscriptionfilter-s-refusal-for-a-delivery-role.md: its fix left the call refused.

One root cause (Cause 1 of 1), grounded in the single failing check the replay report binds to no open issue.

Cause 1 of 1: `logs:PutSubscriptionFilter` refuses a filter whose delivery role cannot write to the Kinesis destination, but answers ONE fixed sentence for the whole undeliverable class and omits the authorization detail AWS appends when the role — not the stream — is the problem. Failing check: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.

AWS: PutSubscriptionFilter validates the wiring by assuming `roleArn` and test-delivering a record to `destinationArn`, and refuses with HTTP 400 `InvalidParameterException` (Smithy, services/service-com-amazonaws-cloudwatchlogs-logs-20140328: PutSubscriptionFilter input logGroupName/filterName/filterPattern/destinationArn required, roleArn optional; modelled errors include InvalidParameterException, errorKind client, httpError 400 defaulted). The two ways that test delivery can fail carry DIFFERENT messages; the exact text is recorded behavior only. When the role exists and is assumable but its policies do not allow the destination's write action, the message is the delivery sentence followed by the authorization sentence the destination service produced. Its FIXED text is `Could not deliver test message to specified Kinesis stream. User: ` ... ` is not authorized to perform: kinesis:PutRecord on resource: ` ... ` because no identity-based policy allows the kinesis:PutRecord action`. Its VARIABLE parts come from the request and from state, never from one run: the principal between `User: ` and ` is not authorized` is the session ARN of the filter's own delivery role, `arn:aws:sts::<account-id>:assumed-role/<delivery-role-name>/<session-name>` (the session name is minted per call), and the resource is exactly the request's `destinationArn`. Only when the destination stream itself is unusable (absent, or not ACTIVE) is the message the stream-state sentence `Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.`
Emulator: both outcomes still answer the same stream-state sentence. The status and code are right (HTTP 400, `InvalidParameterException`) and the filter is correctly not stored, but the replayed message for a role holding no kinesis:PutRecord at all, against an existing and usable stream, is `Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.` — no principal, no action, no resource anywhere in the text. The check's own positive control in the same run (an otherwise identical filter whose role DOES allow kinesis:PutRecord on its own stream) is accepted and delivers, so stream state is demonstrably not the cause of the refusal. The earlier fix for this exact check therefore did not land: the call is still refused with the wrong sentence.
Why: a client wiring a log pipeline cannot tell a destination that is still coming up (retry and it will succeed) from a delivery role missing `kinesis:PutRecord` (retrying forever is useless; the policy must be changed). Because the emulator says "check if the stream is ACTIVE" for the permission case too, automation retries a configuration that can never succeed and operators investigate the stream instead of the role; the principal, action and resource AWS names are the only thing that says what to grant.
Fix: the PutSubscriptionFilter validation/refusal path of the CloudWatch Logs service — the destination-probe decision must build the refusal message from the authorization answer it already has (the delivery role's assumed-role session ARN, the destination service's write action, the destination ARN) and keep the stream-state sentence for the absent/not-ACTIVE stream case only; the unassumable-role path that shares the sentence needs the same split.
Related but NOT covering this: open issue 20261127T155721Z-iam-kinesis-lambda-logs-logs-putsubscriptionfilter-does-not-probe-the-destination-with.md (probe not performed at all) and open issue 20261204T222527Z-kinesis-logs-logs-putsubscriptionfilter-answers-the-kinesis-putrecord-authorization-sentence.md (the inverse: the authorization sentence given where AWS answers the stream-state one) describe neighbouring behavior under other services; the replay report binds neither to this check's replay key, so this failure is unowned. Fixing both must leave the split above intact in BOTH directions.
Traces: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout (1265/1450 passed; this is the only failing check the report does not mark as owned/already filed):

### cloudwatch__ecr__ecs__logs
[mismatch] cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver
Error: AssertionError: PutSubscriptionFilter must say 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<delivery-role>/'<session>' is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action', got 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.'

Expected (AWS): HTTP 400, code `InvalidParameterException`, message = fixed text `Could not deliver test message to specified Kinesis stream. User: ` + the delivery role's assumed-role session ARN + ` is not authorized to perform: kinesis:PutRecord on resource: ` + the request's `destinationArn` + ` because no identity-based policy allows the kinesis:PutRecord action`.
Actual (emulator): HTTP 400, code `InvalidParameterException` (correct), message `Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.` — the stream-state wording, although the stream exists and is usable (the permitted twin filter created in the same run is accepted and delivers through its stream).

Per-run values are not requirements: the account id, role name, session name, stream name/ARN and log-group name appearing in the recorded message are generated per run and only fill the template above.

## Steps to Reproduce
1. Create a Kinesis data stream (1 shard) and wait until it exists / is ACTIVE.
2. Create an IAM role trusted by logs.amazonaws.com with NO inline or attached policy at all (so it cannot perform kinesis:PutRecord).
3. Create a log group and a log stream in it.
4. Call logs:PutSubscriptionFilter with logGroupName=<group>, filterName=<name>, filterPattern="", destinationArn=<stream ARN>, roleArn=<the unpermitted role ARN>.
5. Observe the refusal: status 400 and code InvalidParameterException are correct, but the message is `Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.` instead of the `User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: kinesis:PutRecord on resource: <stream ARN> because no identity-based policy allows the kinesis:PutRecord action` continuation.
6. Positive control: create a second stream and a second role whose inline policy allows kinesis:PutRecord on it, and repeat step 4 against that pair — the put is accepted and a PutLogEvents event is delivered to the stream, proving stream state was never the cause of the refusal in step 5.
7. Re-replay cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.
