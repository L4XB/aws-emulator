Issue-Severity: HIGH
Issue-Gap-Class: event-propagation
Issue-Commit: d0ed80f6e5c73be4a30c840103fe15a9963d396d

# A clock-materialised TIMED_OUT never settles the job's retry/abort rollout, although a device-reported failure does

_Filed: 2026-12-08T02:55:11Z_
_Operation: UpdateJobExecution | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `d0ed80f6e5c73be4a30c840103fe15a9963d396d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateJobExecution` is the one call this emulator routes the job-rollout settlement through: when a device reports a terminal FAILURE it calls `service_common::iot_job_rollout::settle_failed_execution_of(...)`, which applies the job's `jobExecutionsRetryConfig` (hand the device a further attempt) and its `abortConfig` (cancel the job and the executions still queued on other devices), and then announces the requeued work on the device's `notify-next` topic.

TIMED_OUT is one of the three terminal FAILURE statuses the shared rollout module declares, and the only one this plane reaches WITHOUT a device report: every handler of this crate first materialises the transition the clock already made due (`state.time_out_due_executions(&input.thing_name, now)`), which rewrites a record's status to `TIMED_OUT`. On that path nothing is settled:

* in `UpdateJobExecution` the materialised execution is terminal, so the handler returns 409 `InvalidStateTransitionException` at the `record.is_terminal()` branch and never reaches the `reached_failure` / `settle_failed_execution_of` block further down the same function;
* `DescribeJobExecution`, `GetPendingJobExecutions` and `StartNextPendingJobExecution` call the same materialiser and never reach the rollout module at all.

So the SAME terminal status settles the rollout when the device reports it by hand (`status=TIMED_OUT` is a value `JobExecutionStatus` declares and the transition guard admits) and settles nothing when the service's own timer produces it. A job whose retry criteria name `TIMED_OUT` (or `ALL`) never hands the device another attempt after its step/in-progress timer expires, and an abort criterion naming `TIMED_OUT` (or `ALL`) never cancels the job or the sibling executions queued on other devices — the timeout is recorded on the one record and its documented consequences are dropped. This is not a missing feature: the helper exists, is already called from this very handler for the other two failure statuses, and the rollout module names `UpdateJobExecution` as the caller that owns it.

## Evidence

The rule, stated in the shared module this handler calls — services/common/src/iot_job_rollout.rs:29-32: "[`settle_failed_execution`] is the ONE place both rules live, so every caller that moves an execution to a terminal failure settles the rollout the same way. It is reached from the API call a client makes to report an execution (`iot-jobs-data`: `UpdateJobExecution`), whose caller this emulator verifies".

TIMED_OUT is such a terminal failure — services/common/src/iot_job_rollout.rs:77-88: "The three terminal statuses that are a FAILURE of a job execution, which are exactly the values `JobExecutionFailureType` names beside `ALL`. pub const FAILURE_STATUSES: [&str; 3] = [STATUS_FAILED, STATUS_REJECTED, STATUS_TIMED_OUT];" and "pub fn is_failure_status(status: &str) -> bool { FAILURE_STATUSES.contains(&status) }"; and both criteria kinds are defined over it — services/common/src/iot_job_rollout.rs:64-70: "`failureType` for an execution whose own timer reached it — a value of both enums. pub const FAILURE_TYPE_TIMED_OUT: &str = STATUS_TIMED_OUT;" / "for abort criteria that is FAILED, REJECTED and TIMED_OUT (`JobExecutionFailureType`), and for retry criteria FAILED and TIMED_OUT (`RetryableFailureType`, which declares no `REJECTED`)".

The side of the handler that DOES settle — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/ops/update_job_execution.rs:470-501: "let reached_failure = ::service_common::iot_job_rollout::is_failure_status(&record.status);" ... "if reached_failure { let settled = ::service_common::iot_job_rollout::settle_failed_execution_of(&*self.engine, &job_id, &thing_name, Some(execution_number), now,);".

The side that does NOT — same file:308-314: "// A timer the job or the device armed moves an execution to `TIMED_OUT` by itself, so the transitions the clock has already made due are recorded before the execution is looked up ... state.time_out_due_executions(&input.thing_name, now);" followed by the early return at :377-392: "if record.is_terminal() { return Err(UpdateJobExecutionErrorModeled::InvalidStateTransitionException(..." — the settlement block at :494 is never reached. The write itself is services/common/src/iot_job_executions.rs:1369-1379 (`time_out_due_executions` -> `record.time_out_if_due(now)`, which sets `self.status = STATUS_TIMED_OUT.to_string()` at :782).

The other three handlers materialise the same transition and reach no settlement: describe_job_execution.rs:221, get_pending_job_executions.rs:177, start_next_pending_job_execution.rs:229 — grep for `settle_failed_execution_of` in this crate matches only update_job_execution.rs:495.

Test coverage: tests/all/clock_driven_timeout_is_materialised.rs and tests/all/update_after_a_passed_deadline.rs pin that the TIMED_OUT status is materialised and that the late report is refused 409; neither asserts anything about the job's retry/abort criteria, so the settlement gap is unpinned.

## Steps to Reproduce

1. Create a job (iot CreateJob) targeting one thing with `jobExecutionsRetryConfig={"criteriaList":[{"failureType":"TIMED_OUT","numberOfRetries":1}]}` so the execution is QUEUED for the thing.
2. PUT /things/{thingName}/jobs/$next with `stepTimeoutInMinutes: 1` — the execution goes IN_PROGRESS with a step deadline one minute out.
3. Let the deadline pass (or drive the clock past it), then call GET /things/{thingName}/jobs/{jobId} or POST /things/{thingName}/jobs/{jobId}: `time_out_due_executions` records TIMED_OUT, and the update is refused 409 InvalidStateTransitionException.
4. Observe that no further attempt is enqueued: GET /things/{thingName}/jobs reports empty `queuedJobs`/`inProgressJobs`, and the thing holds no second execution record — whereas reporting `status=FAILED` (or `status=TIMED_OUT`) by hand on the same job does requeue, because that path runs `settle_failed_execution_of`.
5. Repeat with two targeted things and `abortConfig={"criteriaList":[{"failureType":"TIMED_OUT","action":"CANCEL","thresholdPercentage":50.0,"minNumberOfExecutedThings":1}]}`: after the first thing's timer expires, the job is never cancelled and the sibling execution stays QUEUED.
