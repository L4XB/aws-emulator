Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: c8aa0afeccbacfb0689e52a807c29fe35abb127d

# batch__s3: a 24-wide Batch array job never settles, so the per-shard S3 writes and the out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `c8aa0afeccbacfb0689e52a807c29fe35abb127d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array job submitted with arrayProperties.size=24 never reaches a terminal state, so the whole scenario (24 children each writing the SHA-256 of its own shard, plus a sibling job whose jobRole denies a PUT outside its prefix) is killed at the check's process budget with nothing graded. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com.amazonaws.batch) — JobStatus enum is SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED, and ArrayPropertiesDetail.statusSummary is "a summary of the number of array job children in each available job status ... returned for parent array jobs". AWS expands a parent array job into `size` children, runs them (draining in waves under the compute environment's maxvCpus), and drives both the children and the parent to a terminal JobStatus (SUCCEEDED or FAILED), with statusSummary tracking the per-status counts as it goes. Each child runs its container, so the container's S3 calls happen under the job role: an in-scope PutObject succeeds and a PutObject outside the role's resource scope is refused with AccessDenied. Beyond the enum and statusSummary doc, this is recorded behavior only.

Emulator: the check's process outlived its 60 s budget and was killed while polling DescribeJobs for the array job to become terminal — the replay reports exactly "the check timed out: its process outlived its 60s budget and was killed" and no assertion inside the check was ever reached. Nothing after the submit is observable: no child is expanded/placed/run, the parent never leaves its non-terminal status, no shard object appears in the bucket and the negative PUT arm is never exercised. Hypothesis: array-job expansion and container execution do not advance at all, so the parent's status can never settle however long a client polls.

Why: a client that submits an array job and waits on DescribeJobs for SUCCEEDED/FAILED (the documented terminal states, and what every Batch poller and waiter does) waits forever; its statusSummary never accounts for the children, and none of the work the children would do — here the per-shard S3 objects and the role-scoped PUT refusal — ever happens. Any pipeline that fans work out over a Batch array job hangs instead of completing or failing.

Fix: the Batch job-lifecycle state machine behind SubmitJob/DescribeJobs — array-job expansion into children, placement against the compute environment's maxvCpus, container execution under the job role, and the propagation of child terminal states into the parent's status and arrayProperties.statusSummary.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (timed out at its 60 s budget, no assertion reached). The open issue 20261217T120127Z-batch-s3-the-24-wide-batch-array-job-0ec65c.md describes a similar symptom for this scenario but does not carry this check's replay key, so this failure is filed separately and that issue is named here rather than duplicated silently.

## Evidence
Expected (AWS): DescribeJobs on the parent array job reaches status SUCCEEDED (or FAILED) within the scenario budget, arrayProperties.statusSummary accounts for all 24 children, the bucket holds exactly 24 objects whose bodies hash to the per-index digests, the sibling probe job's in-scope PutObject under out/ succeeds and its PutObject under other/ is refused with AccessDenied.
Actual (emulator): "Error: the check timed out: its process outlived its 60s budget and was killed" — the check was killed while polling DescribeJobs for a terminal array-job state; no child object, no statusSummary progress and no AccessDenied refusal were ever observed, and no assertion in the check body was reached.

## Steps to Reproduce
1. Create a bucket and seed 24 objects in/shard-<i>.
2. Create a job role granting only s3:GetObject on <bucket>/in/* and s3:PutObject on <bucket>/out/*, plus an execution role and a Fargate compute environment + job queue with a bounded maxVcpus.
3. RegisterJobDefinition for a container that reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and writes its SHA-256 to out/.
4. SubmitJob with arrayProperties={"size": 24}; submit a second job under the same jobRole that PUTs to other/.
5. Poll DescribeJobs on the array job id for status in {SUCCEEDED, FAILED}.
Observed: the job never leaves its non-terminal status; the poll runs until the check's process budget expires and the process is killed. Expected: a terminal status, 24 correct objects under out/, and AccessDenied for the out-of-scope PUT.
