Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver
Issue-Key: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver|run#17|AssertionError|assert bad_msg.startswith(prefix) and bad_msg.endswith(suffix), (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 15691492992fabcf7254e48c5d19c5176c92d562

# cloudwatch__ecr__ecs__logs: REOPENS — PutSubscriptionFilter's delivery-test refusal for a role without kinesis:PutRecord is back to the stream-state sentence instead of AWS's authorization message (1 cause)

> _Note: this issue was identified against the code base at commit `15691492992fabcf7254e48c5d19c5176c92d562`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
REOPENS 20261219T144349Z-cloudwatch-ecr-ecs-logs-putsubscriptionfilter-s-delivery-test.md: its fix left the call refused. The refusal class itself (HTTP 400 / InvalidParameterException, filter not attached) is what AWS does here, and that fixed issue was closed on this exact check and this exact message comparison, so this is the same cause coming back rather than a new defect. (Its own predecessor 20261212T120140Z-cloudwatch-ecr-ecs-logs-putsubscriptionfilter-s-test-delivery.md was closed the same way.) The suite marks this check neither OWNED nor ALREADY FILED.

ONE root cause, grounded in 1 failing check.

Cause 1 of 1: the PutSubscriptionFilter destination delivery-probe composes the generic "stream is not ACTIVE" sentence for a delivery role that holds no kinesis:PutRecord grant, so the refusal names no principal, no action and no resource. Failing check id: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.

AWS: Smithy (com-amazonaws-cloudwatchlogs-logs-20140328, PutSubscriptionFilter) — logGroupName required (length 1-512, pattern ^[\.\-_/#A-Za-z0-9]+$), filterName required (length 1-512, pattern ^[^:*]*$), filterPattern required (length 0-1024), destinationArn and roleArn optional; modeled errors AccessDeniedException, InvalidOperationException, InvalidParameterException, LimitExceededException, OperationAbortedException, ResourceNotFoundException, ThrottlingException (all client, httpError 400, defaulted) and ServiceUnavailableException (server, 500). The model carries no message text, so the sentence is recorded behavior only. CloudWatch Logs validates a Kinesis destination synchronously: it assumes roleArn and puts a test record on the stream. When that role's identity-based policy does not allow kinesis:PutRecord on the stream, the call is refused HTTP 400 / InvalidParameterException with the message "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account-id>:assumed-role/<role-name>/<session-name> is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action". Fixed text: "Could not deliver test message to specified Kinesis stream. User: ", " is not authorized to perform: kinesis:PutRecord on resource: ", " because no identity-based policy allows the kinesis:PutRecord action". Variable parts taken from the request and state: <account-id> (caller's account), <role-name> (last path element of the request's roleArn), <session-name> (the per-call assumed-role session CloudWatch Logs opens — a per-run value, which is why the check asserts only the prefix and suffix around it) and <stream-arn> (the request's destinationArn). The ACTIVE-state sentence belongs to a genuinely non-ACTIVE destination stream, not to this class.

Emulator: status and error code are right (400 / InvalidParameterException) but the message is "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." for a stream that IS ACTIVE and a role that merely lacks the grant; the entire authorization clause is absent. The check's positive control — an identical filter whose role IS granted kinesis:PutRecord on its own stream — is accepted and delivers, so the grant evaluation reaches the right verdict and only the composed message diverges.

Why: the message is the only signal the client gets and it points at the wrong cause — an operator is told to check a stream state that is already ACTIVE and never learns the delivery role is missing kinesis:PutRecord on that stream ARN. Automation keyed on the "is not authorized to perform: kinesis:PutRecord" clause never repairs the policy, and the two distinct InvalidParameterException classes (unauthorized delivery role vs. non-ACTIVE stream) stay indistinguishable.

Note for the fixer: open issues 20261224T223701Z-kinesis-lambda-logs-the-subscription-filter-delivery-probe.md and 20261227T170729Z-iam-kinesis-lambda-logs-the-kinesis-destination-subscription.md describe the SAME surface in the opposite direction for Lambda-function log groups (they treat the fixed ACTIVE-state sentence as the requirement). Flipping the single composed message back and forth is what keeps reopening this; the two classes have to be decided separately — serve the authorization message when the resolved role has no kinesis:PutRecord on the destination, and the ACTIVE-state sentence only when the stream is not ACTIVE.

Fix: the logs PutSubscriptionFilter handler's destination delivery-probe branch (the Kinesis-destination error path that formats InvalidParameterException), and a regression guard covering both legs of this check so the wording cannot flip again.

Traces: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator (935/1109 passed, 84.3%; bootstrap_signal false). Service heading cloudwatch__ecr__ecs__logs: 11/15 (73%), 1 failed (3 unloadable).

  #### [mismatch] cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver
  File "check_cloudwatch__ecr__ecs__logs_logs_subscription_filter_without_permission_does_not_deliver.py", line 64, in run
    assert bad_msg.startswith(prefix) and bad_msg.endswith(suffix), (
  AssertionError: PutSubscriptionFilter must say 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role-name>/'<session>' is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action', got 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.'

Expected (AWS): HTTP 400, Error.Code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account-id>:assumed-role/<role-name>/<session-name> is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action"; the filter is not attached.
Actual (emulator): HTTP 400, Error.Code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state."
Fixed text vs. values: the three quoted fragments above are the template; the account id, generated role name, generated stream ARN and the assumed-role session name are per-run values filling it (the check deliberately asserts prefix+suffix only). The defect is the missing authorization clause, not any of those values.
Positive control in the same check passes (permitted role → filter accepted and the log event delivered), so only the message text diverges.
Smithy consulted: logs-20140328 PutSubscriptionFilter input constraints and modeled error set (InvalidParameterException, client, httpError 400 defaulted); no message text in the model.

## Steps to Reproduce
1. kinesis CreateStream(ShardCount=1), wait ACTIVE, note StreamARN.
2. iam CreateRole trusting logs.amazonaws.com for sts:AssumeRole with NO policy attached (no kinesis:PutRecord).
3. logs CreateLogGroup(<group>) (STANDARD class).
4. logs PutSubscriptionFilter(logGroupName=<group>, filterName=<name>, filterPattern="", destinationArn=<StreamARN>, roleArn=<unpermitted role>).
5. Observe the refusal: expected 400 InvalidParameterException whose message starts "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role-name>/" and ends " is not authorized to perform: kinesis:PutRecord on resource: <StreamARN> because no identity-based policy allows the kinesis:PutRecord action"; observed the ACTIVE-state sentence although the stream is ACTIVE. Confirm with DescribeSubscriptionFilters that the filter was not attached.
6. Positive control (must keep passing): repeat with a second stream and a role granted kinesis:PutRecord on it — the filter is accepted and a PutLogEvents event arrives on that stream.
7. Re-replay cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.
