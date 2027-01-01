Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 42da9ee559e36b7d1dbefba66900ea136eae401a

# batch__s3: a 24-wide array job never reaches a terminal status, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `42da9ee559e36b7d1dbefba66900ea136eae401a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One root cause, grounded in the one batch__s3 failing check that the replay marked neither ALREADY FILED nor OWNED by an open issue, so its current replay key is unowned.

Why this is filed even though similar issues are open: several open issues describe the same symptom without carrying this check's replay key — the most recent are 20270101T171938Z-batch-s3-a-24-wide-batch-array-job-8d9260.md, 20270101T171834Z-batch-s3-a-24-wide-batch-array-job-2cf8c2.md and 20270101T152356Z-batch-s3-a-24-wide-batch-array-job-aeeb0e.md. Because the replay did not report this check as OWNED by any of them, any of them could be closed without this check ever being re-replayed. This filing re-grounds the cause on the failing key; it does not claim a new defect class.

Cause 1 of 4 is not applicable — this issue carries exactly one cause.

Cause 1 of 1: an array job submitted with arrayProperties.size = 24 never reaches a terminal status, so a client polling DescribeJobs for the parent never sees SUCCEEDED/FAILED nor an arrayProperties.statusSummary that accounts for the children, and none of the scenario's graded behavior (the 24 per-shard S3 objects under out/, the wave draining under the compute environment's maxvCpus, the jobRole-scoped PutObject denial outside out/) is ever reached.
Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json) models SubmitJob(jobName, jobQueue, jobDefinition @required; arrayProperties: ArrayProperties) -> SubmitJobResponse{jobArn, jobId, jobName}, POST /v1/submitjob, errors ClientException (400) and ServerException (500); DescribeJobs(jobs @required) -> JobDetailList, and ListJobs(arrayJobId, jobStatus, …) -> jobSummaryList, paginated on nextToken. The model states the shapes, not the timings; the lifecycle itself is recorded behavior only: SubmitJob with arrayProperties.size = N expands into N children, each child runs the job definition's container under its jobRoleArn with its array index in the container environment, DescribeJobs on the parent converges to a terminal status with arrayProperties.statusSummary reporting SUCCEEDED == N and FAILED == 0, ListJobs(arrayJobId=<parent>, jobStatus=<each status>) enumerates exactly N children, each child writes its own shard digest under the out/ prefix, and a job under the same jobRole is refused with AccessDenied on a PutObject outside that role's out/ prefix while its in-scope PutObject succeeds.
Emulator: the array job never settles. The replay verdict is only "the check timed out: its process outlived its 60s budget and was killed" — the process is killed inside the check's DescribeJobs poll (predicate: parent status in SUCCEEDED/FAILED, or arrayProperties.statusSummary.FAILED non-zero), so no terminal status, no statusSummary, no child enumeration, no S3 object and no denial is ever produced to compare. Every setup call before the poll (CreateBucket, the 24 input PutObjects, the two IAM roles, CreateLogGroup, the Fargate compute environment/queue/job definitions, SubmitJob) completed, so the stall is in the job-state progression after SubmitJob, not in admission.
Why: a client that submits an array job and waits for it — the only way array jobs are used — waits forever. The fan-out, the per-child identity, the maxvCpus-bounded draining and the IAM scoping of the job role cannot be exercised at all, and any orchestration that blocks on an array job's terminal status hangs instead of proceeding.
Fix: the Batch job lifecycle in the batch service crate — the SubmitJob handler and the job-state progression must expand arrayProperties.size into children, advance parent and children through SUBMITTED/PENDING/RUNNABLE/STARTING/RUNNING to a terminal SUCCEEDED/FAILED, maintain arrayProperties.statusSummary on the parent for DescribeJobs, make the children enumerable through ListJobs(arrayJobId=…), and actually run each child's container so its S3 side effects occur under the job role.
Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3614/4035 checks passed (89.6%); 358 mismatched, 63 errored. batch__s3 scored 2/3 with 1 failure, and that failure is the one below — the replay marked it neither ALREADY FILED nor OWNED.

Reported verdict:
  #### [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed
No assertion was evaluated.

Blocking wait read from the check source (the poll the process was killed in):
  _poll_until(lambda: _describe_job(bat, array_id),
              lambda j: j is not None and (j.get("status") in ("SUCCEEDED", "FAILED")
                        or ((j.get("arrayProperties") or {}).get("statusSummary") or {}).get("FAILED", 0)))

Expected (AWS): the poll ends with the parent terminal and arrayProperties.statusSummary reporting SUCCEEDED == <array size> and FAILED == 0; ListJobs(arrayJobId=<parent>, jobStatus=<each status>) then enumerates exactly <array size> children; the out/ prefix holds exactly one object per index, each carrying that index's shard SHA-256; and the probe job under the same jobRole is refused with AccessDenied on a PutObject outside out/ while its in-scope PutObject succeeds.
Actual (emulator): no terminal parent status and no statusSummary within the budget; the process is killed, so every assertion after the poll is ungraded.

The array size of 24, the bucket name, the role names, the log-group name and the per-shard bodies in this run are the check's generated per-run values and are not requirements: the requirement is that an array job of any size reaches a terminal status with a statusSummary matching its children.

## Steps to Reproduce
1. s3.CreateBucket(<bucket>) and PutObject 24 input shards under in/shard-<i>.
2. iam.CreateRole <jobrole> allowing s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* and nothing on other/, plus an execution role; logs.CreateLogGroup(<group>).
3. batch.CreateComputeEnvironment (FARGATE, a small maxVcpus) and CreateJobQueue; RegisterJobDefinition with jobRoleArn=<jobrole>, executionRoleArn=<exec>, and the shard program as the container command.
4. batch.SubmitJob(jobQueue=<queue>, jobDefinition=<def>, arrayProperties={"size": 24}).
5. Poll batch.DescribeJobs(jobs=[<parent jobId>]) for status in (SUCCEEDED, FAILED) or arrayProperties.statusSummary.FAILED > 0.
6. Observe the parent never becomes terminal and statusSummary never accounts for the children; the caller blocks until it gives up (here, the suite's 60 s per-check budget kills the process).
Expected: the parent settles with statusSummary SUCCEEDED=24/FAILED=0, ListJobs(arrayJobId=<parent>, jobStatus=<each status>) enumerates 24 children, out/ holds the 24 shard digests, and a PutObject outside out/ under the same jobRole is refused with AccessDenied.
7. Re-replay simparity-behavioral-aws-v1 check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied to confirm the fix.
