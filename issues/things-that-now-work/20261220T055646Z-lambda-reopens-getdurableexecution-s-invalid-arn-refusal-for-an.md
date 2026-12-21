Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.get-durable-execution-arn-past-1024-chars-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.get-durable-execution-arn-past-1024-chars-rejected|run#10|AssertionError|(status, code) == (400, "InvalidParameterValueException")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: e124e678cad51bffe60ed16971de3996aef13069

# REOPENS: GetDurableExecution's invalid-ARN refusal for an at-maximum (1024-character) DurableExecutionArn carries the foreign-partition wording instead of AWS's quoted-ARN message

> _Note: this issue was identified against the code base at commit `e124e678cad51bffe60ed16971de3996aef13069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDurableExecution

## Description
REOPENS 20261214T054009Z-lambda-reopens-getdurableexecution-answers-404-resourcenotfoundexception-for-an-at.md: its fix left the call refused. That issue carried this exact replay key (`lambda.get-durable-execution-arn-past-1024-chars-rejected`) and is marked fixed; the status and the error code are now right (400 / InvalidParameterValueException, where it used to be 404 / ResourceNotFoundException), but the refusal message is still not AWS's. This is not a new defect; it is that cause still open on its message.

This issue has exactly ONE root cause.

Cause 1 of 1: the invalid-DurableExecutionArn refusal has been collapsed onto a single message, so every ARN that fails validation now gets the fixed sentence AWS reserves for a foreign-partition ARN.

AWS: GetDurableExecution gates DurableExecutionArn ahead of any function/execution resolution. Smithy (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json): GetDurableExecution GET /2025-12-01/durable-executions/{DurableExecutionArn}; DurableExecutionArn is @httpLabel @required with @length min 1 max 1024 and @pattern ^arn:([a-zA-Z0-9-]+):lambda:([a-zA-Z0-9-]+):(\d{12}):function:([a-zA-Z0-9_-]+):(\$LATEST(?:\.PUBLISHED)?|[0-9]+)/durable-execution/([a-zA-Z0-9_-]+)/([a-zA-Z0-9_-]+)$; modeled errors include InvalidParameterValueException @httpError 400 and ResourceNotFoundException @httpError 404. Recorded behavior only for which message belongs to which failure: an ARN that satisfies the @pattern and is EXACTLY 1024 characters long (the @length maximum, reached by padding the trailing execution-id segment) is refused HTTP 400 `InvalidParameterValueException` with the message `Invalid durable execution arn: '<the DurableExecutionArn sent>'` — `Invalid durable execution arn: ` is fixed text and the single-quoted value is copied verbatim from the request, which is the message's only variable part. That is a DIFFERENT message from the one AWS uses for an ARN whose partition is not this endpoint's, which is the bare fixed sentence `Invalid Durable Execution ARN` with nothing interpolated (recorded by cause 5 of the fixed issue 20261216T081749Z-lambda-9-net-new-causes-in-the-durable.md). One character further (1025) is a third refusal: HTTP 400 `ValidationException`, message `1 validation error detected: Value '<the DurableExecutionArn sent>' at 'durableExecutionArn' failed to satisfy constraint: Member must have length less than or equal to 1024`, where the member name and the bound 1024 come from the model and the quoted value from the request.

Emulator: answers HTTP 400 `InvalidParameterValueException` with the message `Invalid Durable Execution ARN` — the foreign-partition wording — for the at-maximum 1024-character ARN. The two invalid-ARN classes have been merged onto one string, so fixing the foreign-partition wording (cause 5 of 20261216T081749Z-lambda-9-net-new-causes-in-the-durable.md) regressed this one. The second leg of the scenario (the 1025-character ARN, which must draw 400 ValidationException with the length-constraint message) is never reached because the check stops at the first divergence, so it is unverified and must be confirmed as part of the fix.

Why: a client that matches on the documented refusal text — or that logs/branches on it to tell 'this ARN is not addressable from this endpoint' from 'this ARN does not parse' — cannot distinguish the two, and the ARN AWS echoes back (the only thing that tells the caller WHICH of several ARNs in a batch was rejected) is dropped.

Fix: the input validation of the GetDurableExecution handler — it must keep the two invalid-ARN outcomes distinct: an ARN whose partition is foreign answers the bare `Invalid Durable Execution ARN`, while an ARN that fails the ARN parse (including one padded to the 1024-character maximum in its trailing segments) answers `Invalid durable execution arn: '<arn>'` with the request's ARN interpolated. Share the validator with GetDurableExecutionHistory, ResumeDurableExecution and StopDurableExecution so the distinction cannot drift per operation.

Traces: lambda.get-durable-execution-arn-past-1024-chars-rejected

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### lambda`, check `lambda.get-durable-execution-arn-past-1024-chars-rejected` [mismatch]:

  File "check_lambda_get_durable_execution_arn_past_1024_chars_rejected.py", line 61, in run
    (status, code) == (400, "InvalidParameterValueException")
  AssertionError: a 1024-character ARN answered (400, 'InvalidParameterValueException') with message ending 'Invalid Durable Execution ARN'

Expected (AWS, first leg): status 400, code `InvalidParameterValueException`, message starting `Invalid durable execution arn: '` and ending `'`.
Actual (emulator): status 400, code `InvalidParameterValueException`, message `Invalid Durable Execution ARN`.

Expected (AWS, second leg — not reached, so unverified): status 400, code `ValidationException`, message starting `1 validation error detected: Value '` and ending `' at 'durableExecutionArn' failed to satisfy constraint: Member must have length less than or equal to 1024`.

Message anatomy: `Invalid durable execution arn: ` is fixed text; the single-quoted ARN is the DurableExecutionArn copied from the request and is the message's only variable part. `Invalid Durable Execution ARN` is the whole fixed text of a DIFFERENT refusal (foreign partition) and carries no request value. The account id, region and function name inside any one run's ARN are per-run values filling the template, not part of the requirement.

Prior history: 20261214T054009Z (fixed) recorded status 404 / ResourceNotFoundException / 'Function not found' for this same key; the status and code are now correct and only the message diverges, so the fix landed partially.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. GetCallerIdentity to learn the partition and the 12-digit account id.
3. Build a DurableExecutionArn that satisfies the modeled @pattern and is EXACTLY 1024 characters long by padding the execution-id segment:
   arn:<partition>:lambda:<region>:<account>:function:<a-function-name-that-does-not-exist>:$LATEST/durable-execution/run/xxxx…  (pad with 'x' until len == 1024)
4. Call GetDurableExecution(DurableExecutionArn=<that 1024-char ARN>).
   Expect: HTTP 400, x-amzn-errortype InvalidParameterValueException, message `Invalid durable execution arn: '<the ARN sent>'`.
   Observe: HTTP 400, InvalidParameterValueException, message `Invalid Durable Execution ARN`.
5. Call GetDurableExecution with the same ARN plus one more 'x' (1025 characters). Expect HTTP 400, ValidationException, message `1 validation error detected: Value '<the ARN sent>' at 'durableExecutionArn' failed to satisfy constraint: Member must have length less than or equal to 1024`. This leg is currently unverified because step 4 fails first — confirm it as part of the fix.
6. Regression guard: call GetDurableExecution with a well-formed execution ARN whose partition is changed to aws-cn. It must STILL answer HTTP 400 InvalidParameterValueException with the bare message `Invalid Durable Execution ARN` (no ARN echoed) — do not fix step 4 by reverting that one.
7. Replay the behavioral check lambda.get-durable-execution-arn-past-1024-chars-rejected; it must pass before this issue is closed.
