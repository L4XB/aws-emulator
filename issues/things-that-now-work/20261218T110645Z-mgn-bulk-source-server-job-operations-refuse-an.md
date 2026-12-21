Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-source-server-bulk-job-error-paths
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-source-server-bulk-job-error-paths
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|StartCutover|4xx->4xx|$.__type
Issue-Key: mgn|StartCutover|4xx->4xx|$.errors
Issue-Key: mgn|StartCutover|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|StartCutover|4xx->4xx|status
Issue-Key: mgn|StartTest|4xx->4xx|$.__type
Issue-Key: mgn|StartTest|4xx->4xx|$.errors
Issue-Key: mgn|StartTest|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|StartTest|4xx->4xx|status
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$.__type
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$.errors
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|TerminateTargetInstances|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: ad8b237ed6dce471407519c23f8ea877602efbc6

# mgn bulk source-server job operations refuse an unknown source server with 400 ValidationException instead of the modeled 409 ConflictException (3 causes)

> _Note: this issue was identified against the code base at commit `ad8b237ed6dce471407519c23f8ea877602efbc6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCutover

## Description
Three net-new root causes in the mgn (ApplicationMigrationService) crate, all on the error path of the three BULK source-server job operations: StartCutover, StartTest and TerminateTargetInstances. Each takes a `sourceServerIDs` list and, when an id in that list names no source server, AWS refuses the whole request with HTTP 409 ConflictException whose `errors` list carries one per-server ErrorDetails entry explaining WHICH id failed and why. The emulator instead refuses with HTTP 400 ValidationException and no per-server detail at all. The three handlers are separate code paths and each must be closed on its own.

Shared AWS contract (Smithy com.amazonaws.mgn, services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): all three operations bind POST /<OperationName> with success code 202, input {sourceServerIDs (required, list, @length 1..200), tags, accountID} and model exactly three errors - ConflictException (httpError 409), UninitializedAccountException (400) and ValidationException (400). ConflictException is the structure {message, code, resourceId, resourceType, errors}, where `errors` -> ConflictExceptionErrors, a list of ErrorDetails {message, code, resourceId, resourceType} documented as 'Conflict Exception specific errors.'. The recorded responses show the per-entry shape AWS uses for an unresolvable member of the batch: code = 'ResourceNotFoundException', resourceType = the fixed type word 'Source server', resourceId = the offending id taken verbatim from the request's sourceServerIDs, and message = the fixed template "Source server with Id: '<sourceServerID>' was not found" - fixed text "Source server with Id: '" + the request's id + "' was not found". The id quoted in the traces below ('s-0123456789abcdef0') is one recording's probe value filling that template; it is not part of the requirement. The top-level body also carries __type 'com.amazon.mgn#ConflictException' and the header x-amzn-errortype: ConflictException. Note that the top-level `message` member already matches in all three clusters - only the status, the exception identity and the `errors` list diverge.

Cause 1 of 3: StartCutover answers 400 ValidationException instead of 409 ConflictException for an unknown sourceServerID.
AWS: Smithy StartCutover - POST /StartCutover, success 202, errors ConflictException(409) / UninitializedAccountException(400) / ValidationException(400). Recorded: 409, __type 'com.amazon.mgn#ConflictException', x-amzn-errortype 'ConflictException', errors = [{message: "Source server with Id: '<id>' was not found", code: 'ResourceNotFoundException', resourceId: <the request's id>, resourceType: 'Source server'}].
Emulator: 400 with __type 'com.amazon.mgn#ValidationException' and x-amzn-errortype 'ValidationException'; the `errors` list is absent from the body entirely.
Why: a client batching a cutover over up to 200 servers relies on the 409's errors[] to learn which ids were rejected and to retry the remainder. Against the emulator it gets a flat 400 that reads as a malformed request, with no indication that the request was well formed and one server id simply does not exist, so it can neither report nor repair the bad id. SDK error-type dispatch also takes the ValidationException branch instead of the ConflictException branch.
Fix: the StartCutover handler's source-server resolution and error path - resolve every element of sourceServerIDs against source-server state before starting a job, and when one does not resolve refuse with the modeled ConflictException (409) carrying an ErrorDetails entry per unresolved id, not with ValidationException.
Traces: mgn-source-server-bulk-job-error-paths#task#1.

Cause 2 of 3: StartTest answers 400 ValidationException instead of 409 ConflictException for an unknown sourceServerID.
AWS: Smithy StartTest - POST /StartTest, success 202, same three modeled errors. Recorded: 409 ConflictException with the same errors[] entry shape (code 'ResourceNotFoundException', resourceType 'Source server', resourceId = the request's id, message per the template above).
Emulator: 400, __type 'com.amazon.mgn#ValidationException', x-amzn-errortype 'ValidationException', errors absent.
Why: identical consequence on the test-launch path - a test launch over a batch of servers cannot distinguish 'one of these ids is stale' from 'this request is invalid', so automation that would skip the stale id instead aborts or retries the whole batch.
Fix: the StartTest handler's source-server resolution and error path, as in cause 1.
Traces: mgn-source-server-bulk-job-error-paths#task#2.

Cause 3 of 3: TerminateTargetInstances answers 400 ValidationException instead of 409 ConflictException for an unknown sourceServerID.
AWS: Smithy TerminateTargetInstances - POST /TerminateTargetInstances, success 202, same three modeled errors. Recorded: 409 ConflictException with the same per-server errors[] entry.
Emulator: 400, __type 'com.amazon.mgn#ValidationException', x-amzn-errortype 'ValidationException', errors absent.
Why: identical consequence on the teardown path; cleanup tooling that terminates target instances for a list of servers cannot tell which server id was rejected, so it cannot complete the termination of the valid remainder and may leave target instances running.
Fix: the TerminateTargetInstances handler's source-server resolution and error path, as in cause 1.
Traces: mgn-source-server-bulk-job-error-paths#task#3.

RELATED OPEN ISSUES (none cover these three causes): 20261215T031800Z-mgn-uninitialized-account-refusal-masks-modeled-404-and.md reports nine OTHER mgn operations answering 400 UninitializedAccountException where AWS answers a modeled 404/409 - it covers PutSourceServerAction and ListSourceServerActions but not the three bulk job operations here, and the emulator's refusal here is ValidationException rather than UninitializedAccountException. 20261216T082903Z-mgn-account-initialization-gate-never-refuses-an-un.md concerns the account gate and UpdateSourceServerReplicationType, not these operations.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (emulator_up true; /__admin/health answered 200 and the data listener accepts). 428 steps, 352 passed, 57 mismatched, 16 divergence clusters, score 82.2%.

All three clusters come from fixture mgn-source-server-bulk-job-error-paths, verdict mismatch, expected_status 409, actual_status 400, affected_count 1 each, stub_path empty, owned_by empty.

[cause 1] service=mgn|StartCutover|status=409->400, step task#1. Detail, verbatim:
  status: expected 409, got 400
  $.errors: missing (expected [{'message': "Source server with Id: 's-0123456789abcdef0' was not found", 'code': 'ResourceNotFoundException', 'resourceId': 's-0123456789abcdef0', 'resourceType': 'Source server'}], got None)
  $.__type: value_mismatch (expected 'com.amazon.mgn#ConflictException', got 'com.amazon.mgn#ValidationException')
  $headers.x-amzn-errortype: value_mismatch (expected 'ConflictException', got 'ValidationException')

[cause 2] service=mgn|StartTest|status=409->400, step task#2. Detail is identical member-for-member to cause 1 (status 409->400; $.errors missing with the same single ErrorDetails entry; $.__type 'com.amazon.mgn#ConflictException' -> 'com.amazon.mgn#ValidationException'; x-amzn-errortype 'ConflictException' -> 'ValidationException').

[cause 3] service=mgn|TerminateTargetInstances|status=409->400, step task#3. Detail is identical member-for-member to causes 1 and 2.

Expected (recorded AWS), per operation: HTTP 409; body __type 'com.amazon.mgn#ConflictException'; header x-amzn-errortype: ConflictException; errors = a one-entry ConflictExceptionErrors list for the single unresolvable id, {code: 'ResourceNotFoundException', resourceType: 'Source server', resourceId: <the sourceServerIDs element from the request>, message: "Source server with Id: '<that id>' was not found"}. Fixed text: "Source server with Id: '" and "' was not found"; variable part: the id from the request (here 's-0123456789abcdef0').
Actual (emulator), per operation: HTTP 400; __type 'com.amazon.mgn#ValidationException'; x-amzn-errortype 'ValidationException'; no errors member. The top-level message member was not reported as diverging.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json):
  StartCutover: POST /StartCutover, success 202, input sourceServerIDs (required list @length 1..200) + tags + accountID; errors ConflictException(409), UninitializedAccountException(400), ValidationException(400).
  StartTest: POST /StartTest, success 202, same input and same three errors.
  TerminateTargetInstances: POST /TerminateTargetInstances, success 202, same input and same three errors.
  ConflictException: client error, httpError 409, members {message, code, resourceId, resourceType, errors -> ConflictExceptionErrors}.
  ErrorDetails: structure {message, code, resourceId, resourceType}.
  ValidationException: client error, httpError 400, members {message, code, reason, fieldList} - it has no errors member, which is why the per-server detail cannot be carried on the emulator's current refusal at all.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1, or just fixture mgn-source-server-bulk-job-error-paths (replay_wire_corpus).
3. Cause 1 - step task#1: POST /StartCutover with sourceServerIDs containing a single id that names no source server in state. Emulator answers 400 with __type 'com.amazon.mgn#ValidationException' and x-amzn-errortype 'ValidationException' and no errors member; AWS answers 409 ConflictException with errors=[{code 'ResourceNotFoundException', resourceType 'Source server', resourceId <that id>, message "Source server with Id: '<that id>' was not found"}].
4. Cause 2 - step task#2: POST /StartTest with the same unknown sourceServerIDs element; same 400 ValidationException instead of 409 ConflictException with errors[].
5. Cause 3 - step task#3: POST /TerminateTargetInstances with the same unknown sourceServerIDs element; same 400 ValidationException instead of 409 ConflictException with errors[].
6. Re-replay all three fixture steps after the fix; ALL THREE must pass before closing this issue.
