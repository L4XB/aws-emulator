Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.get-session-reports-the-assigned-worker-and-its-log-streams deadline.search-steps-scoped-to-a-job-returns-only-that-jobs-step deadline.update-step-addressed-through-another-job-rejected
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline.get-session-reports-the-assigned-worker-and-its-log-streams|run#14|KeyError|assert got["workerLog"] == worker_log, f"the worker log is the fleet group's worker stream, got {got['workerLog']!r}"
Issue-Key: deadline.search-steps-scoped-to-a-job-returns-only-that-jobs-step|_until#7|AssertionError|raise AssertionError(f"{label} did not happen; last read {seen!r}")
Issue-Key: deadline.update-step-addressed-through-another-job-rejected|run#6|AssertionError|assert code == _GONE, f"UpdateStep through another job: code {code!r}"
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# deadline: GetSession never reports workerLog, a job on a fleet-less queue is held READY for 15 s before reconciling to NOT_COMPATIBLE, and UpdateStep answers NotImplemented instead of refusing a step addressed through another job

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSession

## Description
Three independent root causes found in the Deadline Cloud emulator by the behavioral suite. Each is listed with the failing check(s) it is grounded in; all three must be closed before this issue is submitted.

Cause 1 of 3: GetSession omits the `workerLog` member for a session assigned to a worker.
AWS: Smithy model com.amazonaws.deadline#GetSession output declares `workerLog` (target LogConfiguration) — "The worker log for the session." — alongside the required `log`. For a session the scheduler assigned to a worker, AWS answers HTTP 200 with BOTH log configurations: `log` is the session's stream (logDriver "awslogs", options logGroupName /aws/deadline/<farmId>/<queueId>, logStreamName <sessionId>) and `workerLog` is the worker's own stream in the FLEET's group (logDriver "awslogs", options logGroupName /aws/deadline/<farmId>/<fleetId>, logStreamName <workerId>). The fixed parts are the logDriver value, the empty `parameters` map and the /aws/deadline/<farm>/<fleet> group-name shape; the farm, fleet and worker ids are values taken from the request and the emulator's state, never literal values from one run.
Emulator: GetSession returns 200 with `log` correct (the check's earlier assertions on sessionId, fleetId, workerId, lifecycleStatus STARTED, absence of endedAt/targetLifecycleStatus and on `log` all passed) but with no `workerLog` key at all, so the client sees KeyError: 'workerLog'. The handler hard-codes it: `worker_log: None` with the comment that no worker's log is stored.
Why: a worker agent or an operator reading a session cannot find the worker-side log stream, so worker logs are unreachable through the API and any code that dereferences `workerLog` for a running session breaks.
Fix: the GetSession handler's output assembly, plus the worker-log destination the fleet's worker-log state already models (crate::state worker_logs).
Traces: services/service-com-amazonaws-deadline-deadline/src/ops/get_session.rs:228 (`worker_log: None`); failing check deadline.get-session-reports-the-assigned-worker-and-its-log-streams.

Cause 2 of 3: a job created on a queue with no active queue-fleet association stays taskRunStatus READY far too long before it reconciles to NOT_COMPATIBLE.
AWS: a job whose queue has no fleet that can run it settles to taskRunStatus NOT_COMPATIBLE (modeled TaskRunStatus value) with its lifecycle settled; AWS applies that reconciliation promptly after CreateJob, so a client polling GetJob every couple of seconds observes NOT_COMPATIBLE within a few seconds of CREATE_COMPLETE. Recorded behavior only for the exact latency; the model documents the status, not a duration.
Emulator: GetJob keeps answering 200 with lifecycleStatus "CREATE_COMPLETE", lifecycleStatusMessage "The job was created and is ready to be scheduled.", taskRunStatus "READY" and taskRunStatusCounts {"READY": 1} for the whole of the emulator's self-chosen 15-second reconcile span (crate::state::JOB_RECONCILE_AFTER = 15 s), so a client polling for ten seconds after creation never sees NOT_COMPATIBLE and a search over the queue never reports the settled steps.
Why: a client that waits for a job to settle before searching or scheduling reads a scheduleable (READY) job that no fleet can ever pick up, and times out or acts on the wrong status; the step statuses that follow from it (taskRunStatus NOT_COMPATIBLE, lifecycleStatus UPDATE_SUCCEEDED in SearchSteps/GetStep) are never reached either.
Fix: the clock-owed job reconciliation in crate::state (the JOB_RECONCILE_AFTER span and Job::settle's reconcile branch) — the no-compatible-fleet verdict must be observable on the same timescale as AWS's, not deferred 15 s behind CREATE_COMPLETE.
Traces: services/service-com-amazonaws-deadline-deadline/src/state.rs:304 (JOB_RECONCILE_AFTER) and state.rs:1235-1253 (Job::settle reconcile branch); failing check deadline.search-steps-scoped-to-a-job-returns-only-that-jobs-step (last read: taskRunStatus 'READY' ~10 s after CreateJob on a queue with no fleet association).

Cause 3 of 3: UpdateStep answers the scaffold's NotImplemented instead of refusing a stepId that belongs to a sibling job.
AWS: Smithy com.amazonaws.deadline#UpdateStep (PATCH /2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}/steps/{stepId}) models ResourceNotFoundException (HTTP 404). A step is reachable only through its own job, so UpdateStep addressed with another job's jobId refuses with HTTP 404, error code ResourceNotFoundException and message "Resource of type step with id <stepId> does not exist." — the fixed text is "Resource of type step with id " … " does not exist." and <stepId> is the step id from the request, not a literal from any one run. The refused update must leave both steps untouched.
Emulator: the call fails with error code 'NotImplemented' (the unimplemented-operation channel, HTTP 501), which is not a modeled error of UpdateStep at all.
Why: a client cannot distinguish a wrong address from a server-side gap — it gets a non-modeled 501 where its SDK expects a retry-free 404 ResourceNotFoundException, so cross-job isolation of steps is unverifiable and error handling branches wrongly. NOTE: an auto-filed issue for the UNIMPLEMENTED `UpdateStep` stub (services/service-com-amazonaws-deadline-deadline/src/ops/update_step.rs) covers the check deadline.update-step-cancel-reaches-the-steps-that-depend-on-it-and-not-their-dependencies; it does not carry this check's replay key, so the cross-job refusal is filed here.
Fix: implement the UpdateStep handler's address validation in services/service-com-amazonaws-deadline-deadline/src/ops/update_step.rs — resolve the step under the addressed farm/queue/job only and raise the modeled ResourceNotFoundException otherwise.
Traces: failing check deadline.update-step-addressed-through-another-job-rejected (AssertionError: UpdateStep through another job: code 'NotImplemented').

## Evidence
Cause 1 — deadline.get-session-reports-the-assigned-worker-and-its-log-streams:
  expected: GetSession 200 with workerLog == {'logDriver': 'awslogs', 'parameters': {}, 'options': {'logGroupName': '/aws/deadline/<farmId>/<fleetId>', 'logStreamName': '<workerId>'}}
  actual:   response has no 'workerLog' key — "KeyError: 'workerLog'" at the assertion `got['workerLog'] == worker_log`; handler sets `worker_log: None` (get_session.rs:228). Everything earlier in the same response matched, including `log`.

Cause 2 — deadline.search-steps-scoped-to-a-job-returns-only-that-jobs-step:
  expected: GetJob on a job created on a queue with NO queue-fleet association settles to taskRunStatus 'NOT_COMPATIBLE' promptly after CREATE_COMPLETE
  actual:   AssertionError: job plates settling did not happen; last read GetJob 200 {'lifecycleStatus': 'CREATE_COMPLETE', 'lifecycleStatusMessage': 'The job was created and is ready to be scheduled.', 'taskRunStatus': 'READY', 'taskRunStatusCounts': {'READY': 1}, ...} roughly 10 s after CreateJob. The emulator defers the verdict by JOB_RECONCILE_AFTER = 15 s (state.rs:304).

Cause 3 — deadline.update-step-addressed-through-another-job-rejected:
  expected: UpdateStep(stepId=<step of job A>, jobId=<job B>) -> HTTP 404, code ResourceNotFoundException, message 'Resource of type step with id <step-id> does not exist.'
  actual:   AssertionError: UpdateStep through another job: code 'NotImplemented' (unimplemented-operation channel, HTTP 501; not a modeled UpdateStep error).

## Steps to Reproduce
Boot the emulator and replay these behavioral checks against it:

Cause 1: CreateFarm; CreateFleet (wait ACTIVE); CreateQueue; CreateQueueFleetAssociation; CreateWorker + UpdateWorker status=STARTED with host capabilities; CreateJob with a one-step/one-task JSON template (priority 50) and requeue until taskRunStatus READY; call UpdateWorkerSchedule as the worker until it is handed an assignedSession; then GetSession(farmId, queueId, jobId, sessionId) and read `workerLog` — the key is absent.

Cause 2: CreateFarm; CreateQueue with jobRunAsUser.runAs=WORKER_AGENT_USER and NO queue-fleet association; CreateJob with a one-step JSON template; poll GetJob for ~10 s — taskRunStatus stays 'READY' with lifecycleStatus 'CREATE_COMPLETE' instead of settling to 'NOT_COMPATIBLE'; SearchSteps over the queue therefore never reports the settled steps.

Cause 3: CreateFarm; CreateQueue; CreateFleet (ACTIVE) + CreateQueueFleetAssociation; CreateJob twice from a two-step template (Simulate -> Compose), take job A's upstream stepId via ListSteps, then call UpdateStep(farmId, queueId, jobId=job B, stepId=<job A's step>, targetTaskRunStatus='SUSPENDED') — it answers code 'NotImplemented' instead of 404 ResourceNotFoundException 'Resource of type step with id <step-id> does not exist.'
