Issue-Source: trace-sweep-divergence
Issue-Trace: create-function-timeout-ceiling-standard-and-managed-instances
Issue-Step: task#18
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-function-timeout-ceiling-standard-and-managed-instances
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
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
Issue-Key: lambda|CreateFunction|4xx->4xx|$.message
Issue-Key: lambda|CreateFunction|2xx->4xx|$.CapacityProviderConfig
Issue-Key: lambda|CreateFunction|2xx->4xx|$.ConfigSha256
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Architectures
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.CapacityProviderConfig
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.CodeSha256
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.CodeSize
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.ConfigSha256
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
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.State
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Timeout
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.TracingConfig
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.Version
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|status
Issue-Key: lambda|GetFunctionConfiguration|2xx->4xx|$.SnapStart
Issue-Key: lambda|DeleteFunction|2xx->4xx|status
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda CreateFunction caps Timeout at 900 seconds instead of AWS's ceiling (7 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Seven net-new root causes with one origin: the emulator enforces a 900-second Timeout ceiling on CreateFunction, so functions AWS creates are refused, and every later step on those functions fails.

Cause 1 of 7: a standard function with Timeout 1800 is refused.
AWS: Timeout is accepted up to the service ceiling - the model itself admits 1..5400 (Smithy: CreateFunction input Timeout range min 1 max 5400) and AWS accepts 1800 for an ordinary Zip function, answering 201 with the full FunctionConfiguration (Timeout 1800, State 'Pending', StateReasonCode 'Creating', ...).
Emulator: HTTP 400, no function created.
Why: any function configured past 900 seconds cannot be created at all - a deployment that works on AWS fails here, and the whole long-timeout surface is untestable.
Fix: the Timeout bound in the CreateFunction validation (use the modelled ceiling and the per-configuration ceiling, not a flat 900).
Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#18

Cause 2 of 7: the refusal message quotes the wrong ceiling.
AWS: when Timeout IS past the applicable ceiling, the refusal is "Value '<value>' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 1800" for a standard function - fixed text around the offending value, the member name and the ceiling that actually applies.
Emulator: the same sentence with '900' as the ceiling.
Why: the caller is told a limit that is not AWS's, so it lowers its timeout to a value AWS never required.
Fix: the ceiling constant used by the CreateFunction timeout validation message.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#14 (2 steps clustered, also #task#16)

Cause 3 of 7: a managed-instances function with Timeout 5400 is refused.
AWS: with a CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig the ceiling is the modelled maximum 5400, and the create answers 201 with Timeout 5400, the echoed CapacityProviderConfig, MemorySize 2048, State 'Pending', StateReasonCode 'Creating', LoggingConfig as requested.
Emulator: HTTP 400.
Why: Lambda managed instances cannot be exercised at all for long-running work; the configuration AWS accepts has no emulator equivalent.
Fix: as Cause 1, including the managed-instances ceiling.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#12

Cause 4 of 7: GetFunctionConfiguration on the managed-instances function answers 404.
AWS: 200 with the function's configuration, reaching State 'ActiveNonInvocable' / LastUpdateStatus 'Successful' while it is polled.
Emulator: 404 - the function was never created (Cause 3).
Why: the client's create-then-wait loop never terminates. Follow-on, but a separately asserted step.
Fix: same as Cause 3.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#13

Cause 5 of 7: GetFunctionConfiguration on the standard long-timeout function answers 404.
AWS: 200, polled to State 'Active'.
Emulator: 404 - follow-on of Cause 1.
Fix: same as Cause 1.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#task#19

Cause 6 of 7: DeleteFunction in teardown answers 404 where AWS answers 204.
AWS: 204 No Content for the delete of the existing function (Smithy: DeleteFunction output StatusCode httpResponseCode).
Emulator: 404 - follow-on of Cause 1/3.
Fix: same as Cause 1.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#teardown#23

Cause 7 of 7: DeleteFunction in teardown answers 404 where AWS answers 202.
AWS: 202 Accepted for the delete of the managed-instances function (deletion is asynchronous for that configuration).
Emulator: 404 - follow-on of Cause 3.
Fix: same as Cause 3.
Traces: create-function-timeout-ceiling-standard-and-managed-instances#teardown#24

## Evidence
Cause 1: expected status 201 with $.Timeout 1800, $.State 'Pending', $.StateReason 'The function is being created.', $.StateReasonCode 'Creating', $.MemorySize 128 and the rest of the FunctionConfiguration; got status 400 and an empty-of-those-fields body.
Cause 2: $.message expected "Value '5400' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 1800", got "... less than or equal to 900" (2 steps clustered).
Cause 3: expected status 201 with $.Timeout 5400, $.MemorySize 2048 and $.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig {ExecutionEnvironmentMemoryGiBPerVCpu: 2, PerExecutionEnvironmentMaxConcurrency: 16, CapacityProviderArn: <arn>}; got status 400.
Cause 4: expected status 200 and $.State polled to 'ActiveNonInvocable'; got 404 and the poll never saw a state.
Cause 5: expected status 200 and $.State polled to 'Active'; got 404 after 60 attempts.
Cause 6: expected status 204, got 404.
Cause 7: expected status 202, got 404.

## Steps to Reproduce
1. CreateFunction with a python3.13 Zip package and Timeout=1800 -> must answer 201 with Timeout 1800; poll GetFunctionConfiguration to State 'Active'; DeleteFunction -> 204.
2. CreateFunction with Timeout=5400 and a CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig naming an existing capacity provider -> must answer 201 with Timeout 5400 and the echoed config; poll GetFunctionConfiguration to 'ActiveNonInvocable'; DeleteFunction -> 202.
3. CreateFunction with Timeout=5400 WITHOUT a capacity provider -> must be refused with "... Member must have value less than or equal to 1800".
