Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-job-create-get-and-batch-get
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-job-create-get-and-batch-get deadline-job-listing-parameters-and-template-copy deadline-job-step-listing deadline-job-step-read-after-no-fleet-settles deadline-job-step-update-and-graph-reads deadline-queue-job-parameters-storage-profile-and-batch-updates deadline-task-and-job-batch-updates
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetJob|2xx->2xx|$.description
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].arn
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].description
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].lifecycleStatusMessage
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.ASSIGNED
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.CANCELED
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.FAILED
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.INTERRUPTING
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.NOT_COMPATIBLE
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.PENDING
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.READY
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.RUNNING
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.SCHEDULED
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.STARTING
Issue-Key: deadline|BatchGetJob|2xx->2xx|$.jobs[*].taskRunStatusCounts.SUCCEEDED
Issue-Key: deadline|GetJob|2xx->2xx|$.createdAt
Issue-Key: deadline|GetJob|2xx->2xx|$.parameters
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].arn
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].createdAt
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.ASSIGNED
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.CANCELED
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.FAILED
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.INTERRUPTING
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.PENDING
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.READY
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.RUNNING
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.SCHEDULED
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.STARTING
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.SUCCEEDED
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].taskRunStatusCounts.SUSPENDED
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].updatedAt
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].updatedBy
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.ASSIGNED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.CANCELED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.FAILED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.INTERRUPTING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.NOT_COMPATIBLE
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.PENDING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.RUNNING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.SCHEDULED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.STARTING
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.SUCCEEDED
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.SUSPENDED
Issue-Key: deadline|ListJobs|2xx->2xx|$.jobs[*].lifecycleStatusMessage
Issue-Key: deadline|ListSteps|2xx->2xx|$.steps[*].taskRunStatusCounts.READY
Issue-Related: 20261209T202154Z-deadline-update-operations-never-persist-new-values-or.md
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline job and step reads omit taskRunStatusCounts and report the wrong lifecycleStatusMessage

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJob

## Description
Ten failing clusters share two root causes in the job/step read path: the taskRunStatusCounts map is not fully populated, and lifecycleStatusMessage carries the emulator's own prose instead of AWS's. Several clusters also drop description, parameters and updatedBy. All ten must be closed.

SHARED REQUIREMENT A - taskRunStatusCounts is a complete, zero-filled histogram.
AWS: Smithy com.amazonaws.deadline#TaskRunStatusCounts is map<TaskRunStatus, Integer>, returned by GetJob, BatchGetJob, ListJobs and inside StepSummary. AWS returns an entry for EVERY member of the TaskRunStatus enum the job/step can be in - PENDING, READY, RUNNING, ASSIGNED, STARTING, SCHEDULED, INTERRUPTING, SUSPENDED, CANCELED, FAILED, SUCCEEDED, NOT_COMPATIBLE - with 0 for the statuses no task currently holds, so the counts always sum to the task count. The key set is the enum, not whatever is non-zero.
Emulator: emits only the non-zero entries (often just one), so every other status key is absent.
Why: a client that reads taskRunStatusCounts['FAILED'] or sums the map to get a task total gets a KeyError or a wrong total; a progress UI driven off the histogram shows gaps rather than zeros.
Fix: the taskRunStatusCounts serializer in the job and step read handlers - project the stored per-status tally over the full TaskRunStatus enum, defaulting to 0.

SHARED REQUIREMENT B - lifecycleStatusMessage is AWS's message for the transition that produced the current lifecycleStatus.
AWS: lifecycleStatusMessage is a required member of GetJob's output. Its text is AWS's, per transition: after a successful create it is 'Job creation completed successfully'; after a batch task-status update it is 'Tasks updated to <TARGET_STATUS>: <n>. Tasks failed to update: <n>. Tasks skipped: <n>.' (fixed text 'Tasks updated to ', ': ', '. Tasks failed to update: ', '. Tasks skipped: ', '.'; the status name and the three counts come from the update and the job's state); after a priority update it is 'Updated priority to <priority>' (fixed text 'Updated priority to ', value from the request); for a job no fleet can run, AWS's own NOT_COMPATIBLE reconciliation message. StepSummary carries the same member for step-level updates.
Emulator: returns its own invented prose - 'The job was created and is ready to be scheduled.', "The job can't be scheduled because no fleet associated with its queue can run it.", 'The job was updated.' - for every one of those transitions, and omits lifecycleStatusMessage entirely from step summaries.
Why: the message is the only human-readable account of what the service last did to the job; a client surfacing it shows text no AWS console or SDK ever produces, and the per-status task tallies the message carries (updated/failed/skipped) are lost.
Fix: the job/step lifecycle transition that records the message (job and step state) plus the GetJob/BatchGetJob/ListJobs/ListSteps output assembly.

Cause 1 of 10: GetJob - counts incomplete, lifecycleStatusMessage wrong, and description (modeled JobDescription, supplied at CreateJob) omitted. Traces: deadline-job-create-get-and-batch-get#task#5.
Cause 2 of 10: BatchGetJob - the same three on jobs[0]. Traces: deadline-job-create-get-and-batch-get#task#7.
Cause 3 of 10: GetJob - counts incomplete, updatedBy (expected the service principal 'deadline.amazonaws.com' for a service-driven reconciliation) omitted, and `parameters` (the modeled JobParameters map supplied at CreateJob) omitted. Traces: deadline-job-listing-parameters-and-template-copy#task#5.
Cause 4 of 10: ListJobs - the same on jobs[0]. Traces: deadline-job-listing-parameters-and-template-copy#task#6.
Cause 5 of 10: GetJob after a batch cancel - counts incomplete, updatedBy omitted, and lifecycleStatusMessage must be the 'Tasks updated to CANCELED: ...' form. Traces: deadline-job-step-listing#task#4.
Cause 6 of 10: GetJob on a settled job - counts incomplete, updatedBy omitted. Traces: deadline-job-step-read-after-no-fleet-settles#task#4.
Cause 7 of 10: GetJob - counts incomplete, lifecycleStatusMessage wrong. Traces: deadline-job-step-update-and-graph-reads#task#9.
Cause 8 of 10: ListSteps - steps[0].taskRunStatusCounts incomplete. Traces: deadline-job-step-update-and-graph-reads#task#10.
Cause 9 of 10: ListJobs - counts incomplete, updatedBy omitted, lifecycleStatusMessage wrong. Traces: deadline-queue-job-parameters-storage-profile-and-batch-updates#task#7.
Cause 10 of 10: ListSteps - steps[0].taskRunStatusCounts incomplete. Traces: deadline-task-and-job-batch-updates#setup#5.

## Evidence
Cause 1 - deadline-job-create-get-and-batch-get#task#5 (GetJob, 200 vs 200): $.lifecycleStatusMessage expected 'Job creation completed successfully', got 'The job was created and is ready to be scheduled.'; $.taskRunStatusCounts.{PENDING,READY,RUNNING,ASSIGNED,STARTING,SCHEDULED,INTERRUPTING,CANCELED,FAILED,SUCCEEDED,NOT_COMPATIBLE} all missing (each expected 0); $.description expected 'renders one frame', got None; $.arn missing.
Cause 2 - ...#task#7 (BatchGetJob): the same keys missing/mismatched under $.jobs[0].
Cause 3 - deadline-job-listing-parameters-and-template-copy#task#5 (GetJob): $.updatedBy expected 'deadline.amazonaws.com', got None; all twelve $.taskRunStatusCounts.* missing; $.parameters expected {'Greeting': {'string': 'hello'}, 'FrameCount': {'int': '2'}}, got None.
Cause 4 - ...#task#6 (ListJobs): same under $.jobs[0].
Cause 5 - deadline-job-step-listing#task#4 (GetJob): $.lifecycleStatusMessage expected 'Tasks updated to CANCELED: 0. Tasks failed to update: 0. Tasks skipped: 2.', got "The job can't be scheduled because no fleet associated with its queue can run it."; $.updatedBy missing; all thirteen count keys missing.
Cause 6 - deadline-job-step-read-after-no-fleet-settles#task#4 (GetJob): $.updatedBy missing; twelve count keys missing.
Cause 7 - deadline-job-step-update-and-graph-reads#task#9 (GetJob): $.lifecycleStatusMessage expected 'Job creation completed successfully', got 'The job was created and is ready to be scheduled.'; twelve count keys missing.
Cause 8 - ...#task#10 (ListSteps): $.steps[0].taskRunStatusCounts.* (eleven keys) missing.
Cause 9 - deadline-queue-job-parameters-storage-profile-and-batch-updates#task#7 (ListJobs): $.jobs[0].lifecycleStatusMessage expected 'Tasks updated to CANCELED: 0. Tasks failed to update: 0. Tasks skipped: 1.', got the no-fleet prose; $.jobs[0].updatedBy missing; twelve count keys missing.
Cause 10 - deadline-task-and-job-batch-updates#setup#5 (ListSteps): $.steps[0].taskRunStatusCounts.* (eleven keys) missing.
Every one of these responses matched on status (200).

## Steps to Reproduce
Boot the emulator and replay the listed fixtures. Minimal path for A: CreateFarm -> CreateQueue -> CreateJob with a one-step/one-task template -> GetJob and BatchGetJob and ListJobs and ListSteps; taskRunStatusCounts carries only the non-zero status instead of a zero-filled entry for every TaskRunStatus value.
For B: read lifecycleStatusMessage right after CreateJob (expected 'Job creation completed successfully'), after a BatchUpdateTask cancel (expected 'Tasks updated to CANCELED: <n>. Tasks failed to update: <n>. Tasks skipped: <n>.') and after a priority update (expected 'Updated priority to <priority>').
Also: CreateJob with description and parameters, then GetJob - both members are absent from the reply.
