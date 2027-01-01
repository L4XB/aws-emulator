Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-core-create-runtime-alias-description-control-characters
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-core-create-runtime-alias-description-control-characters lambda-core-create-runtime-alias-runtime-name-length-edges lambda-core-create-runtime-version-name-length-edges lambda-core-delete-runtime-version-recovery-window-range lambdacore-restore-runtime-alias-name-length-bounds
Issue-Shape-Id: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Key: lambda-core|CreateRuntimeAlias|4xx->4xx|$.Message
Issue-Key: lambda-core|CreateRuntimeVersion|4xx->4xx|$.Message
Issue-Key: lambda-core|DeleteRuntimeVersion|4xx->4xx|$.Message
Issue-Key: lambda-core|RestoreRuntime|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 63352c8605b635babed176bb94b6862ba2440138

# lambda-core runtime not-found refusals return a generic message instead of AWS's per-operation text

> _Note: this issue was identified against the code base at commit `63352c8605b635babed176bb94b6862ba2440138`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRuntimeAlias

## Description
4 causes. Every runtime-scoped operation in the emulator answers an absent resource from one shared not-found path that emits the single string 'Runtime does not exist' (or 'Runtime alias does not exist'), regardless of which operation was called and which resource was actually missing. AWS words ResourceNotFoundException.$.Message per operation, and the wording carries information the generic string destroys (which of runtime / version / alias is absent, and whether the runtime exists but is not ACTIVE). The HTTP status (404) and the error class (ResourceNotFoundException) are correct in all four causes; only $.Message diverges. Shared Smithy grounding: com.amazonaws.lambdacore#ResourceNotFoundException, errorKind=client, httpError=404, members Type and Message (doc: 'The error message that describes the exception.'); the exception is modeled on CreateRuntimeAlias, CreateRuntimeVersion, DeleteRuntimeVersion and RestoreRuntime. The message texts themselves are recorded behavior only (the model does not state them), and each is FIXED text with no request- or state-derived variable parts, so it must be reproduced verbatim.

Cause 1 of 4 — CreateRuntimeAlias on an absent runtime.
AWS: Smithy CreateRuntimeAlias (POST /2026-10-01/runtimes/{RuntimeName}/aliases) models ResourceNotFoundException (httpError 404). Recorded behavior only: when {RuntimeName} names no runtime, AWS answers 404 with $.Message exactly 'Runtime does not exist!' — the trailing exclamation mark is part of the fixed text.
Emulator: 404 with $.Message 'Runtime does not exist' (exclamation mark absent).
Why: a client that string-matches or logs AWS's refusal text (test assertions, user-facing error surfacing, message-based dispatch) does not match, so a negative-path test that is green against AWS fails against the emulator or vice versa.
Fix: the not-found branch of the CreateRuntimeAlias handler must emit this operation's own message rather than delegating to the shared generic runtime-lookup message.
Traces: lambda-core-create-runtime-alias-description-control-characters#task#4; also lambda-core-create-runtime-alias-runtime-name-length-edges#task#3 and #task#4.

Cause 2 of 4 — CreateRuntimeVersion on an absent or non-ACTIVE runtime.
AWS: Smithy CreateRuntimeVersion (POST /2026-10-01/runtimes/{RuntimeName}/versions) models ResourceNotFoundException (httpError 404). Recorded behavior only: 404 with $.Message exactly 'Could not create version! Runtime does not exist or is not active.' — fixed text, no variable parts. Note it names the operation that failed and states the two conditions (absent OR not active) that produce it.
Emulator: 404 with $.Message 'Runtime does not exist'.
Why: the caller loses the 'or is not active' half of the condition, so a client whose runtime exists but is in PENDING_DELETION/CREATING is told the runtime does not exist and will try to re-create it instead of waiting or restoring it.
Fix: the not-found/not-active branch of the CreateRuntimeVersion handler.
Traces: lambda-core-create-runtime-version-name-length-edges#task#3; also #task#4.

Cause 3 of 4 — DeleteRuntimeVersion on an absent runtime version.
AWS: Smithy DeleteRuntimeVersion (DELETE /2026-10-01/runtimes/{RuntimeName}/versions/{Name}) models ResourceNotFoundException (httpError 404). Recorded behavior only: 404 with $.Message exactly 'Runtime version not found' — fixed text naming the VERSION as the missing resource.
Emulator: 404 with $.Message 'Runtime does not exist', i.e. it attributes the absence to the runtime even when the request's missing resource is the version under an existing runtime.
Why: the caller cannot tell whether it must create the runtime or only the version; cleanup/idempotency logic that treats 'runtime gone' and 'version gone' differently takes the wrong branch.
Fix: the DeleteRuntimeVersion handler must distinguish the runtime lookup from the version lookup and emit the version-specific message from the version branch.
Traces: lambda-core-delete-runtime-version-recovery-window-range#task#3; also #task#4.

Cause 4 of 4 — RestoreRuntime scoped to an absent alias.
AWS: Smithy RestoreRuntime (POST /2026-10-01/runtimes/{RuntimeName}/restore, with RuntimeAlias and RuntimeVersion as httpQuery parameters that select the scope) models ResourceNotFoundException (httpError 404). Recorded behavior only: when the RuntimeAlias query parameter names an alias that does not exist, AWS answers 404 with $.Message exactly 'Alias does not exist' — fixed text, no variable parts.
Emulator: 404 with $.Message 'Runtime alias does not exist'.
Why: same string-match divergence as cause 1; the emulator's text is a different sentence from AWS's for the same error class.
Fix: the alias-scope branch of the RestoreRuntime handler.
Traces: lambdacore-restore-runtime-alias-name-length-bounds#task#4; also #task#5.

No open issue carries these replay keys. The open issue '20261023T022015Z-lambda-core-admits-requests-aws-refuses-and-misclassifies.md' covers status/error-class divergences on the NETWORK CONNECTOR operations and does not cover any runtime-scoped message divergence; the previously filed 'lambda-core-rejection-messages-diverge-from-aws-not' issue is not open and therefore covers nothing here.

## Evidence
Cause 1 — lambda-core-create-runtime-alias-description-control-characters#task#4, CreateRuntimeAlias: status 404 expected and 404 received; $.Message value_mismatch — expected 'Runtime does not exist!', got 'Runtime does not exist'. Cluster also covers lambda-core-create-runtime-alias-runtime-name-length-edges#task#3 and #task#4 (3 affected steps).
Cause 2 — lambda-core-create-runtime-version-name-length-edges#task#3, CreateRuntimeVersion: status 404/404; $.Message value_mismatch — expected 'Could not create version! Runtime does not exist or is not active.', got 'Runtime does not exist'. Cluster also covers #task#4 (2 affected steps).
Cause 3 — lambda-core-delete-runtime-version-recovery-window-range#task#3, DeleteRuntimeVersion: status 404/404; $.Message value_mismatch — expected 'Runtime version not found', got 'Runtime does not exist'. Cluster also covers #task#4 (2 affected steps).
Cause 4 — lambdacore-restore-runtime-alias-name-length-bounds#task#4, RestoreRuntime: status 404/404; $.Message value_mismatch — expected 'Alias does not exist', got 'Runtime alias does not exist'. Cluster also covers #task#5 (2 affected steps).
In all four the HTTP status and x-amzn-errortype (ResourceNotFoundException) matched; the sole diverging key is $.Message.

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus) against the emulator built from this checkout.
2. Cause 1: POST /2026-10-01/runtimes/<runtime that does not exist>/aliases (fixture lambda-core-create-runtime-alias-description-control-characters, step task#4) — observe $.Message 'Runtime does not exist' instead of 'Runtime does not exist!'.
3. Cause 2: POST /2026-10-01/runtimes/<runtime that does not exist>/versions (fixture lambda-core-create-runtime-version-name-length-edges, step task#3) — observe 'Runtime does not exist' instead of 'Could not create version! Runtime does not exist or is not active.'.
4. Cause 3: DELETE /2026-10-01/runtimes/<runtime>/versions/<version that does not exist> (fixture lambda-core-delete-runtime-version-recovery-window-range, step task#3) — observe 'Runtime does not exist' instead of 'Runtime version not found'.
5. Cause 4: POST /2026-10-01/runtimes/<runtime>/restore?RuntimeAlias=<alias that does not exist> (fixture lambdacore-restore-runtime-alias-name-length-bounds, step task#4) — observe 'Runtime alias does not exist' instead of 'Alias does not exist'.
6. Re-replay the four fixture/step bindings above to confirm each message now matches.
