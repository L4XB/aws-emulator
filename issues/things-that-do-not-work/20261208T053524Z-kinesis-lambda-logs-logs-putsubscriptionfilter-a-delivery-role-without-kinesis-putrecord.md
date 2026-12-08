Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record
Issue-Key: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record|run#21|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# logs PutSubscriptionFilter: a delivery role without kinesis:PutRecord is refused with an IAM authorization message instead of AWS's test-message text

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: the InvalidParameterException message for a failed delivery test is not AWS's.
AWS: Smithy (com-amazonaws-cloudwatchlogs-logs-20140328) models PutSubscriptionFilter with errors InvalidParameterException (client, HTTP 400), InvalidOperationException, LimitExceededException, OperationAbortedException, ResourceNotFoundException. When the roleArn handed to PutSubscriptionFilter cannot put a test record onto the Kinesis destination, CloudWatch Logs refuses with InvalidParameterException whose message is the fixed text 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.' — AWS does not leak the IAM evaluation into this message; the text has no request- or state-derived parts (recorded behavior for the message, model for the code and status).
Emulator: refuses with the right code (InvalidParameterException) but the message 'Could not deliver test message to specified Kinesis stream. User: <assumed-role ARN> is not authorized to perform: kinesis:PutRecord on resource: <stream ARN> because no identity-based policy allows the kinesis:PutRecord action' — it keeps AWS's first sentence and substitutes an IAM AccessDenied sentence (with run-specific role and stream ARNs) for the fixed 'Check if the given Kinesis stream is in ACTIVE state.' sentence.
Why: a client matching AWS's documented refusal text (or asserting it) never matches, and the emulator discloses an IAM evaluation detail AWS deliberately does not put in this message, so error-handling and masking logic written against AWS behaves differently here.
Fix: the PutSubscriptionFilter handler's delivery-test validation — it must render the service's fixed test-message refusal text rather than forwarding the underlying kinesis:PutRecord authorization failure. (The refused filter must still not be attached, which the emulator already does.)
Traces: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record.

## Evidence
AssertionError (check line 161): the filter was refused with ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<acct>:assumed-role/<feed-role>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<acct>:stream/<stream> because no identity-based policy allows the kinesis:PutRecord action'); the check expects ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.'). Role and stream ARNs above are per-run values, not part of the requirement.

## Steps to Reproduce
1. Create a Kinesis stream and an IAM role trusted by logs.amazonaws.com that has NO kinesis:PutRecord permission.
2. Create a log group and call logs PutSubscriptionFilter(logGroupName, filterName, filterPattern='', destinationArn=<stream ARN>, roleArn=<that role>).
3. The call is refused InvalidParameterException, but the message appends an IAM not-authorized sentence instead of AWS's 'Check if the given Kinesis stream is in ACTIVE state.'
