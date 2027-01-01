Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 63f1fe8684441aa67e6d292985d4991bfa8c9bc3

# batch__s3: a 24-wide Batch array job never settles, so the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `63f1fe8684441aa67e6d292985d4991bfa8c9bc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One root cause, grounded in the failing check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied. The suite did not mark this check as covered by any open issue, so its current replay key is unowned; many open issues describe the same symptom without carrying it, the most recent being 20270101T152356Z-batch-s3-a-24-wide-batch-array-job-aeeb0e.md and 20270101T095817Z-batch-s3-a-24-wide-batch-array-job-8dfb66.md (see also 20261231T235227Z-batch-s3-a-24-wide-batch-array-job-ee9b5c.md). This filing re-grounds the cause on the failing key rather than describing a new defect.

Cause 1 of 1: an array job submitted with arrayProperties.size=24 never reaches a terminal status, so the check's poll on DescribeJobs runs until the process is killed at its 60 s budget and none of the scenario's graded behavior (the 24 per-shard S3 objects, the wave draining under the compute environment's maxvCpus, the jobRole-scoped PutObject denial outside out/) is ever reached.
Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
AWS: recorded behavior only for the timings; the shape of the contract the check grades is that SubmitJob with arrayProperties.size=N expands into N children, each child runs the container under the job definition's jobRoleArn, DescribeJobs on the parent reports arrayProperties.statusSummary with SUCCEEDED == N and FAILED == 0 once the array finishes, ListJobs(arrayJobId=<parent>, jobStatus=<each status>) enumerates exactly N children, each child's container writes its own shard digest to s3://<bucket>/out/<index>, and a job under the same jobRole gets AccessDenied on a PutObject outside the role's out/ prefix while its in-scope PutObject succeeds.
Emulator: the array job never settles. The check's process outlived its 60 s budget and was killed while polling DescribeJobs for a terminal parent status or a non-zero FAILED count in arrayProperties.statusSummary — no assertion past that poll was ever evaluated, so the emulator produced no statusSummary, no children, no S3 objects and no denial to compare.
Why: a client that submits an array job and waits for it — the only way array jobs are used — waits forever. Neither the fan-out nor the per-child identity (the index in the container environment), nor the IAM scoping of the job role, can be exercised against the emulator, and any orchestration that blocks on an array job's terminal status hangs instead of proceeding.
Fix: the Batch job lifecycle in the batch service crate — the SubmitJob handler and the job-state progression must expand arrayProperties.size into children, advance parent and children through SUBMITTED/PENDING/RUNNABLE/STARTING/RUNNING to a terminal SUCCEEDED/FAILED, maintain arrayProperties.statusSummary on the parent, and run each child's container so its side effects (the S3 writes under the jobRole) actually occur.
Traces: the failing check id above.

## Evidence
Failing check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (verdict: mismatch).

  Error: the check timed out: its process outlived its 60s budget and was killed

The check's setup calls all succeeded (CreateBucket, 24 x PutObject of the input shards, two IAM roles, CreateLogGroup, the Fargate compute environment/queue/job definitions, SubmitJob for the array and for the probe). It was killed inside:

    array_job = _poll_until(
        lambda: _describe_job(bat, array_id),
        lambda j: j is not None and (
            j.get("status") in ("SUCCEEDED", "FAILED")
            or ((j.get("arrayProperties") or {}).get("statusSummary") or {}).get("FAILED", 0)
        ),
        ...)

Expected (AWS): the poll ends with the parent terminal and arrayProperties.statusSummary reporting SUCCEEDED == 24 / FAILED == 0, then ListJobs across every job status enumerates exactly 24 children, s3://<bucket>/out/ holds exactly 24 objects each carrying its own shard's SHA-256, and the probe job gets AccessDenied on the PutObject outside the jobRole's out/ prefix while its in-scope PutObject succeeds.
Actual (emulator): no terminal parent status and no statusSummary FAILED count within the budget; the process was killed, so every assertion after the poll is ungraded. The 24-wide size, the bucket name and the role names in this run are the check's generated values; the requirement is that an array job of any size reaches a terminal status with a matching statusSummary.

## Steps to Reproduce
1. s3.CreateBucket(<bucket>) and PutObject 24 input shards under in/shard-<i>.
2. iam.CreateRole <jobrole> allowing s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/* (nothing on other/), plus an execution role; logs.CreateLogGroup(<group>).
3. batch.CreateComputeEnvironment (FARGATE, maxVcpus small) + CreateJobQueue; RegisterJobDefinition with jobRoleArn=<jobrole>, executionRoleArn=<exec>, an AL2023 image and the shard program as the command.
4. batch.SubmitJob(jobQueue, jobDefinition, arrayProperties={'size': 24}).
5. Poll batch.DescribeJobs(jobs=[<parent>]) for status in (SUCCEEDED, FAILED) or arrayProperties.statusSummary.FAILED > 0.
6. Observe the parent never becomes terminal and statusSummary never reports the 24 children; the caller blocks until it gives up (here, the 60 s check budget).
Expected: the parent settles with statusSummary SUCCEEDED=24/FAILED=0, ListJobs(arrayJobId=<parent>, jobStatus=<each>) enumerates 24 children, and out/ holds the 24 shard digests.
