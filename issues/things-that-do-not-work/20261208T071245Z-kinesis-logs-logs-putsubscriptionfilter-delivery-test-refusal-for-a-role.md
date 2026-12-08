Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records
Issue-Key: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records|run#22|AssertionError|assert got == expected, f"a filter whose role may not put records answered {got!r}, expected {expected!r}"
Issue-Commit: 97879d070f43e79d619c8d5d0ee1255ff0b38872

# logs PutSubscriptionFilter: delivery-test refusal for a role lacking kinesis:PutRecord carries an IAM authorization message instead of AWS's fixed test-message text

> _Note: this issue was identified against the code base at commit `97879d070f43e79d619c8d5d0ee1255ff0b38872`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: the InvalidParameterException message for a failed Kinesis delivery test is not AWS's text — the emulator substitutes the underlying IAM authorization failure.

Note: an open issue, 20261208T053524Z-kinesis-lambda-logs-logs-putsubscriptionfilter-a-delivery-role-without-kinesis-putrecord.md, describes the same wording defect but carries only the kinesis__lambda__logs check as its replay key; it does not carry this check, so this finding is filed separately and names it here.

AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328) models PutSubscriptionFilter(logGroupName, filterName, filterPattern, destinationArn, roleArn, ...) with errors InvalidOperationException, InvalidParameterException, LimitExceededException, OperationAbortedException, ResourceNotFoundException (all client, HTTP 400) and ServiceUnavailableException (500). When the roleArn supplied to PutSubscriptionFilter cannot put a test record onto the Kinesis destination, CloudWatch Logs refuses the call with InvalidParameterException (HTTP 400) whose message is wholly fixed text: 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.' The model does not specify the message, so this is recorded behavior for the text and the model for the code and status. There are no request- or state-derived parts in this message: no role ARN, no stream ARN, no account id — AWS deliberately does not leak its IAM evaluation here, and reports the generic delivery-test failure regardless of whether the cause was authorization or stream state.

Emulator: returns the correct code (InvalidParameterException) but the message 'Could not deliver test message to specified Kinesis stream. User: <assumed-role ARN>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: <stream ARN> because no identity-based policy allows the kinesis:PutRecord action'. It keeps AWS's first sentence and replaces the fixed second sentence ('Check if the given Kinesis stream is in ACTIVE state.') with an IAM AccessDenied sentence interpolating per-run values (the assumed-role session ARN and the destination stream ARN). Fixed text that must match AWS: the whole message; the ARNs the emulator interpolates are per-run values from the request and the emulator's IAM/Kinesis state and are not part of any AWS requirement for this error.

Why: a client (or SDK error-mapping layer) that recognizes AWS's documented delivery-test refusal text never matches, so retry/diagnostic paths keyed on that message are dead against the emulator; conversely the emulator discloses an IAM evaluation detail AWS withholds, so masking/logging logic written for AWS leaks role and resource ARNs when run here.

Fix: the PutSubscriptionFilter handler's delivery-test validation in the CloudWatch Logs service — on a failed test put it must render the service's fixed refusal text rather than forwarding the underlying kinesis:PutRecord authorization error string. The refusal itself and the fact that no subscription filter is attached are already correct and must stay.

Traces: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records (the check asserts on the (code, message) pair after a PutSubscriptionFilter whose role has no kinesis:PutRecord grant).

## Evidence
Failing check kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records, assertion at check line 115:

AssertionError: a filter whose role may not put records answered ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<acct>:assumed-role/<role>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<acct>:stream/<stream> because no identity-based policy allows the kinesis:PutRecord action'), expected ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.')

Expected: HTTP 400, code InvalidParameterException, message exactly 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.' (entirely fixed text).
Actual: HTTP 400, code InvalidParameterException, but the second sentence replaced by an IAM not-authorized sentence containing run-specific role and stream ARNs. The account id, region, role name and stream name shown above are per-run values, not part of the requirement.

## Steps to Reproduce
1. kinesis CreateStream(StreamName=<stream>, ShardCount=1, StreamModeDetails={StreamMode: PROVISIONED}) and wait for ACTIVE; note its StreamARN.
2. iam CreateRole(RoleName=<role>) with a trust policy allowing logs.amazonaws.com to sts:AssumeRole, and attach NO policy granting kinesis:PutRecord.
3. logs CreateLogGroup(logGroupName=<group>) and CreateLogStream(logGroupName=<group>, logStreamName='source').
4. logs PutSubscriptionFilter(logGroupName=<group>, filterName=<name>, filterPattern='', destinationArn=<stream ARN>, roleArn=<role ARN>).
5. Observe the refusal: code is InvalidParameterException as AWS does, but the message appends the IAM kinesis:PutRecord not-authorized sentence instead of AWS's fixed 'Check if the given Kinesis stream is in ACTIVE state.' sentence. (DescribeSubscriptionFilters correctly still lists nothing.)
