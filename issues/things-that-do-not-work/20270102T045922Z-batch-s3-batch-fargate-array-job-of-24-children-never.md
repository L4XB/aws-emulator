Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 5ccd4fcfcd3ee58c4e64a98d7b940ad659ab5434

# Batch Fargate array job of 24 children never reaches a terminal state: the check is killed at its budget

> _Note: this issue was identified against the code base at commit `5ccd4fcfcd3ee58c4e64a98d7b940ad659ab5434`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: the 24-wide AWS Batch array-job workflow never converges, so the check's process is killed at the suite's 60-second budget without ever reaching its assertions.

AWS: recorded behavior only. The recording drives a MANAGED/FARGATE compute environment to VALID, a job queue to VALID, registers a container job definition and submits one array job with arraySize 24 at 0.25 vCPU against maxvCpus 4; each child is placed as its own ECS task, exits 0, writes out/shard-<i>, and DescribeJobs reports arrayProperties.statusSummary SUCCEEDED=24 / FAILED=0 with 24 distinct container.taskArn values and one attempt each. Every wait in the check is a bounded poll (compute environment 600s, queue 300s, jobs 1500s) with its own failure message, so in a converging system the polls return rather than burn the clock.

Emulator: the replay reports only "the check timed out: its process outlived its 60s budget and was killed". No assertion was reached and no response was graded: one of the polled conditions (compute environment VALID, queue VALID, or the array job and its 24 children reaching SUCCEEDED) never arrives, so the emulator holds the workflow in a non-terminal state for the whole budget. Note that other batch__s3 checks in the same suite pass, so the service answers; it is this array-job drain that does not settle. Hypothesis: array children are never expanded/placed, or the array job's status never leaves a pre-terminal state, so DescribeJobs keeps reporting the same statusSummary.

Why: a client that submits a Batch array job and polls DescribeJobs for a terminal status (every SDK waiter, every CI pipeline step, every orchestrator) never returns — the workflow appears to hang rather than fail, and the per-child effects (one object per index, one ECS task per child) never materialise.

Fix: the array-job lifecycle in the batch service — SubmitJob's arrayProperties expansion into child jobs and the state machine that advances children through RUNNABLE/STARTING/RUNNING to SUCCEEDED (and the statusSummary DescribeJobs reports), plus whatever compute-environment/job-queue status transition the submit waits behind.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
Expected: the check's bounded polls return — compute environment VALID, job queue VALID, then DescribeJobs on the array job reporting arrayProperties.statusSummary {"SUCCEEDED": 24} with FAILED 0, 24 children with distinct container.taskArn and container.exitCode 0.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — no status, error code or body was produced; the polled terminal state never arrived inside the budget.
The 60s figure is the suite's per-check budget, not a requirement on AWS; the requirement is that the array job reaches a terminal state at all.

## Steps to Reproduce
1. Create a MANAGED/FARGATE Batch compute environment (maxvCpus 4, subnets and security group from a VPC) and wait for status VALID.
2. Create an ENABLED job queue referencing it and wait for status VALID.
3. RegisterJobDefinition (type container, platformCapabilities FARGATE, 0.25 vCPU / 1024 MiB) with a command that writes one S3 object named after AWS_BATCH_JOB_ARRAY_INDEX.
4. SubmitJob with arrayProperties={"size": 24}.
5. Poll DescribeJobs on the returned jobId: the array job never reaches SUCCEEDED/FAILED and arrayProperties.statusSummary never reports 24 SUCCEEDED; ListJobs with arrayJobId does not enumerate 24 children that each exited 0.
