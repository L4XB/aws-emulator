Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-function-scaling-config-published-version
Issue-Step: setup#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-function-scaling-config-published-version lambda-esm-dynamodb-stream-at-timestamp-starting-position-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateFunction|2xx->2xx|$.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig.ExecutionEnvironmentMemoryGiBPerVCpu
Issue-Key: lambda|CreateFunction|2xx->2xx|$.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig.PerExecutionEnvironmentMaxConcurrency
Issue-Key: lambda|CreateFunction|2xx->2xx|$.ConfigSha256
Issue-Key: lambda|CreateFunction|2xx->2xx|$.SnapStart
Issue-Key: lambda|PublishVersion|2xx->2xx|$.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig.ExecutionEnvironmentMemoryGiBPerVCpu
Issue-Key: lambda|PublishVersion|2xx->2xx|$.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig.PerExecutionEnvironmentMaxConcurrency
Issue-Key: lambda|PublishVersion|2xx->2xx|$.ConfigSha256
Issue-Key: lambda|PublishVersion|2xx->2xx|$.SnapStart
Issue-Key: lambda|PublishVersion|2xx->2xx|$.StateReason
Issue-Key: lambda|PublishVersion|2xx->2xx|$.StateReasonCode
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig.ExecutionEnvironmentMemoryGiBPerVCpu
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig.PerExecutionEnvironmentMaxConcurrency
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.ConfigSha256
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.SnapStart
Issue-Key: lambda|GetFunctionScalingConfig|2xx->2xx|$.AppliedFunctionScalingConfig
Issue-Key: lambda|GetFunctionScalingConfig|2xx->2xx|$.RequestedFunctionScalingConfig
Issue-Key: lambda|PutFunctionScalingConfig|2xx->2xx|$.FunctionState
Issue-Key: lambda|DeleteFunction|2xx->2xx|status
Issue-Key: lambda|CreateEventSourceMapping|2xx->2xx|$.State
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda capacity-provider and scaling-config fields are dropped or mis-stated in function responses (7 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Seven net-new root causes in what the emulator reports back for a function that runs on a capacity provider (Lambda managed instances) and carries a function scaling config, plus the state an event-source mapping reports at creation. The statuses are right; the response bodies are not.

Cause 1 of 7: CreateFunction's response drops the capacity-provider detail and ConfigSha256, and adds a SnapStart block AWS omits.
AWS: for a function created with CapacityProviderConfig, the 201 FunctionConfiguration echoes CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig in full (CapacityProviderArn, ExecutionEnvironmentMemoryGiBPerVCpu, PerExecutionEnvironmentMaxConcurrency), carries ConfigSha256, and carries NO SnapStart member for such a function (Smithy: CreateFunction output members CapacityProviderConfig, ConfigSha256, SnapStart target SnapStartResponse).
Emulator: ExecutionEnvironmentMemoryGiBPerVCpu and PerExecutionEnvironmentMaxConcurrency are absent, ConfigSha256 is absent, and SnapStart {'ApplyOn': 'None', 'OptimizationStatus': 'Off'} is present.
Why: a client reading the memory-per-vCPU or per-environment concurrency it just set reads nothing, cannot use ConfigSha256 for change detection, and sees a SnapStart block for a configuration that has none.
Fix: the FunctionConfiguration serializer for capacity-provider functions (the CreateFunction handler's response projection).
Traces: lambda-function-scaling-config-published-version#setup#11

Cause 2 of 7: PublishVersion's response has the same gaps plus missing creation state.
AWS: the 201 carries the same CapacityProviderConfig detail and ConfigSha256, no SnapStart, and StateReason 'The function is being created.' with StateReasonCode 'Creating'.
Emulator: same omissions as Cause 1, and StateReason/StateReasonCode are absent.
Why: a client cannot tell why the new version is not yet usable, and loses the capacity-provider detail for the version it just published.
Fix: the same projection used by the PublishVersion handler.
Traces: lambda-function-scaling-config-published-version#setup#13

Cause 3 of 7: GetFunctionConfiguration has the same gaps.
AWS: 200 with the full CapacityProviderConfig detail, ConfigSha256 and no SnapStart member.
Emulator: same omissions/extra as Cause 1.
Why: the read-back path diverges too, so the defect is not just a create-time omission - the state is not stored or not projected.
Fix: as Cause 1 (shared FunctionConfiguration projection / state).
Traces: lambda-function-scaling-config-published-version#task#19

Cause 4 of 7: GetFunctionScalingConfig reports the request instead of the applied configuration.
AWS: 200 with AppliedFunctionScalingConfig {MinExecutionEnvironments: <n>, MaxExecutionEnvironments: null} and NO RequestedFunctionScalingConfig once the change has been applied (Smithy: GetFunctionScalingConfig output AppliedFunctionScalingConfig, RequestedFunctionScalingConfig).
Emulator: AppliedFunctionScalingConfig is absent and RequestedFunctionScalingConfig {MinExecutionEnvironments: <n>} is returned instead.
Why: a client waiting for the scaling change to take effect watches AppliedFunctionScalingConfig and never sees it, so it concludes the configuration was never applied.
Fix: the applied/requested split in the function-scaling-config state and the GetFunctionScalingConfig serializer.
Traces: lambda-function-scaling-config-published-version#task#15

Cause 5 of 7: PutFunctionScalingConfig reports the wrong FunctionState.
AWS: 202 with FunctionState 'Active' for the published version it was applied to (Smithy: PutFunctionScalingConfig output FunctionState target State, success code 202).
Emulator: FunctionState 'ActiveNonInvocable'.
Why: 'ActiveNonInvocable' tells a client the version cannot be invoked, so it waits or aborts where AWS reports a usable function.
Fix: the state computed for a published version in the PutFunctionScalingConfig handler.
Traces: lambda-function-scaling-config-published-version#task#17

Cause 6 of 7: DeleteFunction answers 204 where AWS answers 202.
AWS: deleting a function that runs on a capacity provider / carries a scaling config is asynchronous and answers 202 Accepted (recorded behavior; Smithy: DeleteFunction output StatusCode httpResponseCode, so the status is response data rather than a constant).
Emulator: always 204 No Content.
Why: a client that distinguishes 'deleted' from 'deletion accepted' (and then polls) cannot do so; the asynchronous delete is indistinguishable from a completed one.
Fix: the status selection in the DeleteFunction handler.
Traces: lambda-function-scaling-config-published-version#teardown#20

Cause 7 of 7: CreateEventSourceMapping reports State 'Disabled' instead of 'Creating'.
AWS: the 202 response to a newly created mapping reports State 'Creating'; the mapping only reports a terminal state (Enabled/Disabled) once it has been processed.
Emulator: reports 'Disabled' immediately.
Why: a client that waits for 'Creating' to resolve never observes the transition and may treat the mapping as deliberately disabled.
Fix: the initial State assigned by the CreateEventSourceMapping handler.
Traces: lambda-esm-dynamodb-stream-at-timestamp-starting-position-rejected#task#9

## Evidence
Cause 1: $.CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig.ExecutionEnvironmentMemoryGiBPerVCpu expected 2, got absent; .PerExecutionEnvironmentMaxConcurrency expected 16, got absent; $.ConfigSha256 expected present, got absent; $.SnapStart expected absent, got {'ApplyOn': 'None', 'OptimizationStatus': 'Off'} (status 201 on both sides).
Cause 2: same four, plus $.StateReason expected 'The function is being created.' and $.StateReasonCode expected 'Creating', both absent.
Cause 3: same four as Cause 1 on a 200 GetFunctionConfiguration.
Cause 4: $.AppliedFunctionScalingConfig expected {'MinExecutionEnvironments': 3, 'MaxExecutionEnvironments': None}, got absent; $.RequestedFunctionScalingConfig expected absent, got {'MinExecutionEnvironments': 3}.
Cause 5: $.FunctionState expected 'Active', got 'ActiveNonInvocable'.
Cause 6: expected status 202, got 204.
Cause 7: $.State expected 'Creating', got 'Disabled'.

## Steps to Reproduce
1. CreateFunction with a CapacityProviderConfig.LambdaManagedInstancesCapacityProviderConfig (ExecutionEnvironmentMemoryGiBPerVCpu 2, PerExecutionEnvironmentMaxConcurrency 16) -> inspect the 201 body for the echoed config, ConfigSha256 and the absence of SnapStart; repeat for PublishVersion and GetFunctionConfiguration.
2. PutFunctionScalingConfig on the published version with MinExecutionEnvironments=3 -> FunctionState must be 'Active'; then GetFunctionScalingConfig -> AppliedFunctionScalingConfig must carry the value and RequestedFunctionScalingConfig must be absent.
3. DeleteFunction on that function -> 202.
4. CreateEventSourceMapping for a DynamoDB stream -> State must be 'Creating'.
