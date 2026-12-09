Issue-Source: trace-sweep-divergence
Issue-Trace: omics-run-batch-cancel-process-and-delete-runs
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-run-batch-cancel-process-and-delete-runs omics-run-batch-processed-then-deleted omics-run-cancel-then-delete-removes-run omics-workflow-run-completes-and-deletes
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|StartRunBatch|2xx->2xx|$.status
Issue-Key: omics|CancelRunBatch|2xx->4xx|$
Issue-Key: omics|CancelRunBatch|2xx->4xx|status
Issue-Key: omics|GetBatch|2xx->2xx|$.defaultRunSetting.networkingMode
Issue-Key: omics|GetBatch|2xx->2xx|$.defaultRunSetting.requesterPaysEnabled
Issue-Key: omics|GetBatch|2xx->2xx|$.defaultRunSetting.workflowOwnerId
Issue-Key: omics|GetBatch|2xx->2xx|$.runSummary.cancelledRunCount
Issue-Key: omics|GetBatch|2xx->2xx|$.runSummary.deletedRunCount
Issue-Key: omics|GetBatch|2xx->2xx|$.runSummary.failedRunCount
Issue-Key: omics|GetBatch|2xx->2xx|$.runSummary.pendingRunCount
Issue-Key: omics|GetBatch|2xx->2xx|$.runSummary.runningRunCount
Issue-Key: omics|GetBatch|2xx->2xx|$.runSummary.startingRunCount
Issue-Key: omics|GetBatch|2xx->2xx|$.runSummary.stoppingRunCount
Issue-Key: omics|GetBatch|2xx->2xx|$.status
Issue-Key: omics|GetBatch|2xx->2xx|$.submissionSummary.failedDeleteSubmissionCount
Issue-Key: omics|GetBatch|2xx->2xx|$.submissionSummary.successfulDeleteSubmissionCount
Issue-Key: omics|GetBatch|2xx->2xx|$.runSummary.completedRunCount
Issue-Key: omics|GetBatch|2xx->2xx|$.submissionSummary.successfulStartSubmissionCount
Issue-Key: omics|StartRun|2xx->2xx|$.networkingMode
Issue-Key: omics|GetRun|2xx->2xx|$.digest
Issue-Key: omics|GetRun|2xx->2xx|$.logLocation
Issue-Key: omics|GetRun|2xx->2xx|$.networkingMode
Issue-Key: omics|GetRun|2xx->2xx|$.startedBy
Issue-Key: omics|GetRun|2xx->2xx|$.workflowOwnerId
Issue-Key: omics|GetRun|2xx->2xx|$.runMode
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# Run and batch lifecycle: wrong batch status and omitted run/batch response members

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRunBatch

## Description
The run/batch state machine and its read model diverge: a new batch is reported in the wrong state (which then makes cancellation impossible), GetBatch omits its three summary structures, and StartRun/GetRun omit the run's networking and log members. Eight causes.

Cause 1 of 8: StartRunBatch reports status CREATING where AWS reports PENDING.
AWS: Smithy: StartRunBatchResponse.status targets BatchStatus with values [CREATING, PENDING, SUBMITTING, INPROGRESS, STOPPING, CANCELLED, FAILED, PROCESSED, RUNS_DELETING, RUNS_DELETE_FAILED, RUNS_DELETED]; the recorded 201 response for a newly submitted batch is status 'PENDING'.
Emulator: the 201 body reports status 'CREATING'.
Why: clients that wait for or branch on the documented initial state (PENDING) mis-sequence the batch, and operations that are legal in PENDING are refused (see cause 2).
Fix: the StartRunBatch handler / batch state machine - a newly created batch enters PENDING.
Traces: omics-run-batch-cancel-process-and-delete-runs#task#6 (also #task#7, omics-run-batch-processed-then-deleted#task#6).

Cause 2 of 8: CancelRunBatch refuses to cancel a just-created batch.
AWS: Smithy: CancelRunBatch (POST /runBatch/cancel) returns HTTP 202 with an empty body; ValidationException (400) is modeled but AWS accepts the cancel for a batch that has not finished processing.
Emulator: answers 400 with {"__type": "ValidationException", "message": "Batch <batchId> cannot be cancelled as the status is CREATING"} - fixed text 'Batch ' + id + ' cannot be cancelled as the status is ' + state, i.e. a refusal AWS does not make for this state.
Why: a client can never cancel a batch; the whole cancel path is unreachable.
Fix: the CancelRunBatch handler's state guard (and cause 1's initial state) - accept the cancel and answer 202 with an empty body.
Traces: omics-run-batch-cancel-process-and-delete-runs#task#8.

Cause 3 of 8: GetBatch never reaches CANCELLED after a cancel and omits its summary structures.
AWS: Smithy: GetBatchResponse carries defaultRunSetting (DefaultRunSetting, incl. networkingMode which defaults to RESTRICTED, requesterPaysEnabled default false, workflowOwnerId), submissionSummary (SubmissionSummary) and runSummary (RunSummary) with the per-state run counters; status moves to 'CANCELLED' after a successful CancelRunBatch.
Emulator: status polls as 'PROCESSED' (a fail_on state for this wait) and defaultRunSetting.networkingMode / requesterPaysEnabled / workflowOwnerId plus every runSummary and submissionSummary counter are absent from the 200 body.
Why: a client cannot observe cancellation nor count runs in each state; counters read as null rather than 0.
Fix: the batch state machine (cancel transition) and the GetBatch serializer / batch state.
Traces: omics-run-batch-cancel-process-and-delete-runs#task#9.

Cause 4 of 8: GetBatch omits defaultRunSetting fields and all run/submission counters.
AWS: as cause 3 - the counters are present with value 0 when nothing is in that state, and defaultRunSetting echoes networkingMode 'RESTRICTED', requesterPaysEnabled false and workflowOwnerId (the 12-digit owner account).
Emulator: those members are absent (null) instead of 0 / echoed values.
Why: arithmetic on the counters fails or silently treats null as 0 in clients.
Fix: the GetBatch serializer / batch state.
Traces: omics-run-batch-cancel-process-and-delete-runs#task#10 (also omics-run-batch-processed-then-deleted#task#7).

Cause 5 of 8: GetBatch keeps a stale successfulStartSubmissionCount after the batch's runs are deleted.
AWS: Smithy: SubmissionSummary.successfulStartSubmissionCount (Integer); the recorded value at this point in the lifecycle is 0, and runSummary counters are 0.
Emulator: successfulStartSubmissionCount is 1 and the other counters plus the defaultRunSetting members are absent.
Why: a client reconciling submissions against runs sees a submission with no run.
Fix: the batch state transitions that maintain the submission/run summaries.
Traces: omics-run-batch-cancel-process-and-delete-runs#task#14 (also omics-run-batch-processed-then-deleted#task#11).

Cause 6 of 8: StartRun omits networkingMode from its response.
AWS: Smithy: StartRunResponse.networkingMode is modeled (NetworkingMode values [RESTRICTED, VPC]); per DefaultRunSetting.networkingMode docs it defaults to RESTRICTED when the request does not specify it, and the recorded 201 body carries 'RESTRICTED'.
Emulator: the 201 body has no networkingMode member.
Why: a client cannot confirm the network isolation its run will use.
Fix: the StartRun handler/serializer - resolve the default and emit networkingMode.
Traces: omics-run-cancel-then-delete-removes-run#task#6 (also omics-workflow-run-completes-and-deletes#task#6).

Cause 7 of 8: GetRun omits logLocation, networkingMode, startedBy and workflowOwnerId and returns an unprefixed digest.
AWS: Smithy: GetRunResponse models logLocation (RunLogLocation with runLogStream/engineLogStream CloudWatch Logs ARNs), networkingMode, startedBy (RunStartedBy, the caller principal), workflowOwnerId (12-digit account) and digest (WorkflowDigest, recorded as 'sha256:<hex>').
Emulator: those four members are absent and digest is the bare hex string.
Why: a client cannot locate the run's CloudWatch Logs streams, identify who started the run, or match the run's digest against the workflow's.
Fix: the GetRun serializer / run state (populate logLocation when the run's log streams are created; keep the prefixed digest).
Traces: omics-run-cancel-then-delete-removes-run#task#8.

Cause 8 of 8: GetRun also omits runMode in the completed-run path.
AWS: as cause 7 plus runMode, recorded as 'STANDARD', and logLocation carrying both runLogStream and engineLogStream.
Emulator: digest unprefixed; logLocation, networkingMode, runMode, startedBy and workflowOwnerId absent.
Why: as cause 7; the missing logLocation is the same gap that makes the CloudWatch Logs teardown steps fail.
Fix: the GetRun serializer / run state.
Traces: omics-workflow-run-completes-and-deletes#task#7.

## Evidence
Cause 1: StartRunBatch 201 - status expected 'PENDING', got 'CREATING'.
Cause 2: CancelRunBatch - expected 202 with {}, got 400 {'__type': 'ValidationException', 'message': 'Batch 1100001 cannot be cancelled as the status is CREATING'}.
Cause 3: GetBatch 200 - status expected 'CANCELLED', got 'PROCESSED' (poll fail_on after 2 attempts); defaultRunSetting.networkingMode 'RESTRICTED', requesterPaysEnabled False, workflowOwnerId and all runSummary/submissionSummary counters missing.
Cause 4: GetBatch 200 - runSummary.* and submissionSummary.* expected 0, got None; defaultRunSetting members missing.
Cause 5: GetBatch 200 - submissionSummary.successfulStartSubmissionCount expected 0, got 1; other counters missing.
Cause 6: StartRun 201 - networkingMode expected 'RESTRICTED', got None.
Cause 7: GetRun 200 - digest expected 'sha256:7b6c0877...', got '7b6c0877...'; logLocation {'runLogStream': 'arn:aws:logs:...:log-stream:run/<runId>'}, networkingMode, startedBy, workflowOwnerId missing.
Cause 8: GetRun 200 - digest unprefixed; logLocation (runLogStream + engineLogStream), networkingMode, runMode 'STANDARD', startedBy, workflowOwnerId missing.

## Steps to Reproduce
1. Replay omics-run-batch-cancel-process-and-delete-runs: step task#6 (StartRunBatch status), task#8 (CancelRunBatch 400), task#9/task#10/task#14 (GetBatch).
2. Replay omics-run-cancel-then-delete-removes-run: step task#6 (StartRun networkingMode) and task#8 (GetRun members).
3. Replay omics-workflow-run-completes-and-deletes step task#7 (GetRun members).
