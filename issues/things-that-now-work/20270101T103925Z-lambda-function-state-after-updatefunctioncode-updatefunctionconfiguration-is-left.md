Issue-Source: trace-sweep-divergence
Issue-Trace: lam-err-code-signing-warn-then-enforce
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lam-err-code-signing-warn-then-enforce lam-err-revision-id-function-mutations lambda-alias-traffic-shifting lambda-create-function-arm64-and-invalid-architecture-lists lambda-function-code-from-versioned-s3-bucket-and-missing-sources lambda-function-core-lifecycle lambda-function-crud-with-tag-round-trip lambda-function-lifecycle-crud lambda-publish-version-with-stale-revision-and-code-hash-after-code-update lambda-update-function-code-architectures-enum lambda-update-function-code-architectures-list-length lambda-version-alias-routing update-function-code-s3-bucket-63-chars-loads-64-and-2-refused update-function-code-s3-source-round-trip lambda-configuration-members-bounds-and-revision-preconditions lambda-integer-members-sent-as-numeric-strings lambda-integer-members-sent-as-strings lambda-invalid-updates-right-after-valid-updates
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.State
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.StateReason
Issue-Key: lambda|UpdateFunctionCode|2xx->2xx|$.StateReasonCode
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatus
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatusReason
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.LastUpdateStatusReasonCode
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.Role
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Architectures
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.CodeSha256
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.CodeSize
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Description
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.EphemeralStorage
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.FunctionArn
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.FunctionName
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Handler
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.LastModified
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.LastUpdateStatus
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.LoggingConfig
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.MemorySize
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.PackageType
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.RevisionId
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Role
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Runtime
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.RuntimeVersionConfig
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.SnapStart
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.State
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.StateReason
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.StateReasonCode
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Timeout
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.TracingConfig
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|$.Version
Issue-Key: lambda|UpdateFunctionCode|2xx->4xx|status
Issue-Key: lambda|PublishVersion|2xx->2xx|$.Role
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->4xx|$.Message
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: fa33d8eecae4dbdb6f9339cb0d34fdf75b2e5172

# lambda function state after UpdateFunctionCode/UpdateFunctionConfiguration is left transient and the refused role is committed (5 causes)

> _Note: this issue was identified against the code base at commit `fa33d8eecae4dbdb6f9339cb0d34fdf75b2e5172`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFunctionCode

## Description
5 causes. A mutation of an existing function leaves the function's lifecycle members in a transient, wrong state (State/StateReason/StateReasonCode on UpdateFunctionCode, LastUpdateStatus/LastUpdateStatusReason/LastUpdateStatusReasonCode on read), that stuck state then makes the emulator refuse a legitimate follow-up UpdateFunctionCode with 409, and the execution role that the same flow should have refused is committed and read back by GetFunctionConfiguration and PublishVersion. A fifth cause on the same configuration surface: an integer member sent as a JSON string is refused with the emulator's own parser text.

Cause 1 of 5: UpdateFunctionCode reports an Active function as Pending/Restoring.
AWS: Smithy: UpdateFunctionCode -> FunctionConfiguration with State (enum com.amazonaws.lambda#State: Pending|Active|Inactive|Failed|Deactivating|Deactivated|ActiveNonInvocable|Deleting), StateReason and StateReasonCode (enum StateReasonCode: Idle|Creating|Restoring|...). Updating the code of a function that is already Active returns State 'Active' with StateReason and StateReasonCode absent - a code update is tracked by LastUpdateStatus, not by State; State returns to 'Pending' with StateReasonCode 'Restoring' only when an idled (Inactive) function is being restored. The recorded responses for these 16 steps are State 'Active' with no StateReason/StateReasonCode.
Emulator: returns State 'Pending', StateReason 'The function is being restored.' and StateReasonCode 'Restoring' for every code update, whether or not the function was ever idled (contrast cause 3, whose recorded response genuinely is Pending/Restoring - the emulator emits the restore triple unconditionally).
Why: State is what a client - and the SDK's function-active/function-updated waiters - reads to decide the function may be invoked. Reporting Pending/Restoring after every code update makes an active function look idled-and-restoring, so callers that gate on State=='Active' poll, stall or re-drive work that is already done.
Fix: the UpdateFunctionCode handler's function state transition (the function state machine/state store) - a code update on an Active function must keep State 'Active' and leave StateReason/StateReasonCode unset.
Traces: lam-err-code-signing-warn-then-enforce#task#4 (cluster of 16: also lam-err-revision-id-function-mutations#task#9, lambda-alias-traffic-shifting#task#5, lambda-create-function-arm64-and-invalid-architecture-lists#task#14, lambda-function-code-from-versioned-s3-bucket-and-missing-sources#task#28, lambda-function-core-lifecycle#task#3, lambda-function-crud-with-tag-round-trip#task#8, lambda-function-lifecycle-crud#task#10, lambda-publish-version-with-stale-revision-and-code-hash-after-code-update#task#5/#10/#15, lambda-update-function-code-architectures-enum#task#7, lambda-update-function-code-architectures-list-length#task#7, lambda-version-alias-routing#task#10, update-function-code-s3-bucket-63-chars-loads-64-and-2-refused#task#10, update-function-code-s3-source-round-trip#task#7).

Cause 2 of 5: GetFunctionConfiguration never settles LastUpdateStatus and reads back the refused role.
AWS: Smithy: FunctionConfiguration.LastUpdateStatus (enum Successful|Failed|InProgress), LastUpdateStatusReason, LastUpdateStatusReasonCode (enum LastUpdateStatusReasonCode - note it has no 'Creating' member; 'Creating' exists only in StateReasonCode). Once a create/update has settled the read reports LastUpdateStatus 'Successful' with LastUpdateStatusReason and LastUpdateStatusReasonCode absent. Role is the execution role currently applied to the function: the preceding UpdateFunctionConfiguration that named a role Lambda cannot assume is refused 400 InvalidParameterValueException ('The role defined for the function cannot be assumed by Lambda.' - fixed text, no request-derived part), so Role still reads as the role that was last accepted.
Emulator: LastUpdateStatus 'InProgress' with LastUpdateStatusReason 'The function is being created.' and LastUpdateStatusReasonCode 'Creating', and Role is the non-assumable role from the refused update.
Why: a client polling GetFunctionConfiguration until LastUpdateStatus=='Successful' never finishes; LastUpdateStatusReasonCode 'Creating' is outside the modeled enum, so a strict SDK fails to deserialize the member; and an operator auditing the function reads an execution role AWS would never have stored.
Fix: the CreateFunction/UpdateFunctionConfiguration state transition (LastUpdateStatus must reach Successful and the two reason members must be cleared) plus the UpdateFunctionConfiguration role validation, so the refused role is never committed. The open issue 20261230T133536Z-lambda-configuration-members-are-dropped-invented-or-left.md covers the missing 400 on the preceding step (its cause 9) but does not carry this step's keys for the committed Role or the stuck LastUpdateStatus.
Traces: lambda-configuration-members-bounds-and-revision-preconditions#task#20.

Cause 3 of 5: UpdateFunctionCode refuses a legitimate code update with 409 ResourceConflictException.
AWS: Smithy: UpdateFunctionCode models ResourceConflictException at httpError 409 ('The resource already exists, or another operation is in progress.'), but this request succeeds: HTTP 200 with the full FunctionConfiguration (here State 'Pending', StateReason 'The function is being restored.', StateReasonCode 'Restoring', LastUpdateStatus 'Successful' - the function had been idled, so the restore triple is correct for this step).
Emulator: 409, with no FunctionConfiguration members at all.
Why: the update is rejected outright, so the client cannot change the function's code and every assertion over the returned configuration is unanswerable; it is a conflict the service invented, not one the caller caused.
Fix: the UpdateFunctionCode handler's in-progress conflict gate - it must not treat the emulator's own never-settling LastUpdateStatus='InProgress'/State='Pending' (causes 1-2) as a concurrent operation on the function.
Traces: lambda-configuration-members-bounds-and-revision-preconditions#task#21.

Cause 4 of 5: PublishVersion snapshots the refused execution role into the published version.
AWS: Smithy: PublishVersion -> FunctionConfiguration (201). The version is an immutable snapshot of $LATEST's configuration, so Role is the execution role currently applied to the function - the last one AWS accepted, not one it refused.
Emulator: Role is the non-assumable role the earlier UpdateFunctionConfiguration should have rejected (cause 2).
Why: the published, immutable version permanently records an execution role AWS never accepted, so a client pinning traffic to that version believes it runs under a role that was never applied.
Fix: the same root as cause 2 - the refused role must not reach the stored configuration; PublishVersion serializes Role from that stored state.
Traces: lambda-configuration-members-bounds-and-revision-preconditions#task#24.

Cause 5 of 5: UpdateFunctionConfiguration's integer-as-string refusal uses the emulator's parser text.
AWS: Smithy: UpdateFunctionConfiguration.Timeout and .MemorySize are integers (@range 1..5400 and 128..32768). A JSON string where an integer is modeled is refused 400 with Message = 'STRING_VALUE can not be converted to an Integer' - the whole text is fixed, there is no request-derived part. The recorded x-amzn-errortype header is a differently shaped value from the bare error-code token the emulator sends (the fixture records its shape, not its value).
Emulator: 400 with Message = 'expected number, got string' and x-amzn-errortype 'ValidationException'.
Why: Message is the only machine-usable detail Lambda returns for a deserialization refusal; a client or test matching AWS's sentence does not recognize the refusal, and the emulator's text does not name the target type in AWS's vocabulary.
Fix: the JSON request deserializer for integer-typed members shared by the configuration handlers. The open issue 20261230T133536Z-lambda-validationexception-messages-diverge-in-error-ordering-integer.md describes the same sentence as its cause 3, but the replay reports this cluster as unowned (its keys are $.Message and $headers.x-amzn-errortype, not the $.message that issue carries), so it is filed here and must be closed against these steps.
Traces: lambda-integer-members-sent-as-numeric-strings#task#4 (cluster of 7: also lambda-integer-members-sent-as-numeric-strings#task#5/#6, lambda-integer-members-sent-as-strings#task#4/#5/#6, lambda-invalid-updates-right-after-valid-updates#task#11).

## Evidence
Cause 1 (UpdateFunctionCode, 200->200): expected $.State 'Active' with $.StateReason and $.StateReasonCode absent; actual $.State 'Pending', $.StateReason 'The function is being restored.', $.StateReasonCode 'Restoring'. 16 affected steps.
Cause 2 (GetFunctionConfiguration, 200->200): expected $.LastUpdateStatus 'Successful' with $.LastUpdateStatusReason/$.LastUpdateStatusReasonCode absent and $.Role the previously applied execution role; actual $.LastUpdateStatus 'InProgress', $.LastUpdateStatusReason 'The function is being created.', $.LastUpdateStatusReasonCode 'Creating' (not a member of the LastUpdateStatusReasonCode enum) and $.Role the role the refused UpdateFunctionConfiguration named.
Cause 3 (UpdateFunctionCode): expected status 200 with the full FunctionConfiguration ($.State 'Pending', $.StateReason 'The function is being restored.', $.StateReasonCode 'Restoring', $.LastUpdateStatus 'Successful', $.Timeout, $.MemorySize, $.EphemeralStorage, $.LoggingConfig, $.RevisionId ...); actual status 409 with none of those members present.
Cause 4 (PublishVersion, 201->201): expected $.Role the execution role AWS accepted; actual the non-assumable role from the refused configuration update.
Cause 5 (UpdateFunctionConfiguration, 400->400): expected $.Message 'STRING_VALUE can not be converted to an Integer' (fixed text, no variable part) and an x-amzn-errortype of the recorded shape; actual $.Message 'expected number, got string' and x-amzn-errortype 'ValidationException'. 7 affected steps.

## Steps to Reproduce
Replay the wire corpus simparity-wire-aws-v1 against the emulator and inspect: lam-err-code-signing-warn-then-enforce step task#4 (cause 1; 15 further steps listed under Traces); lambda-configuration-members-bounds-and-revision-preconditions steps task#20 (cause 2), task#21 (cause 3) and task#24 (cause 4); lambda-integer-members-sent-as-numeric-strings step task#4 (cause 5, plus task#5/#6, lambda-integer-members-sent-as-strings task#4..#6 and lambda-invalid-updates-right-after-valid-updates task#11). All five clusters must be re-replayed before the issue is closed.
