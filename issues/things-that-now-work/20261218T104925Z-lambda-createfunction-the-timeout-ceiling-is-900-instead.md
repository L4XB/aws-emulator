Issue-Source: trace-sweep-divergence
Issue-Trace: create-function-timeout-ceiling-standard-and-managed-instances
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-function-timeout-ceiling-standard-and-managed-instances lambda-create-function-missing-runtime-and-default-zip-image-uri-refused lambda-function-lifecycle-crud
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateFunction|4xx->4xx|$.message
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Architectures
Issue-Key: lambda|CreateFunction|2xx->4xx|$.CodeSha256
Issue-Key: lambda|CreateFunction|2xx->4xx|$.CodeSize
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Description
Issue-Key: lambda|CreateFunction|2xx->4xx|$.EphemeralStorage
Issue-Key: lambda|CreateFunction|2xx->4xx|$.FunctionArn
Issue-Key: lambda|CreateFunction|2xx->4xx|$.FunctionName
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Handler
Issue-Key: lambda|CreateFunction|2xx->4xx|$.LastModified
Issue-Key: lambda|CreateFunction|2xx->4xx|$.LoggingConfig
Issue-Key: lambda|CreateFunction|2xx->4xx|$.MemorySize
Issue-Key: lambda|CreateFunction|2xx->4xx|$.PackageType
Issue-Key: lambda|CreateFunction|2xx->4xx|$.RevisionId
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Role
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Runtime
Issue-Key: lambda|CreateFunction|2xx->4xx|$.RuntimeVersionConfig
Issue-Key: lambda|CreateFunction|2xx->4xx|$.SnapStart
Issue-Key: lambda|CreateFunction|2xx->4xx|$.State
Issue-Key: lambda|CreateFunction|2xx->4xx|$.StateReason
Issue-Key: lambda|CreateFunction|2xx->4xx|$.StateReasonCode
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Timeout
Issue-Key: lambda|CreateFunction|2xx->4xx|$.TracingConfig
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Version
Issue-Key: lambda|CreateFunction|2xx->4xx|status
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Architectures
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.CodeSha256
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.CodeSize
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Description
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.EphemeralStorage
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.FunctionArn
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.FunctionName
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Handler
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.LastModified
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.LastUpdateStatus
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.LoggingConfig
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.MemorySize
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.PackageType
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.RevisionId
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Role
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Runtime
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.RuntimeVersionConfig
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.SnapStart
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.State
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Timeout
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.TracingConfig
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Version
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|status
Issue-Key: lambda|DeleteFunction|2xx->4xx|status
Issue-Key: lambda|CreateFunction|4xx->2xx|$.Type
Issue-Key: lambda|CreateFunction|4xx->2xx|$.message
Issue-Key: lambda|CreateFunction|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|CreateFunction|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# lambda CreateFunction: the Timeout ceiling is 900 instead of 1800 and an unassumable role is accepted

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
5 causes in CreateFunction's create-time validation. Causes 1-4 all follow from one wrong constant (the Timeout ceiling) but are four distinct replay clusters; cause 5 is a missing role check on the same code path.

Cause 1 of 5: the Timeout refusal quotes the wrong ceiling.
AWS: Smithy: CreateFunction.Timeout targets Timeout with @range min 1, max 5400; the per-function ceiling the service enforces for a standard (non managed-instances) function is 1800 seconds, and a Timeout above it is refused 400 InvalidParameterValueException. Recorded message: "Value '<timeout>' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 1800". Fixed text: "Value '" ... "' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 1800"; the only variable part is the rejected Timeout value taken from the request.
Emulator: same status (400) and same error class, but the sentence ends "less than or equal to 900" — it enforces and quotes a 900-second ceiling.
Why: a client (or a human) reading the refusal concludes the maximum timeout is 900 s and never configures the 901-1800 s range AWS allows; a test asserting on the quoted limit fails.
Fix: CreateFunction's input validation — the Timeout upper bound and the message template it formats.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#14 and #task#16; lambda-create-function-missing-runtime-and-default-zip-image-uri-refused#task#2, #task#3, #task#4.

Cause 2 of 5: a function with a legal Timeout of 1800 cannot be created at all.
AWS: CreateFunction with Timeout 1800 is accepted — HTTP 201 (Smithy: http code 201) with the full FunctionConfiguration: Timeout echoed as the requested value, State 'Pending', StateReasonCode 'Creating', StateReason 'The function is being created.', plus FunctionArn/FunctionName/Runtime/Handler/Role/CodeSize/CodeSha256/Version '$LATEST'/PackageType/MemorySize/Architectures/EphemeralStorage/LoggingConfig/SnapStart/TracingConfig/RuntimeVersionConfig/RevisionId/LastModified.
Emulator: 400 with an empty success body — the same 900-second cap rejects the request, so no function is created.
Why: every workload that needs a timeout above 900 s is impossible to stand up on the emulator; the failure is not a cosmetic message difference but a refused create.
Fix: same component as cause 1 — the bound itself in CreateFunction validation, not only its wording.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#18.

Cause 3 of 5: the follow-on GetFunctionConfiguration poll never resolves.
AWS: 200 with the function's configuration and State reaching 'Active' (LastUpdateStatus 'Successful').
Emulator: 404 on every one of the 60 poll attempts, because cause 2 left no function behind. Status diverges 200 -> 404 and the whole body is absent.
Why: a caller that creates a function and waits for it to become Active hangs for its full poll budget and then fails.
Fix: resolved by fixing cause 2 (CreateFunction validation); no separate GetFunctionConfiguration defect is implied, but this cluster must be re-replayed to confirm.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#19.

Cause 4 of 5: the teardown DeleteFunction answers 404 instead of 204.
AWS: DeleteFunction on an existing function returns 204 with no body.
Emulator: 404 — again because the function was never created.
Why: cleanup of a scenario fails, leaving the caller unable to distinguish a real missing-function case from this one.
Fix: resolved by fixing cause 2; re-replay this step to confirm.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#teardown#23.

Cause 5 of 5: a role Lambda cannot assume is accepted.
AWS: CreateFunction whose Role names a role whose trust policy does not allow lambda.amazonaws.com to assume it is refused 400 InvalidParameterValueException, header x-amzn-errortype: InvalidParameterValueException, body {"Type": "User", "message": "The role defined for the function cannot be assumed by Lambda."}. The message is entirely fixed text — it carries no value from the request.
Emulator: 201 Created — the function is created and the role is never checked.
Why: a broken execution-role trust policy, which on AWS fails loudly at create time, is silently accepted; the caller only discovers it (or never does) at invoke time, so IAM-trust regressions pass unnoticed.
Fix: CreateFunction's handler — validate Role against the IAM state (does the role exist and does its trust policy permit lambda.amazonaws.com) before admitting the function. Related but distinct open issue: 20261216T164201Z-cloudformation-iam-lambda-s3-lambda-createfunction-accepts-a.md covers a Role ARN that names NO existing role; this cause is a role that exists but cannot be assumed by Lambda, and that issue does not carry this replay key.
Traces: lambda-function-lifecycle-crud#task#7.

## Evidence
Cause 1 — create-function-timeout-ceiling-standard-and-managed-instances#task#14: expected 400 $.message "Value '5400' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 1800"; got 400 with "...less than or equal to 900". 5 steps in the cluster.
Cause 2 — #task#18: expected status 201 with Timeout 1800, State 'Pending', StateReasonCode 'Creating'; got status 400 and none of those members.
Cause 3 — #task#19: expected 200 with State polling to 'Active'; got 404, 'not in [Active] after 60 attempt(s)'.
Cause 4 — #teardown#23: expected 204; got 404.
Cause 5 — lambda-function-lifecycle-crud#task#7: expected 400, x-amzn-errortype InvalidParameterValueException, {'Type': 'User', 'message': 'The role defined for the function cannot be assumed by Lambda.'}; got 201 with no error body.

## Steps to Reproduce
1. Replay fixture create-function-timeout-ceiling-standard-and-managed-instances. At task#14 POST /2015-03-31/functions with Timeout above the ceiling and compare the InvalidParameterValueException message (cause 1). At task#18 POST the same function with Timeout=1800 and observe 400 instead of 201 (cause 2); task#19 then polls GetFunctionConfiguration for State=Active and 404s (cause 3); teardown#23 DeleteFunction 404s (cause 4).
2. Replay fixture lambda-function-lifecycle-crud task#7: POST /2015-03-31/functions with a Role whose trust policy does not allow lambda.amazonaws.com and observe 201 instead of 400 InvalidParameterValueException (cause 5).
