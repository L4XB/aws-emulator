Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 9105c86493a434702ed47fd7c44d82fd4efbcb31

# batch__s3: a 24-wide Batch array job never expands or settles, so the per-child ECS tasks, the per-shard S3 writes and the jobRole out-of-scope PutObject denial are never produced (1 cause)

> _Note: this issue was identified against the code base at commit `9105c86493a434702ed47fd7c44d82fd4efbcb31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the failing behavioral check the suite lists under `### batch__s3` that it marks neither ALREADY FILED nor OWNED.

The suite reports this check as NOT owned by any open issue (none carries this run's replay key for it — the recorded keys name a different poll frame, while this run's failure is the killed-process form `the check timed out: its process outlived its 60s budget and was killed`). Open issues on the same scenario that do not carry it include 20270101T214818Z-batch-s3-a-24-wide-array-job-never--r2.md, 20270101T171938Z-batch-s3-a-24-wide-batch-array-job-8d9260.md and 20270101T152356Z-batch-s3-a-24-wide-batch-array-job-aeeb0e.md; this check is the one that must replay green before the cause is closed.

=== Cause 1 of 1: array children are never expanded into distinct ECS tasks and the array never settles, so neither the per-shard S3 side effects nor the jobRole authorization arm is ever observable ===

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810): `SubmitJob` takes `arrayProperties` (`ArrayProperties.size`); `ArrayPropertiesDetail.statusSummary` is "A summary of the number of array job children in each available job status. This parameter is returned for parent array jobs", `ArrayPropertiesDetail.index` is "The job index within the array that's associated with this job. This parameter is returned for array job children"; `JobStatus` = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]. Concretely: an N-wide array job on a MANAGED/FARGATE compute environment whose maxvCpus is smaller than N x the per-child vCPU drains in waves and finishes: the parent reaches SUCCEEDED with `arrayProperties.statusSummary['SUCCEEDED'] == N` and no FAILED, ListJobs across every status enumerates exactly the N children `<arrayJobId>:<i>` with indexes exactly 0..N-1 (no gap, no duplicate), and each child reports its OWN `container.taskArn` — N children are N distinct ECS tasks, never one execution reported N times — with `container.exitCode` 0. Each child container, running under the job definition's `jobRole`, reads its own input shard and writes exactly its own output object, leaving exactly N correct objects under the output prefix and nothing else. For the authorization arm: a job under the same jobRole whose policy allows `s3:PutObject` only on `arn:aws:s3:::<bucket>/out/*` gets `AccessDenied` (HTTP 403) from S3 on a PUT to a key outside that prefix, while its in-scope PUT succeeds — the refusal comes from S3 evaluating the task's jobRole credentials, not from the container.

Emulator: the array job never expands or settles. The check spends its whole budget polling DescribeJobs on the parent and its process is killed at the 60 s budget, with the parent never reaching SUCCEEDED/FAILED and no statusSummary FAILED count ever appearing. So nothing downstream is produced: no children are enumerated, no per-child `arrayProperties.index`, no N distinct `container.taskArn` values, no `container.exitCode`, no per-shard objects under the output prefix, and the jobRole-scoped `AccessDenied` on the out-of-scope PutObject (and the success of the in-scope one) is never exercised at all.

Why: a client fans a dataset out as one wide array submission and relies on (a) the array terminating with a per-status child summary, (b) each child being its own task so per-child results and logs are attributable, (c) exactly one output object per shard, and (d) the jobRole actually scoping what the task may write in S3. Against this emulator the submission never completes, so a pipeline waiting on the parent hangs forever, per-shard outputs never appear, and a least-privilege jobRole gives no observable confinement — code that is only ever exercised here would pass review while writing outside its prefix in production.

Fix: the array-job expansion and wave scheduling behind SubmitJob (expand `arrayProperties.size` into addressable `<jobId>:<index>` children, admit as many as maxvCpus allows and drain the rest as capacity frees), one ECS task per child with its own `container.taskArn`, the job-state advance carrying each child to SUCCEEDED with `container.exitCode` 0 and rolling the parent's `arrayProperties.statusSummary` up, and the task-credential path that must present the job definition's `jobRole` to S3 so PutObject outside the role's allowed prefix is refused with AccessDenied.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 359/375 passed (95.7%); service heading `### batch__s3` 2/3 (67%), 1 failed, marked neither ALREADY FILED nor OWNED.

  [mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), from the check body (N=24 shards written to `in/shard-<i>`, a jobRole allowing only s3:GetObject on `<bucket>/in/*` and s3:PutObject on `<bucket>/out/*`, a FARGATE compute environment whose maxvCpus forces the array to drain in waves):
  - the array parent reaches a terminal status with arrayProperties.statusSummary['SUCCEEDED'] == 24 and FAILED == 0;
  - ListJobs across every status enumerates exactly 24 children, whose arrayProperties.index values are exactly 0..23 with no gap and no duplicate;
  - the 24 children report 24 DISTINCT container.taskArn values, none absent (one execution reported 24 times is explicitly rejected), each with container.exitCode == 0;
  - exactly 24 objects exist under the output prefix, each holding the SHA-256 of its own index's shard and nothing else;
  - the probe job under the same jobRole gets AccessDenied (403) on a PUT to a key outside `out/`, while its in-scope PUT succeeds.

Actual: the check's process outlives its 60 s budget and is killed while polling the parent — the array job never reaches SUCCEEDED/FAILED and never reports a FAILED child count, so no child, no taskArn, no shard object and no authorization verdict is ever produced.

The 60 s figure is this run's harness budget and the shard count / vCPU figures are the check's inputs; the requirement is that the array expands into one task per child and settles, that each shard's object is written exactly once, and that the jobRole confines PutObject to its allowed prefix.

## Steps to Reproduce
1. Create a bucket and PutObject 24 input shards under `in/shard-0` .. `in/shard-23`.
2. Create an IAM jobRole allowing only s3:GetObject on `arn:aws:s3:::<bucket>/in/*` and s3:PutObject on `arn:aws:s3:::<bucket>/out/*`, plus a Fargate task execution role and a CloudWatch log group.
3. CreateComputeEnvironment MANAGED/FARGATE with a maxvCpus smaller than 24 x the per-child vCPU (so the array must drain in waves) and poll to VALID; CreateJobQueue ENABLED on it and poll to VALID.
4. RegisterJobDefinition twice against the same jobRole/execution role — one whose container reads `in/shard-$AWS_BATCH_JOB_ARRAY_INDEX` and writes its SHA-256 to the matching key under `out/`, and one probe definition that attempts a PUT outside `out/` and then an in-scope PUT.
5. SubmitJob the first definition with arrayProperties={size: 24}; SubmitJob the probe definition with no arrayProperties.
6. Poll DescribeJobs on the array parent until terminal. AWS settles it SUCCEEDED with statusSummary.SUCCEEDED == 24; against the emulator it never becomes terminal and the check process is killed at its budget.
7. ListJobs across every JobStatus and DescribeJobs the children: AWS returns 24 children with indexes 0..23 and 24 distinct container.taskArn values, exitCode 0 each; the emulator returns none.
8. ListObjectsV2 under `out/`: AWS holds exactly 24 objects, each the SHA-256 of its own shard.
9. Inspect the probe job: in AWS its out-of-scope PutObject is refused with AccessDenied (403) under the jobRole while its in-scope PutObject succeeds. Against the emulator steps 7-9 cannot be run at all, because nothing ever runs.
