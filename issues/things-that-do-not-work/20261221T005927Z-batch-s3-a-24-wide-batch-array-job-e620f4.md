Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c

# batch__s3: a 24-wide Batch array job never reaches a terminal state, so the array-shard scenario reaches no verdict at all

> _Note: this issue was identified against the code base at commit `e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job of 24 children never settles, so the whole scenario is cut off at the harness cap.
  AWS: recorded behavior only (the Batch Smithy model constrains SubmitJob's arrayProperties but says nothing about execution timing). The recording shows SubmitJob with arrayProperties.size=24 against a compute environment capped by maxvCpus: the children drain in waves, each child writes one object holding the SHA-256 of its own index's shard, DescribeJobs reports the array parent and children reaching SUCCEEDED, and exactly 24 correct objects exist and nothing else. A second job under the same jobRole is refused AccessDenied on a PUT outside the role's prefix while its in-scope PUT succeeds.
  Emulator: the check never completes — `the check timed out: its process outlived its 60s budget and was killed`. No child ever produces its object and no array job ever reaches a terminal status within the budget, so neither the positive half (24 shard objects) nor the negative half (the out-of-prefix PUT refused AccessDenied) is ever observed.
  Why: a client that submits an array job and polls DescribeJobs waits forever: it never sees SUCCEEDED/FAILED and never sees the side effects its children were supposed to write. Any orchestration built on array-job completion, and any IAM scoping asserted through the jobRole, is unverifiable against the emulator.
  Fix: the Batch job-execution path — SubmitJob's array expansion and the child-job runtime must actually run the container and advance each child, and the parent, to a terminal status, so the objects the children write appear and the jobRole's S3 authorization is exercised.
  Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied

## Evidence
Check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  expected: the array job's 24 children each reach SUCCEEDED and leave exactly 24 objects, one per index, each holding the SHA-256 of its own shard; a sibling job under the same jobRole gets AccessDenied on a PUT outside the role's prefix and succeeds on its in-scope PUT.
  actual:   Error: the check timed out: its process outlived its 60s budget and was killed — no terminal array-job state and no child-written objects were ever observed.

## Steps to Reproduce
1. Create a bucket and 24 shards of input bytes.
2. Register a Batch job definition whose container writes the SHA-256 of its AWS_BATCH_JOB_ARRAY_INDEX shard to the bucket, and a compute environment/queue with a maxvCpus below 24 vCPUs so the children drain in waves.
3. SubmitJob with arrayProperties={'size': 24} and poll DescribeJobs for the array parent and its children.
4. The parent and children never reach a terminal status and no objects appear; the check is killed at its 60 s budget.
