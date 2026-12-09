Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.e2e-evaluation-job-runs-and-is-purged
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.e2e-evaluation-job-runs-and-is-purged|_poll_until#12|Timeout|time.sleep(interval_s)
Issue-Commit: f50306d1aa1422800e32982fb1d09abb098c9e5e

# bedrock: the automated evaluation-job lifecycle never converges inside a client's first poll — Completed, the S3 result objects and the batch-delete purge are never reached

> _Note: this issue was identified against the code base at commit `f50306d1aa1422800e32982fb1d09abb098c9e5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEvaluationJob

## Description
Cause 1 of 1: an automated evaluation job created with CreateEvaluationJob does not become observably terminal to a polling client, so none of the rest of its documented lifecycle (Completed, retrievable results under outputDataConfig.s3Uri, BatchDeleteEvaluationJob purge making GetEvaluationJob answer ResourceNotFoundException and dropping the job from ListEvaluationJobs) is ever exercised. Failing check: bedrock.e2e-evaluation-job-runs-and-is-purged.

AWS: Smithy (com.amazonaws.bedrock) — CreateEvaluationJob answers HTTP 202 with jobArn (EvaluationJobArn, ^arn:aws(-[^:]+)?:bedrock:<region>:<account>:evaluation-job/[a-z0-9]{12}$); GetEvaluationJob.status is @required EvaluationJobStatus, one of Completed | Deleting | Failed | InProgress | Stopped | Stopping, documented as "the status of the job"; EvaluationOutputDataConfig.s3Uri is "the Amazon S3 URI where the results of the evaluation job are saved", and the automated configuration's datasetMetricConfigs (taskType, dataset, metricNames) say what is run and scored; BatchDeleteEvaluationJob accepts a job in a terminal status, reports it Deleting and the account stops holding it (GetEvaluationJob then ResourceNotFoundException, HTTP 404). Recorded behavior only for the timing: AWS publishes no duration for an evaluation run, and AWS does report InProgress on a read taken immediately after the 202 — an emulator is free to compress the run, but a client that polls for the terminal status must reach it.

Emulator: the replayed check never reaches any of those assertions — it is killed by the suite's per-check budget ("Check timed out after 60.0s") while polling GetEvaluationJob for a terminal status (its predicate is status in Completed/Failed/Stopped). Nothing after the first poll in that check ran, so the S3 KeyCount>0 assertion, the batch-delete response and the purge polls were never asked of the emulator. Hypothesis (grounded in the checkout, not in the recording): the emulator stores the accepted job InProgress and owes its terminal status only EVALUATION_JOB_COMPLETE_AFTER = Duration::from_secs(3) later, materialised lazily by the next read (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/state/limits.rs; src/ops/create_evaluation_job.rs sets status = InProgress and completed_due_at = now + 3s; src/ops/get_evaluation_job.rs only settles what the clock already made due). The client's first read therefore lands inside that 3-second window, reports InProgress, and the client's next read falls outside the 60-second budget, so the job's convergence is never observed by anyone. A second possibility the replay cannot rule out is that the run task itself (src/state/evaluation_run.rs — dataset reads, one inference per record, result writes under the output prefix) does not finish, or is re-claimed and awaited inline by the reporting call (EvaluationJobRecord::overdue_run / run_evaluation), inside that budget.

Why: a client that submits an automated evaluation job and polls GetEvaluationJob for Completed before fetching results from its S3 prefix — the ordinary use of this API, and what the SDK waiters and the console do — never sees the job finish here, so it cannot read the evaluation results it asked for and cannot reach the delete/purge half of the lifecycle at all. The job's status is reported, but the state machine behind it never visibly advances for a caller.

Fix: the evaluation-job lifecycle and its run — the completion span and transition in src/state/limits.rs (EVALUATION_JOB_COMPLETE_AFTER) and src/state/resource_records.rs (EvaluationJobRecord::due_run/overdue_run/record_run), the run itself in src/state/evaluation_run.rs, and the settle-on-read in src/ops/get_evaluation_job.rs. An accepted job must reach its terminal status — with its result objects already written under outputDataConfig.s3Uri — fast enough that the FIRST GetEvaluationJob a client takes after the 202 (and in any case well inside one poll interval) reports it, instead of depending on a later poll arriving after the compressed span has elapsed; and the run must not be awaited inline by the reporting read.

Traces: bedrock.e2e-evaluation-job-runs-and-is-purged (mismatch, "Check timed out after 60.0s").

## Evidence
Expected (AWS, per the Smithy model cited above): CreateEvaluationJob → 202 + jobArn; polling GetEvaluationJob converges on status "Completed"; s3.ListObjectsV2 under the eval-output/ prefix returns KeyCount > 0; BatchDeleteEvaluationJob returns errors == [] and an evaluationJobs item whose jobIdentifier is the bare 12-character job id (the last ARN segment); GetEvaluationJob then fails with error code ResourceNotFoundException (HTTP 404) and the jobArn is absent from ListEvaluationJobs.jobSummaries.

Actual (emulator, replay of bedrock.e2e-evaluation-job-runs-and-is-purged): the check is terminated with "Check timed out after 60.0s" while still polling GetEvaluationJob for a terminal status; no terminal status is observed, and the S3-output, batch-delete and purge assertions are never reached. In the checkout the accepted job is written status="InProgress" with completed_due_at = now + EVALUATION_JOB_COMPLETE_AFTER (3s) and that move is materialised only by a later read, so a client whose polls are spaced wider than that span is never served a terminal status inside the budget.

## Steps to Reproduce
1. Create an S3 bucket and an IAM role whose trust policy allows bedrock.amazonaws.com sts:AssumeRole with StringEquals aws:SourceAccount = the caller's account, and attach s3:PutObject/GetObject/ListBucket on that bucket plus bedrock:InvokeModel/GetFoundationModel.
2. bedrock.CreateEvaluationJob with jobName=<unique>, roleArn=<that role>, evaluationConfig.automated.datasetMetricConfigs=[{taskType: QuestionAndAnswer, dataset: {name: Builtin.BoolQ}, metricNames: [Builtin.Accuracy]}], inferenceConfig.models=[{bedrockModel:{modelIdentifier: arn:aws:bedrock:<region>::foundation-model/amazon.nova-lite-v1:0}}], outputDataConfig.s3Uri=s3://<bucket>/eval-output/.
3. Poll bedrock.GetEvaluationJob(jobIdentifier=<jobArn>) until status is one of Completed/Failed/Stopped. Observe that the first read reports InProgress and that a client polling at a 60-second interval never receives a terminal status within the suite's 60-second per-check budget — the check is killed there.
4. (Never reached) s3.ListObjectsV2(Bucket=<bucket>, Prefix="eval-output/") expecting KeyCount > 0; BatchDeleteEvaluationJob([jobArn]) expecting errors == [] and evaluationJobs[].jobIdentifier == the bare job id; then GetEvaluationJob expecting ResourceNotFoundException and absence from ListEvaluationJobs.
