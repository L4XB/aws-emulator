Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.get-durable-execution-arn-past-1024-chars-rejected lambda.list-durable-executions-qualified-grant-refuses-an-unqualified-request-rejected lambda.list-durable-executions-qualified-name-under-an-unqualified-grant-denied lambda.list-durable-executions-unqualified-grant-refuses-a-qualified-request-rejected lambda.update-function-code-without-a-code-location-rejected lambda.update-function-code-without-code-location-rejected lambda.update-function-configuration-kms-key-arn-moves-an-existing-function-onto-a-customer-key lambda.update-function-configuration-kms-key-arn-applies-a-customer-key-to-an-existing-function lambda.update-function-configuration-naming-a-disabled-kms-key-rejected lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.get-durable-execution-arn-past-1024-chars-rejected|run#10|AssertionError|(status, code) == (400, "InvalidParameterValueException")
Issue-Key: lambda.list-durable-executions-qualified-grant-refuses-an-unqualified-request-rejected|_admitted#10|Timeout|time.sleep(min(2 ** attempt, 15))
Issue-Key: lambda.list-durable-executions-qualified-name-under-an-unqualified-grant-denied|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Key: lambda.list-durable-executions-unqualified-grant-refuses-a-qualified-request-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: lambda.update-function-code-without-a-code-location-rejected|run#11|AssertionError|assert got == ("InvalidParameterValueException", "Please provide a source for function code."), (
Issue-Key: lambda.update-function-code-without-code-location-rejected|run#20|AssertionError|assert got == ("InvalidParameterValueException", _EXPECTED_MESSAGE), (
Issue-Key: lambda.update-function-configuration-kms-key-arn-moves-an-existing-function-onto-a-customer-key|run#26|AssertionError|assert "KMSKeyArn" not in cleared, f"an empty KMSKeyArn left {cleared.get('KMSKeyArn')!r}"
Issue-Key: lambda.update-function-configuration-kms-key-arn-applies-a-customer-key-to-an-existing-function|_wait_for#19|Timeout|time.sleep(2)
Issue-Key: lambda.update-function-configuration-naming-a-disabled-kms-key-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update|_poll_settled#13|AssertionError|raise AssertionError(
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# Lambda: 6 further net-new causes - durable ARN validation and IAM qualifier scoping, UpdateFunctionCode/KMSKeyArn refusal texts, a disabled KMS key accepted, and a large package stuck Pending

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFunctionConfiguration

## Description
Six further net-new root causes in the Lambda service (continuation of the lambda control-plane findings; these are distinct causes with their own checks). Each is numbered with its own failing check ids.

Cause 1 of 6: an over-long DurableExecutionArn is answered as a missing function instead of an invalid parameter.
AWS: GetDurableExecution validates DurableExecutionArn against its length bound before resolving anything; a 1024-character ARN is refused with HTTP 400 InvalidParameterValueException naming the invalid ARN ('Invalid durable execution arn: <value>'), not a 404.
Emulator: answers 404 ResourceNotFoundException with a message ending 'Function not found'.
Why: a client cannot distinguish a malformed request (fix the ARN) from a resource that does not exist (create it); retry logic that treats 404 as 'not yet created' loops forever.
Fix: the GetDurableExecution handler's input validation, ahead of function/execution lookup.
Traces: lambda.get-durable-execution-arn-past-1024-chars-rejected

Cause 2 of 6: ListDurableExecutions ignores the resource qualifier in the caller's IAM grant.
AWS: lambda:ListDurableExecutions is authorized against the function resource as named: a grant on the unqualified function ARN does not permit a request for a qualified function (and a grant on a qualified ARN does not permit an unqualified request); the mismatching call is refused with AccessDeniedException (403) naming lambda:ListDurableExecutions on the requested resource.
Emulator: both mismatching directions answer 200 with the executions listed.
Why: version/alias scoping of durable-execution reads does not exist - a principal granted one qualifier reads every other one, and negative authorization tests pass where AWS refuses.
Fix: the authorization step of the ListDurableExecutions handler (build the resource ARN from the request's qualifier and match it against the grant).
Traces: lambda.list-durable-executions-qualified-grant-refuses-an-unqualified-request-rejected (this one produced no response at all inside the 60s budget), lambda.list-durable-executions-qualified-name-under-an-unqualified-grant-denied, lambda.list-durable-executions-unqualified-grant-refuses-a-qualified-request-rejected

Cause 3 of 6: UpdateFunctionCode without a code location returns the wrong refusal message.
AWS: UpdateFunctionCode with neither ZipFile nor S3Bucket/S3Key is refused with InvalidParameterValueException (400) and the fixed message 'Please provide a source for function code.' (Smithy: UpdateFunctionCode errors InvalidParameterValueException httpError 400; the message has no variable parts).
Emulator: InvalidParameterValueException with 'The code must name either ZipFile or both S3Bucket and S3Key for a function whose PackageType is Zip'.
Why: the message differs from AWS's wording, so clients and tests that assert on it (and humans reading it) diverge.
Fix: the refusal text in the UpdateFunctionCode handler's validation.
Traces: lambda.update-function-code-without-a-code-location-rejected, lambda.update-function-code-without-code-location-rejected

Cause 4 of 6: an empty KMSKeyArn does not move the function back to the default key.
AWS: KMSKeyArn's pattern admits the empty string (Smithy: UpdateFunctionConfiguration member KMSKeyArn pattern '^(arn:(aws[a-zA-Z-]*)?:[a-z0-9-.]+:.*)|()$'); passing '' clears the customer managed key, and the function configuration then reports NO KMSKeyArn member at all. Applying a customer key to an existing function likewise reports that key.
Emulator: after clearing, the configuration still carries KMSKeyArn: '' (an empty string rather than the member's absence); the companion scenario that applies a customer key to an existing function produced no response inside its budget.
Why: a client that reads KMSKeyArn to decide whether a customer key is in use sees a present-but-empty value and concludes a key is configured; round-tripping the configuration then sends '' back as a key.
Fix: the UpdateFunctionConfiguration/CreateFunction state update and the FunctionConfiguration serializer (clear the member rather than storing an empty string).
Traces: lambda.update-function-configuration-kms-key-arn-moves-an-existing-function-onto-a-customer-key, lambda.update-function-configuration-kms-key-arn-applies-a-customer-key-to-an-existing-function

Cause 5 of 6: UpdateFunctionConfiguration accepts a KMS key that is disabled.
AWS: the key named by KMSKeyArn must be usable; naming a disabled key (or one pending deletion) is refused with a 400 InvalidParameterValueException/KMSDisabledException explaining that Lambda could not use the key, and the function keeps its previous key.
Emulator: answers 200 and records the disabled key as the function's KMSKeyArn.
Why: the function is left pointing at a key that cannot encrypt or decrypt, so failures surface later at invoke/environment-decrypt time instead of at configuration time; the KMS state-dependence AWS enforces is not observable. (The kms__lambda refusal-text causes are tracked by 20261204T062417Z-kms-lambda-3-causes-the-kms-refusal-texts.md; this accepted update is not covered by it.)
Fix: the KMS key-state check in the UpdateFunctionConfiguration handler.
Traces: lambda.update-function-configuration-naming-a-disabled-kms-key-rejected

Cause 6 of 6: a function created from a package around the 50 MiB limit never leaves Pending.
AWS: CreateFunction with a ZipFile just over the 50 MiB package limit is refused, and the control function of the same scenario settles to State 'Active' (or to a terminal Failed state) promptly - a function is never left in Pending indefinitely.
Emulator: the function stays State 'Pending' with no StateReasonCode until the budget runs out, so the create/update boundary can never be observed.
Why: a client that waits for the function to become Active (the documented way to know it may be invoked) blocks forever on large packages.
Fix: the function create/update state machine for large direct uploads - settle the function to Active or Failed (and refuse an over-limit package outright).
Traces: lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update

## Evidence
Cause 1: AssertionError: a 1024-character ARN answered (404, 'ResourceNotFoundException') with message ending 'Function not found'; expected (400, 'InvalidParameterValueException').
Cause 2: AssertionError: expected a refusal, the call succeeded: {... 'HTTPStatusCode': 200 ... 'DurableExecutions': [{...}]} (both directions); the third check produced Error: Check timed out after 60.0s.
Cause 3: AssertionError: UpdateFunctionCode without a code location answered ('InvalidParameterValueException', 'The code must name either ZipFile or both S3Bucket and S3Key for a function whose PackageType is Zip'); expected ('InvalidParameterValueException', 'Please provide a source for function code.').
Cause 4: AssertionError: an empty KMSKeyArn left '' (expected the KMSKeyArn member to be absent); companion check: Error: Check timed out after 60.0s.
Cause 5: AssertionError: expected a refusal, but the call succeeded: {... 'HTTPStatusCode': 200 ... 'KMSKeyArn': 'arn:aws:kms:us-west-2:<acct>:key/<disabled key id>' ...}.
Cause 6: AssertionError: function not settled within the budget: 'Pending'/None.

## Steps to Reproduce
Cause 1: GetDurableExecution with a 1024-character DurableExecutionArn that names nothing.
Cause 2: grant a role lambda:ListDurableExecutions on the unqualified function ARN only, then call ListDurableExecutions for '<fn>:<qualifier>'; and the mirror case with a qualified-only grant and an unqualified request.
Cause 3: UpdateFunctionCode with neither ZipFile nor S3Bucket/S3Key.
Cause 4: UpdateFunctionConfiguration with a customer KMSKeyArn, then with KMSKeyArn='', and read GetFunctionConfiguration.
Cause 5: DisableKey on a KMS key, then UpdateFunctionConfiguration naming it.
Cause 6: CreateFunction with a ZipFile just over 50 MiB (and the in-scenario control function) and poll State until it settles.
