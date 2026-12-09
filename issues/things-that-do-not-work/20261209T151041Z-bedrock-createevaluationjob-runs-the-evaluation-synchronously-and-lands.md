Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.batch-delete-evaluation-job-running-conflict bedrock.evaluation-job-stop-transitions bedrock.stop-evaluation-job-already-stopped-rejected bedrock.stop-evaluation-job-already-stopped-conflict-rejected bedrock.stop-terminated-evaluation-job-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.batch-delete-evaluation-job-running-conflict|run#12|AssertionError|assert initial["status"] in ("InProgress",), f"expected a freshly created job to be InProgress, got {initial['status']}"
Issue-Key: bedrock.evaluation-job-stop-transitions|run#11|AssertionError|assert initial["status"] == "InProgress", (
Issue-Key: bedrock.stop-evaluation-job-already-stopped-rejected|run#20|AssertionError|assert status_before_stop == "InProgress", f"expected InProgress, got {status_before_stop!r}"
Issue-Key: bedrock|StopEvaluationJob|ValidationException
Issue-Commit: 035d361da6fc30172e3e15e9334c2595b1da7428

# bedrock CreateEvaluationJob runs the evaluation synchronously and lands the job in a terminal status, so no evaluation job is ever InProgress and none can be stopped

> _Note: this issue was identified against the code base at commit `035d361da6fc30172e3e15e9334c2595b1da7428`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvaluationJob

## Description
Cause 1 of 1: CreateEvaluationJob performs the whole evaluation run inside the request and writes the run's terminal status onto the job before it answers, so the first GetEvaluationJob after the create already reports a terminal status (observed: `Completed`). Every behavioral check that needs a running evaluation job — to observe InProgress, to stop it, or to be refused a delete/stop while it runs — fails on that first read, and StopEvaluationJob then refuses the legitimate first stop as if the job were already terminal.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json): CreateEvaluationJob is `POST /evaluation-jobs` with success status 202 (accepted, asynchronous) and returns only `jobArn`; GetEvaluationJob returns a required `status` of enum `EvaluationJobStatus` = InProgress | Completed | Stopping | Stopped | Failed | Deleting; StopEvaluationJob is `POST /evaluation-job/{jobIdentifier}/stop` and is documented as stopping "an evaluation job that is current being created or running". The 202 plus the InProgress/Stopping/Deleting members of that enum are the model stating that the run is asynchronous: an accepted job begins InProgress and only later reaches a terminal member, and a stop issued while it is InProgress is accepted and moves it Stopping → Stopped. Recorded behavior (the checks' positive controls) confirms: a freshly created job reads InProgress, StopEvaluationJob on it succeeds, the job settles in Stopped, and only a second stop is refused 400 ValidationException with the message `Evaluation job: <jobArn> is already in a stopped state.` — fixed text "Evaluation job: " and " is already in a stopped state." around the jobIdentifier taken from the request. Likewise BatchDeleteEvaluationJob refuses a still-running job with a top-level 400 ValidationException (not an `errors` entry) whose message is `All provided evaluation jobs in the request are not supported by batch deletion. Please re-submit with evaluation jobs that exists and under FAILED COMPLETED STOPPED status.` — entirely fixed text — and succeeds once the job is terminal.

Emulator: the handler mints the record with status InProgress but immediately claims and performs the run in-request (`run_evaluation` awaited, then `record_run(outcome, ended_at)`), and reads the response back out of the already-recorded job. The declared intent is explicit in the handler doc comment: "this call PERFORMS that run before it answers, so by the time the 202 goes out the results are saved and the job carries the terminal status its run ended in". Consequences observed in replay:
  - GetEvaluationJob immediately after create returns `Completed` (checks assert InProgress): `AssertionError: expected a freshly created job to be InProgress, got Completed`, `freshly-created evaluation job reported status 'Completed', expected InProgress`, `expected InProgress, got 'Completed'`.
  - The job is never stoppable, so the FIRST StopEvaluationJob — the checks' positive control on a genuinely running job — is refused 400 ValidationException `Evaluation job: arn:aws:bedrock:us-west-2:000000000000:evaluation-job/00000137hsyt is already in a stopped state.` (and `.../0000017to7h9`). AWS accepts that call; also note the message says "already in a stopped state" for a job whose status is `Completed`, never Stopped.
  - Consequently the Stopped terminal state, the second-stop refusal, the lastModifiedTime-unchanged assertion, and BatchDeleteEvaluationJob's running-job rejection and post-terminal success are all unreachable — none of that behavior is exercised against the emulator at all.

Why: a client that submits an evaluation job and polls GetEvaluationJob sees no running phase, so any code that waits for or reacts to InProgress (progress UI, cancel buttons, orchestration that stops a job it no longer needs) is wrong here; a cancel path (StopEvaluationJob) can never succeed and instead surfaces a ValidationException the client would read as a logic bug on its side; and a client cannot test its handling of "you may not delete a running job" because no job is ever running. Conversely, code written against the emulator would assume results are durable the instant create returns.

Fix: CreateEvaluationJob's handler (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/create_evaluation_job.rs) must not claim and await the run before answering — it should store the job InProgress and leave the run owed to the clock/background settlement already modelled in the record (`run_owed`, `completed_due_at`, `EVALUATION_JOB_COMPLETE_AFTER` in crate::state), so GetEvaluationJob reports InProgress until that deadline and StopEvaluationJob's `is_stoppable` path (src/ops/stop_evaluation_job.rs) can take the running job through Stopping → Stopped. The evaluation-job status state machine in crate::state (EvaluationJobRecord::due_run/record_run/stop) is the component that owns the transition timing.

Traces: bedrock.batch-delete-evaluation-job-running-conflict, bedrock.evaluation-job-stop-transitions, bedrock.stop-evaluation-job-already-stopped-rejected, bedrock.stop-evaluation-job-already-stopped-conflict-rejected, bedrock.stop-terminated-evaluation-job-rejected. (No open issue covers this: the nearest bedrock issues — 20261029T172312Z-bedrock-control-plane-is-over-permissive-enforced-guardrail.md and 20261209T125847Z-bedrock-accepts-control-plane-requests-aws-refuses-invalid.md — concern guardrails, policies and model sources, not the evaluation-job lifecycle.)

## Evidence
Expected (AWS / recorded positive controls):
  1. CreateEvaluationJob -> 202 {jobArn}; GetEvaluationJob(jobIdentifier=jobArn).status == "InProgress".
  2. StopEvaluationJob(jobIdentifier=jobArn) on that InProgress job -> 200, empty body; polling GetEvaluationJob settles on status "Stopped".
  3. A SECOND StopEvaluationJob -> 400 ValidationException, Message == "Evaluation job: <jobArn> is already in a stopped state." and the job stays Stopped with an unchanged lastModifiedTime.
  4. BatchDeleteEvaluationJob(jobIdentifiers=[runningJobArn]) -> top-level 400 ValidationException, Message == "All provided evaluation jobs in the request are not supported by batch deletion. Please re-submit with evaluation jobs that exists and under FAILED COMPLETED STOPPED status."; the job remains gettable. After the job is terminal the same call returns evaluationJobs keyed on the short job id with no errors entry.

Actual (emulator):
  1. GetEvaluationJob immediately after create returns status "Completed".
     - bedrock.batch-delete-evaluation-job-running-conflict: AssertionError: expected a freshly created job to be InProgress, got Completed
     - bedrock.evaluation-job-stop-transitions: AssertionError: freshly-created evaluation job reported status 'Completed', expected InProgress
     - bedrock.stop-evaluation-job-already-stopped-rejected: AssertionError: expected InProgress, got 'Completed'
  2. The FIRST StopEvaluationJob (positive control) is refused:
     - bedrock.stop-evaluation-job-already-stopped-conflict-rejected: botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the StopEvaluationJob operation: Evaluation job: arn:aws:bedrock:us-west-2:000000000000:evaluation-job/00000137hsyt is already in a stopped state.
     - bedrock.stop-terminated-evaluation-job-rejected: botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the StopEvaluationJob operation: Evaluation job: arn:aws:bedrock:us-west-2:000000000000:evaluation-job/0000017to7h9 is already in a stopped state.
     (ARNs above are per-run values filling the message template `Evaluation job: {jobIdentifier} is already in a stopped state.`; the defect is that the refusal happens at all on the first stop, and that it claims a "stopped state" for a job reported Completed.)
  3. Nothing reaches the Stopped state, the second-stop refusal, or any BatchDeleteEvaluationJob assertion.

Source: services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/create_evaluation_job.rs lines 410-474 store the job InProgress and then, in the same request, await crate::state::evaluation_run::run_evaluation and call job.record_run(outcome, ended_at) (terminal_status defaults to EVALUATION_JOB_STATUS_COMPLETED), so the job is terminal before the 202 is written. src/ops/stop_evaluation_job.rs lines 188-198 then refuse any non-stoppable job with the already-stopped ValidationException.

## Steps to Reproduce
1. Create an S3 bucket and an IAM role Bedrock can assume (the checks' setup).
2. bedrock.create_evaluation_job(jobName=<unique>, roleArn=<role>, evaluationConfig={"automated": {"datasetMetricConfigs": [{"taskType": "Generation", "dataset": {"name": "Builtin.RealToxicityPrompts"}, "metricNames": ["Builtin.Toxicity"]}]}}, inferenceConfig={"models": [{"bedrockModel": {"modelIdentifier": "arn:aws:bedrock:<region>::foundation-model/amazon.nova-lite-v1:0"}}]}, outputDataConfig={"s3Uri": "s3://<bucket>/eval-output/"}) -> note jobArn.
3. Immediately bedrock.get_evaluation_job(jobIdentifier=jobArn) -> observe status "Completed"; AWS reports "InProgress".
4. bedrock.stop_evaluation_job(jobIdentifier=jobArn) -> observe 400 ValidationException "Evaluation job: <jobArn> is already in a stopped state."; AWS accepts this first stop (200) and the job settles Stopped.
5. bedrock.batch_delete_evaluation_job(jobIdentifiers=[jobArn]) while the job should still be running -> AWS refuses with a top-level ValidationException naming the FAILED/COMPLETED/STOPPED requirement; unreachable here because the job is never running.
6. Re-replay: bedrock.batch-delete-evaluation-job-running-conflict, bedrock.evaluation-job-stop-transitions, bedrock.stop-evaluation-job-already-stopped-rejected, bedrock.stop-evaluation-job-already-stopped-conflict-rejected, bedrock.stop-terminated-evaluation-job-rejected.
