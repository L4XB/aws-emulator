Issue-Severity: HIGH
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# databrew: StartJobRun never refuses a second start with ConflictException — a run reaches a terminal state before StartJobRun answers, so no run is ever in flight for a client

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
One root cause, grounded in three failing checks.

Cause 1 of 1: StartJobRun admits a second run of a job whose first run has not been observed to end, instead of refusing it ConflictException "Job is already running."
Failing check ids: databrew.start-job-run-rejects-second-run-while-first-is-active, databrew.start-job-run-while-its-run-is-in-flight-rejected, databrew.start-job-run-while-run-active-rejected

AWS: Smithy (com-amazonaws-databrew-awsgluedatabrew) models StartJobRun as POST /jobs/{Name}/startJobRun, 200 with required RunId (JobRunId, len 1..255), errors ConflictException (HTTP 409, doc "Updating or deleting a resource can cause an inconsistent state."), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ValidationException (400). A DataBrew job runs at most ONE run at a time: while a run of the job is in a non-terminal JobRunState (STARTING, RUNNING, STOPPING) a further StartJobRun on that job is refused HTTP 409, error code ConflictException, message "Job is already running." — a sentence with NO variable part: it echoes neither the job name nor the run id (the emulator's own state.rs records exactly this wording in JOB_ALREADY_RUNNING_MESSAGE). The refusal records nothing: the job still has only the run it had, and the next start after that run reaches a terminal state (SUCCEEDED, FAILED, TIMEOUT, STOPPED) is admitted and mints a new RunId. Because a real run takes time, the window in which the job is busy is observable to the client that just started it: the StartJobRun that returns the RunId returns while the run is still STARTING/RUNNING.

Emulator: the second StartJobRun is ACCEPTED. It answers HTTP 200 with a fresh RunId (replay: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'RunId': 'db_<64 hex>'}) where AWS answers 409 / ConflictException / "Job is already running.". The conflict check itself is present and correctly worded — services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs refuses when state.rs's run_in_flight(name, now) finds a non-terminal run — but it is unreachable in practice: the same handler PERFORMS the run's work inline (crate::state::job_execution::perform(...).await) and then records the terminal outcome with run.finish(...) BEFORE it returns the RunId. So the moment the first StartJobRun answers, that run is already SUCCEEDED/FAILED/TIMEOUT, run_in_flight returns None, and every subsequent start is admitted. There is no client-observable interval in which a job has a run in flight, which also makes the job's one-run-at-a-time invariant unobservable in either direction.

Why: the whole negative class disappears. A client that starts a job, catches ConflictException and backs off (the documented way to serialise runs — the checks themselves implement exactly that retry loop around code == "ConflictException") never sees the refusal, so instead of one run per job the emulator records N runs: after the refused start the checks assert ListJobRuns reports exactly the one run id, and the emulator reports two. Schedulers and idempotency guards built on the 409 silently double-run jobs, duplicate profile/recipe output objects under the same output location, and any test asserting the busy refusal passes against AWS and fails against the emulator. Conversely a client that polls DescribeJobRun expecting to watch STARTING -> RUNNING -> SUCCEEDED only ever sees the terminal state.

Fix: the StartJobRun handler (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs) must leave the admitted run in a non-terminal state when it answers, so that the job's single-run-at-a-time rule is decidable by a client — i.e. the run's work and its terminal transition must not both complete on the request path ahead of the response, and the in-flight window must be derived from the run record (state.rs's JobRunRecord::advance_to / run_in_flight) rather than collapsed to zero. With that window restored the existing refusal path (ConflictException with JOB_ALREADY_RUNNING_MESSAGE, HTTP 409, minting and recording nothing) is the correct behaviour and needs no change.

Traces: databrew.start-job-run-rejects-second-run-while-first-is-active (second start returned RunId db_85b3a0be…, expected ConflictException), databrew.start-job-run-while-its-run-is-in-flight-rejected (second start returned RunId db_b4cb1086…), databrew.start-job-run-while-run-active-rejected (second start returned RunId db_621c0125…). The run ids and timestamps are per-run values, not part of the requirement.

## Evidence
Suite: 15/26 passed. Per-service: databrew 15/19 (79%), 4 failed (one of them OWNED by an existing ListJobRuns-wording issue and skipped here).

databrew.start-job-run-rejects-second-run-while-first-is-active [mismatch]:
  first = StartJobRun(Name=<job>) -> 200, RunId ok (1..255 chars)
  then  StartJobRun(Name=<job>) while that run should still be active
  Expected (AWS): HTTP 409, ("ConflictException", "Job is already running.")  — the check's _BUSY tuple
  Actual (emulator): HTTP 200 — AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '79', ...}}, 'RunId': 'db_85b3a0be43f16576d7c32279ddd33495d1f90c18926f7703e356a3c477a208f7'}

databrew.start-job-run-while-its-run-is-in-flight-rejected [mismatch]:
  assert got == ("ConflictException", "Job is already running.")
  Actual: AssertionError: expected a refusal, but the call was accepted: {... 'HTTPStatusCode': 200 ..., 'RunId': 'db_b4cb10868629fc2bc0365e87cd81cd3f76c1327357794412752b7636ded44d9e'}
  (the check then asserts ListJobRuns reports only the first run id — unreachable because the second run was recorded)

databrew.start-job-run-while-run-active-rejected [mismatch]:
  assert got == ("ConflictException", "Job is already running.")
  Actual: AssertionError: the call was expected to be refused but returned {... 'HTTPStatusCode': 200 ..., 'RunId': 'db_621c0125abb144c233bf41f2395c0ec260b601f76ee0b7a1361e7d58b175c8a5'}

Message anatomy: fixed text "Job is already running." in full — this error has no variable part (no job name, no run id). Error code ConflictException, HTTP 409 (Smithy: StartJobRun errors include ConflictException @httpError 409).

Code grounding: services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs lines 205-214 refuse on store.run_in_flight(&input.name, started_on); lines 232-265 perform the run and call run.finish(result.outcome, finished) before Ok(StartJobRunOutput { run_id }) at line 267. services/service-com-amazonaws-databrew-awsgluedatabrew/src/state.rs line 693 defines JOB_ALREADY_RUNNING_MESSAGE = "Job is already running."; lines 1237-1251 define run_in_flight over TERMINAL_RUN_STATES (line 702).

## Steps to Reproduce
1. Create an S3 bucket, upload a small CSV, create an IAM role DataBrew can assume over it.
2. databrew.CreateDataset(Name=<ds>, Input.S3InputDefinition={Bucket:<b>, Key:<k>}) and databrew.CreateProfileJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, OutputLocation={Bucket:<b>, Key:<prefix>}) (a recipe job reproduces it identically).
3. first = databrew.StartJobRun(Name=<job>)["RunId"]  -> 200.
4. Immediately call databrew.StartJobRun(Name=<job>) again, without waiting and without stopping the first run.
   Expected: HTTP 409, Error.Code "ConflictException", Error.Message "Job is already running."
   Actual: HTTP 200 with a second, different RunId.
5. databrew.ListJobRuns(Name=<job>) (all pages): AWS reports exactly one run id (the one from step 3); the emulator reports two.
