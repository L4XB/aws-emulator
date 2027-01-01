Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: f2430e00e219f93afb1916d3b7f5348da0aa01b6

# batch__s3: a 24-wide Batch array job never settles — the check is killed at its 60 s budget, so the per-child ECS tasks, the maxvCpus wave draining, the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never graded

> _Note: this issue was identified against the code base at commit `f2430e00e219f93afb1916d3b7f5348da0aa01b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-child Batch array job submitted to a MANAGED/FARGATE compute environment never reaches a terminal status and never reports a FAILED entry in arrayProperties.statusSummary, so the check's process outlives its budget and is killed before any of the behavior it grades is observed. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

NOTE: several open issues record the same non-settling array job for this same check — most recently 20270101T152356Z-batch-s3-a-24-wide-batch-array-job-aeeb0e.md, 20270101T095817Z-batch-s3-a-24-wide-batch-array-job-8dfb66.md and 20261231T235227Z-batch-s3-a-24-wide-batch-array-job-ee9b5c.md. The replay report marks this check as neither ALREADY FILED nor OWNED by an open issue, so no open issue carries this replay key, and it is filed here rather than dropped.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) models SubmitJob with arrayProperties (ArrayProperties$size) returning jobId/jobArn; DescribeJobs returns JobDetailList entries carrying status, attempts, startedAt/stoppedAt, container (taskArn, exitCode, logStreamName) and arrayProperties.statusSummary; ListJobs takes arrayJobId + jobStatus and enumerates the children in jobSummaryList. AWS expands the parent into `size` children, places each as its own ECS task under the job definition's jobRole, and drives each to a terminal SUCCEEDED/FAILED; concurrency is bounded by the compute environment's maxvCpus, so with N children at v vCPU against maxvCpus=M at least one child's startedAt is at or after another child's stoppedAt once N*v exceeds M. The container's S3 calls use the jobRole's credentials from the container credential endpoint, so a PutObject inside the role's granted prefix succeeds with HTTP 200 while one outside it is refused with HTTP 403 and error code AccessDenied — AccessDenied is S3's fixed code for that refusal class and the bucket, key and prefix in the message are values taken from the request and the role policy — and the refused PUT leaves no object behind (ListObjectsV2 under that prefix reports KeyCount 0).

Emulator: the check's process outlives its 60 s budget and is killed. DescribeJobs never reports the parent array job terminal, so nothing downstream is reached: no children are enumerable by ListJobs, no per-child distinct container.taskArn or container.exitCode 0, no startedAt/stoppedAt wave ordering, no out/shard-N object written, and no jobRole-scoped PutObject refusal observed by the container. The check bounds every poll by the remaining run budget and is still killed — i.e. the array job does not settle in the wall-clock in which AWS settles it. (The 60 s figure is the runner's budget, not a requirement; the divergence is that the array job never settles at all.)

Why: a client that submits an array job and polls DescribeJobs for a terminal status waits indefinitely. None of the fan-out work happens — no shard is read, no output object is written — and a jobRole that is supposed to confine the container's S3 writes to one prefix is never exercised, so an application depending on Batch array fan-out gets no work done and one depending on job-role prefix scoping gets no 403/AccessDenied denial.

Fix: the Batch job lifecycle in this service's state plus the SubmitJob/DescribeJobs/ListJobs handlers — array-job expansion must create the `size` children, place and run each under the compute environment's maxvCpus cap (so concurrency is a constraint, not advice), execute each container with the jobRole's credentials so S3 enforces the prefix scope, and drive both parent and children to a terminal status instead of leaving the parent non-terminal indefinitely.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied, verdict mismatch:

  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): SubmitJob with arrayProperties={"size": 24} expands into 24 children; DescribeJobs reports the parent terminal with arrayProperties.statusSummary.SUCCEEDED == 24 and FAILED == 0; ListJobs across every jobStatus enumerates 24 children with indexes 0..23, each with exactly one attempt, a distinct container.taskArn and container.exitCode 0, and both startedAt and stoppedAt; at least one child's startedAt is at or after another child's stoppedAt (maxvCpus=4 at 0.25 vCPU caps concurrency below the array width); exactly the 24 keys out/shard-0..out/shard-23 exist, each holding the SHA-256 of its own in/shard-N plus the child's own reported array index; and the probe job's PutObject to other/shard-0 under a jobRole scoped to out/* is refused with HTTP 403 and <Code>AccessDenied</Code> while the same container's in-scope PutObject to out/probe-report succeeds, leaving KeyCount 0 under other/.

Actual (emulator): the parent array job never reaches SUCCEEDED/FAILED and reports no FAILED in arrayProperties.statusSummary, so none of those assertions is ever reached; the check process is killed at its budget with nothing graded — no children, no ECS tasks, no out/ objects and no AccessDenied refusal.

## Steps to Reproduce
1. Create a MANAGED/FARGATE compute environment with maxvCpus=4 and an ENABLED job queue attached to it; wait for both VALID.
2. Create a bucket and put 24 objects in/shard-0 .. in/shard-23.
3. Register a container/FARGATE job definition (0.25 vCPU, 1024 MiB) whose command reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writes its SHA-256 to out/shard-$AWS_BATCH_JOB_ARRAY_INDEX, with a jobRole granting s3:GetObject on in/* and s3:PutObject on out/* only.
4. batch submit-job with arrayProperties={"size": 24} against that queue, plus a second single job under the same jobRole whose container PUTs to other/shard-0 and records the status/<Code> it gets back.
5. Poll DescribeJobs for the parent's status and arrayProperties.statusSummary, and ListJobs with arrayJobId for the children.
6. Observe the parent never reaches a terminal status, no children are enumerable, no out/shard-N object appears, and the probe never observes a 403/AccessDenied for the out-of-scope PUT.
7. Equivalently: replay behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
