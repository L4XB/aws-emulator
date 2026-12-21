Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: e6192a6579e14e96aeca802cba53db5ab518e80c

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes and the jobRole prefix-scope denial are never graded

> _Note: this issue was identified against the code base at commit `e6192a6579e14e96aeca802cba53db5ab518e80c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-wide Batch array job submitted to a Fargate job queue never reaches a terminal state, and its children are never dispatched, so the whole array/maxvCpus/jobRole-scope scenario reaches no verdict at all. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

NOTE: several open issues describe this same check and the same symptom (most recently 20261221T005927Z-batch-s3-a-24-wide-batch-array-job-e620f4.md, 20261220T071055Z-batch-s3-a-24-wide-batch-array-job-d805a2.md, 20261220T041048Z-batch-s3-a-24-wide-array-job-never.md, 20261219T231344Z-batch-s3-a-24-child-array-job-over.md, 20261217T061836Z-batch-s3-the-24-wide-batch-array-job.md). The replay report did not bind this check to any of them (it is marked neither ALREADY FILED nor OWNED), so it is filed here with its replay key; a fixer should dedupe against those files rather than treat it as a new symptom.

AWS: recorded behavior only — the model constrains none of this. AWS Batch expands SubmitJob with arrayProperties.size=24 into 24 child jobs; the parent's DescribeJobs envelope reaches status SUCCEEDED with arrayProperties.statusSummary {"SUCCEEDED": 24, "FAILED": 0}; ListJobs across every status enumerates exactly 24 children with arrayProperties.index 0..23, each carrying a DISTINCT container.taskArn, container.exitCode 0, exactly one entry in attempts, and both startedAt and stoppedAt. Because 24 children at the job definition's vCPU against the compute environment's maxvCpus caps concurrency, at least one child's startedAt is at or after the first child's stoppedAt. Each child writes out/shard-<index> under the job role, and a PUT outside the role's out/ prefix is refused by S3 with error code AccessDenied and HTTP 403 while the in-scope PUT in the same container succeeds.

Emulator: no terminal state is ever observed. The check polls DescribeJobs at a 2 s interval for the parent to report SUCCEEDED/FAILED or any FAILED in its statusSummary, and the process was killed at the suite's 60 s budget before that poll ever returned — "the check timed out: its process outlived its 60s budget and was killed". Nothing after the submit is graded: no child enumeration, no distinct taskArns, no wave-draining evidence, no out/shard-* objects, and no AccessDenied/403 observation on the out-of-scope PUT.

Why: a client that submits an array job and polls DescribeJobs (the documented and only way to learn an array job's outcome) waits forever. Every workflow built on Batch array jobs — fan-out shard processing, CI matrices, Step Functions batch:submitJob — hangs instead of completing, and the jobRole-scoped S3 authorization that such workloads depend on is never exercised at all.

Fix: the Batch job lifecycle in the batch service crate — array-job expansion into children at submit, placement of children against the compute environment's maxvCpus, per-child container execution with its own ECS task identity, and the transition of child and parent jobs to a terminal status reported by DescribeJobs/ListJobs.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (killed at its 60 s budget with no verdict).

## Evidence
Expected (AWS): DescribeJobs on the array parent reaches status SUCCEEDED with arrayProperties.statusSummary {"SUCCEEDED": 24, "FAILED": 0}; ListJobs enumerates 24 children, indexes 0..23, 24 distinct container.taskArn values, each exitCode 0 with one attempt and both startedAt/stoppedAt; at least one child starts only after another stopped (maxvCpus is a constraint); out/shard-0..23 exist and each holds the SHA-256 of in/shard-<i>; a PUT to other/ under the out/-scoped jobRole is refused with code AccessDenied and HTTP 403 while the in-scope PUT succeeds and nothing is left under other/.

Actual (emulator): the parent array job never reports a terminal status and never reports any FAILED child in statusSummary. The check's poll loop never satisfied its predicate and the check process was killed by the harness: "Error: the check timed out: its process outlived its 60s budget and was killed". No assertion after SubmitJob was reached, so the emulator produced no observable array outcome at all.

## Steps to Reproduce
1. Create a bucket and seed in/shard-0 .. in/shard-23.
2. Create a job role granting only s3:GetObject on <bucket>/in/* and s3:PutObject on <bucket>/out/*, plus an execution role and a log group.
3. Create a Fargate compute environment with a small maxvCpus and a job queue on it; register a job definition running a container that reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writes its SHA-256 to out/shard-<index>.
4. SubmitJob with arrayProperties={"size": 24}.
5. Poll DescribeJobs on the returned jobId every 2 s for status in {SUCCEEDED, FAILED} or arrayProperties.statusSummary.FAILED > 0 — it never arrives; the emulator leaves the array job non-terminal until the check's budget is exhausted.
6. Observe that ListJobs reports no 24 distinct children and that no out/shard-* object is ever written.
