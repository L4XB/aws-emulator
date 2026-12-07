Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op|_until_terminal#30|AssertionError|raise AssertionError(
Issue-Commit: a6b9e3561b003b1253b8c2299f4ce57963439038

# databrew: a profile job's run is never observed past STARTING — DescribeJobRun reports no terminal state inside the check's polling window, so the profile artifact and its statistics are never served

> _Note: this issue was identified against the code base at commit `a6b9e3561b003b1253b8c2299f4ce57963439038`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobRun

## Description
Cause 1 of 1: a profile job run started with StartJobRun is still reported as State='STARTING' on the only DescribeJobRun the check was able to make, and the run's progression to a terminal state (and therefore the profile JSON document and its column statistics) is never observable to the client within the time the check had.

AWS: StartJobRun "Runs a DataBrew job" and answers a RunId; the run then advances on its own through the modelled JobRunState values (Smithy: enum JobRunState = STARTING, RUNNING, STOPPING, STOPPED, SUCCEEDED, FAILED, TIMEOUT) and a poll of DescribeJobRun(Name, RunId) reports a terminal state within seconds-to-minutes for a four-row CSV, with DescribeJobRunResponse$State='SUCCEEDED', $RunId echoing the started id, $JobName/$DatasetName naming the job and its dataset, $CompletedOn set ("The date and time when the job completed processing") and $Outputs carrying the one output artifact ("One or more output artifacts from a job run") whose Location names the job's bucket and a .json key under the configured output prefix. The written document is then readable from Amazon S3 and its statistics describe the input rows.

Emulator: the single DescribeJobRun the check made immediately after StartJobRun answered State='STARTING', and the check had no time budget left to poll again, so the run was never observed to leave STARTING. Replay detail: `AssertionError: run of sim2real-behav-dbprofile-job-96fcd01209ff still 'STARTING' after 0s` — the poll helper's own window had already collapsed to 0s (it is the check's remaining wall clock minus a 60 s reserve), i.e. the calls preceding the poll loop consumed the whole check. Consequence: every assertion past the poll — the SUCCEEDED state, the single Outputs entry in the job's bucket, the .json key under 'profiles/', the profile document's jobName/jobRunId/sampleSize/duplicateRowsCount, the per-column type/min/max/sum/missingValuesCount/distinctValuesCount/uniqueValuesCount, and the "StopJobRun on a finished run is a no-op that does not move CompletedOn" and "StopJobRun echoes an unknown run id and adds no run" behaviours — was never reached, so none of that surface is demonstrated by this emulator.

Hypothesis (neither the model nor the recording states this; it is read off the checkout): the run's STARTING -> RUNNING -> terminal transitions are revealed only lazily, when a later read falls due (services/service-com-amazonaws-databrew-awsgluedatabrew/src/state.rs, JobRunRecord::advance_to; spans RUN_RUNNING_DUE_AFTER = 300 ms, RUN_TERMINAL_DUE_AFTER = 600 ms), so a terminal state requires a SECOND describe; and StartJobRun performs the whole run synchronously on the request path before it answers (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs: the dataset read, the profiling and the S3 write are awaited before the RunId is returned), which puts the entire run's latency, plus the latency of the preceding setup calls (CreateBucket/PutObject, CreateRole/PutRolePolicy, CreateDataset, and CreateProfileJob through the client's trust-propagation retry loop, which sleeps on each 'is not a trusted entity'/AccessDeniedException refusal), inside the client's request. A client whose per-attempt budget is spent before it can poll therefore sees only the first non-terminal state.

Why: a client that starts a profile job and polls DescribeJobRun to decide the job is done — the normal DataBrew data-plane pattern, and what every SDK waiter does — never observes SUCCEEDED here, so it never learns where the profile document was written and never reads the statistics. The run's whole purpose (the artifact in S3 and the reported Outputs) is unreachable, and a StopJobRun issued against what the client believes is a still-running run is sent against a run the emulator may already have completed.

Fix: the run's lifecycle in the DataBrew state (JobRunRecord's clock-driven advance) together with StartJobRun's handler — a start should admit the run and answer promptly rather than awaiting the whole run, and DescribeJobRun/ListJobRuns should report a terminal state within a bound a polling client can meet, without requiring a second read to reveal a transition that already fell due.

Traces: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op.

## Evidence
Expected (AWS): after StartJobRun(Name=<profile job>) returns a RunId, polling DescribeJobRun(Name=<job>, RunId=<id>) reaches State='SUCCEEDED' with RunId=<id>, JobName=<job>, DatasetName=<dataset>, CompletedOn set and exactly one Outputs entry whose Location.Bucket is the job's bucket and whose Location.Key is a .json object under the job's output prefix; GetObject of that key returns the profile document (jobName, jobRunId, sampleSize, duplicateRowsCount, per-column statistics).

Actual (emulator, replay of databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op): the first DescribeJobRun after StartJobRun answered State='STARTING' and the check's polling window was already exhausted —
  File "check_databrew_profile_job_run_statistics_land_in_s3_and_stop_after_finish_is_a_no_op.py", line 182, in run
    finished = _until_terminal(ctx, db, job, run_id, _RUN_BUDGET_S)
  AssertionError: run of sim2real-behav-dbprofile-job-96fcd01209ff still 'STARTING' after 0s
(the job name in that line is this run's generated name — only the state 'STARTING' and the absence of any terminal state are the requirement at issue). No terminal state, no Outputs entry and no profile object were ever served, so none of the statistics assertions were exercised.

Checkout references for the hypothesis: services/service-com-amazonaws-databrew-awsgluedatabrew/src/state.rs lines 644-662 (RUN_RUNNING_DUE_AFTER / RUN_TERMINAL_DUE_AFTER) and 1909-1927 (JobRunRecord::advance_to, invoked only from a read); services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs lines 210-224 (the run is performed and awaited before the RunId is answered).

## Steps to Reproduce
1. CreateBucket, then PutObject a 4-row CSV at incoming/inventory.csv (columns sku,qty,colour with one empty qty and one empty colour cell).
2. CreateRole trusting databrew.amazonaws.com and PutRolePolicy granting s3 read/write on that bucket.
3. databrew CreateDataset(Name=<ds>, Format='CSV', FormatOptions={Csv:{Delimiter:',',HeaderRow:true}}, Input={S3InputDefinition:{Bucket:<bucket>,Key:'incoming/inventory.csv'}}).
4. databrew CreateProfileJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, LogSubscription='DISABLE', OutputLocation={Bucket:<bucket>,Key:'profiles/'}).
5. run_id = databrew StartJobRun(Name=<job>)['RunId'].
6. Poll databrew DescribeJobRun(Name=<job>, RunId=run_id) and observe when State first becomes one of SUCCEEDED/FAILED/TIMEOUT/STOPPED, and whether Outputs/CompletedOn are then populated. Observed: the state is 'STARTING' on the first read and no terminal state is reached inside the client's polling window; expected: a terminal 'SUCCEEDED' with one Outputs entry pointing at a .json object under 'profiles/', readable with GetObject.
7. Replay databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op to confirm.
