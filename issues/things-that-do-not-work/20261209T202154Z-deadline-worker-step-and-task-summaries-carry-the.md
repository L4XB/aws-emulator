Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-job-step-listing
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-job-step-listing deadline-job-step-read-after-no-fleet-settles deadline-job-step-task-reads deadline-queue-job-parameters-storage-profile-and-batch-updates deadline-customer-managed-worker-registration-lifecycle deadline-worker-batch-get-job-entity
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].lifecycleStatus
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].lifecycleStatusMessage
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].updatedAt
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].updatedBy
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].lifecycleStatus
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].lifecycleStatusMessage
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.ASSIGNED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.CANCELED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.FAILED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.INTERRUPTING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.PENDING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.READY
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.RUNNING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.SCHEDULED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.STARTING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.SUCCEEDED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].taskRunStatusCounts.SUSPENDED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="comp"].updatedBy
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].lifecycleStatus
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].lifecycleStatusMessage
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.ASSIGNED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.CANCELED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.FAILED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.INTERRUPTING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.PENDING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.READY
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.RUNNING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.SCHEDULED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.STARTING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.SUCCEEDED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].taskRunStatusCounts.SUSPENDED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[name="light"].updatedBy
Issue-Key: deadline|ListTasks|2xx->2xx|$.tasks[*]
Issue-Key: deadline|ListWorkers|2xx->2xx|$.workers[*]
Issue-Key: deadline|GetWorker|2xx->2xx|$.hostProperties
Issue-Key: deadline|ListWorkers|2xx->2xx|$.workers[*].hostProperties
Issue-Related: 20261209T202154Z-deadline-job-and-step-reads-omit-taskrunstatuscounts-and.md
Issue-Related: 20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md
Issue-Related: 20261209T202154Z-deadline-update-operations-never-persist-new-values-or.md
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline worker, step and task summaries carry the wrong member set

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSteps

## Description
Eight failing clusters in which a list/get summary carries members AWS does not put there and drops members AWS does. All eight must be closed.

Cause 1 of 8: ListSteps does not reflect an applied step update - lifecycleStatus stays at the create value, and the step's update members are absent.
AWS: StepSummary carries lifecycleStatus (modeled StepLifecycleStatus), lifecycleStatusMessage, updatedAt (@timestampFormat date-time) and updatedBy. After a step update is applied AWS reports lifecycleStatus 'UPDATE_SUCCEEDED' (not the create-time 'CREATE_COMPLETE'), stamps updatedAt, sets updatedBy to the principal that made the change ('deadline.amazonaws.com' when the service's own reconciliation made it), and sets lifecycleStatusMessage to 'Tasks updated to <STATUS>: <n>. Tasks failed to update: <n>. Tasks skipped: <n>.' - fixed text with the status name and three counts taken from the update and the step's state.
Emulator: returns lifecycleStatus 'CREATE_COMPLETE' with updatedAt, updatedBy and lifecycleStatusMessage all absent.
Why: a client cannot tell a freshly created step from one the service has already reconciled, so it waits forever for UPDATE_SUCCEEDED or acts on a stale status.
Fix: the step lifecycle transition in the deadline step state plus ListSteps' summary assembly. NOTE: the open issue 20261209T111752Z-deadline-updatestep-stub.md (UpdateStep stub) and 20261209T111752Z-deadline-getsession-never-reports-workerlog-a-job-on.md cover other UpdateStep gaps and do not carry this step's replay key.
Traces: deadline-job-step-listing#task#5 (also deadline-job-step-read-after-no-fleet-settles#task#5, deadline-job-step-task-reads#task#5, deadline-queue-job-parameters-storage-profile-and-batch-updates#task#11).

Cause 2 of 8: the same ListSteps defect on a multi-step job - BOTH named steps report CREATE_COMPLETE with no updatedBy/lifecycleStatusMessage, so it is not a single-step artefact. Traces: deadline-job-step-listing#task#6.

Cause 3 of 8: ListTasks omits tasks[].updatedAt and tasks[].updatedBy. AWS stamps both on a TaskSummary once the task's run status has been changed (updatedBy 'deadline.amazonaws.com' for a service-driven change). Emulator: both absent. Fix: ListTasks summary assembly + the task state's update stamps. Traces: deadline-job-step-task-reads#task#6.

Cause 4 of 8: ListTasks puts createdAt and createdBy into a TaskSummary, which AWS does not carry, as well as omitting updatedBy. AWS's TaskSummary for these steps is {taskId, runStatus, failureRetryCount, parameters, updatedBy}; there is no createdAt/createdBy on it. Why: a client comparing or hashing task summaries sees members AWS never sends, and strict deserializers reject unknown members. Fix: ListTasks' summary serializer - emit only the modeled TaskSummary members. Traces: deadline-job-step-task-reads#task#7.

Cause 5 of 8: GetTask omits updatedAt and updatedBy. Traces: deadline-job-step-task-reads#task#8 (also task#9).

Cause 6 of 8: a ListWorkers summary is wrong in both directions - it adds `log` (a LogConfiguration), createdAt and createdBy, and drops arn, updatedBy and hostProperties. AWS's WorkerSummary for a registered worker is {workerId, farmId, fleetId, status, updatedBy, hostProperties, arn}; the worker's log configuration is reported by the worker-facing operations, not by the ListWorkers summary. Why: a client enumerating a fleet's workers gets no ARN and no updatedBy, and sees a log block AWS never sends in that shape. Fix: ListWorkers' summary serializer. Traces: deadline-customer-managed-worker-registration-lifecycle#task#12.

Cause 7 of 8: GetWorker omits hostProperties for a worker registered WITHOUT host properties. AWS returns hostProperties as an EMPTY OBJECT ({}) there, not an absent member, because HostPropertiesResponse is present-but-empty once the worker exists. Emulator: the key is absent. Why: a client that dereferences hostProperties.ipAddresses on every worker crashes on the one that has none, instead of reading an empty structure. Fix: GetWorker's output assembly - serialize an empty hostProperties rather than eliding it. Traces: deadline-customer-managed-worker-registration-lifecycle#task#10 (also three steps of deadline-worker-batch-get-job-entity).

Cause 8 of 8: the same empty-hostProperties elision inside ListWorkers' summary, together with the missing arn. Traces: deadline-customer-managed-worker-registration-lifecycle#task#17.

## Evidence
Cause 1 - deadline-job-step-listing#task#5 (ListSteps, 200 vs 200): $.steps[0].lifecycleStatus expected 'UPDATE_SUCCEEDED', got 'CREATE_COMPLETE'; $.steps[0].updatedAt missing; $.steps[0].updatedBy expected 'deadline.amazonaws.com', got None; $.steps[0].lifecycleStatusMessage expected 'Tasks updated to NOT_COMPATIBLE: 1. Tasks failed to update: 0. Tasks skipped: 0.', got None; the eleven taskRunStatusCounts keys also missing.
Cause 2 - ...#task#6: the identical set under $.steps[name="light"] and $.steps[name="comp"].
Cause 3 - deadline-job-step-task-reads#task#6 (ListTasks): $.tasks[0].updatedAt missing; $.tasks[0].updatedBy expected 'deadline.amazonaws.com', got None.
Cause 4 - ...#task#7 (ListTasks): expected tasks[i] == {'taskId': ..., 'runStatus': 'NOT_COMPATIBLE', 'failureRetryCount': 0, 'parameters': {'Frame': {'int': ...}}, 'updatedBy': 'deadline.amazonaws.com'}; got {'taskId': ..., 'createdAt': ..., 'createdBy': 'arn:aws:iam::...:user/emulator', 'runStatus': 'NOT_COMPATIBLE', 'failureRetryCount': 0, 'parameters': {...}} - updatedBy absent, createdAt/createdBy extra (reported as both missing and extra for tasks[0] and tasks[1]).
Cause 5 - ...#task#8 (GetTask): $.updatedAt missing; $.updatedBy expected 'deadline.amazonaws.com', got None.
Cause 6 - deadline-customer-managed-worker-registration-lifecycle#task#12 (ListWorkers): expected workers[i] == {'workerId','farmId','fleetId','status','updatedBy','hostProperties','arn'}; got {'farmId','fleetId','workerId','hostProperties','status','log': {'logDriver': 'awslogs', 'options': {...}, 'parameters': {}}, 'createdAt','createdBy'} - arn and updatedBy absent, log/createdAt/createdBy extra, and hostProperties absent for the worker that has none.
Cause 7 - ...#task#10 (GetWorker): $.hostProperties missing (expected {}, got None); $.arn missing.
Cause 8 - ...#task#17 (ListWorkers): $.workers[0].hostProperties missing (expected {}, got None); $.workers[0].arn missing.
All eight matched on status (200).

## Steps to Reproduce
Boot the emulator and replay the listed fixtures.
Causes 1-2: CreateFarm+CreateQueue+CreateJob from a one- and a two-step template, let the service reconcile the steps, then ListSteps - lifecycleStatus is still CREATE_COMPLETE with no updatedAt/updatedBy/lifecycleStatusMessage.
Causes 3-5: ListSteps to get a stepId, then ListTasks and GetTask - updatedAt/updatedBy absent, and ListTasks additionally returns createdAt/createdBy.
Causes 6-8: CreateFarm+CreateFleet, CreateWorker once WITH hostProperties and once WITHOUT, then GetWorker and ListWorkers - hostProperties is absent instead of {} for the second worker, arn and updatedBy are absent, and the summary carries log/createdAt/createdBy.
