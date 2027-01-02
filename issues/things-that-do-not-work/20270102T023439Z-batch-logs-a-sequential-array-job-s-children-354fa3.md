Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 9105c86493a434702ed47fd7c44d82fd4efbcb31

# batch__logs: a SEQUENTIAL array job's children are never expanded or dispatched — the parent never settles, so the one-at-a-time ascending-index execution, per-child index/exitCode and per-child awslogs streams are never produced (1 cause)

> _Note: this issue was identified against the code base at commit `9105c86493a434702ed47fd7c44d82fd4efbcb31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the failing behavioral check the suite lists under `### batch__logs` that it marks neither ALREADY FILED nor OWNED (the other three batch__logs failures this run are OWNED by existing issues). The check is killed at its per-check budget before it reaches any assertion: `the check timed out: its process outlived its 60s budget and was killed`.

Open issues on neighbouring faces of this behavior exist but the suite reports this check as NOT owned by any of them (none carries this run's replay key for it), so it is filed here and they are named rather than relied on: 20261231T235227Z-batch-logs-a-sequential-array-job-never-runs.md (the same positive ordering face, whose recorded key is a different poll frame), 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md (the negative face — a failing child blocking its successors), and 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md (the maxvCpus hold). If the fixer finds the same defect behind them, this check is the one that must be replayed green.

=== Cause 1 of 1: array-job children are never expanded, dispatched or settled, so SEQUENTIAL one-at-a-time ascending-index execution is unobservable ===

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810): `SubmitJob` takes `arrayProperties` (`ArrayProperties.size` — "The size of the array job") and `dependsOn` (`JobDependency.type` is `ArrayJobDependency`, enum [N_TO_N, SEQUENTIAL]); `ArrayPropertiesDetail.statusSummary` is "A summary of the number of array job children in each available job status. This parameter is returned for parent array jobs", `ArrayPropertiesDetail.size` is returned for the parent and `ArrayPropertiesDetail.index` is "The job index within the array that's associated with this job. This parameter is returned for array job children"; `JobStatus` = [SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED]. Concretely: a size-N array job submitted with `dependsOn=[{type: 'SEQUENTIAL'}]` onto a MANAGED/FARGATE compute environment whose maxvCpus could run every child at once (so capacity is not what serialises them) runs its children strictly one at a time in ascending index order. The parent reaches SUCCEEDED with `arrayProperties.statusSummary['SUCCEEDED'] == N`; ListJobs enumerated across every JobStatus returns exactly the N children addressed as `<arrayJobId>:<i>`; DescribeJobs on each child reports status SUCCEEDED, `container.exitCode` 0, `arrayProperties.index == i` and a `container.logStreamName` naming that child's OWN awslogs stream (N distinct streams, one per child container), each stream holding exactly the lines that child's container printed with `$AWS_BATCH_JOB_ARRAY_INDEX` expanded to that child's index. The ordering guarantee the SEQUENTIAL dependency names: for every i>0, the timestamp of child i's FIRST event is not earlier than the timestamp of child i-1's LAST event.

Emulator: nothing in the array ever runs or settles. The check spends its whole budget polling DescribeJobs on the parent and its process is killed, with the parent never reaching a terminal JobStatus and no child ever expanded. So none of the observables above exists: no statusSummary accounting for the children, no child enumerated by ListJobs, no per-child `arrayProperties.index`, no `container.exitCode`, no per-child awslogs stream with the child's own expanded index, and therefore no timestamps at all against which the one-at-a-time ascending-index ordering could be checked.

Why: a client expresses an ordered pipeline (step i must not begin before step i-1 finished) as ONE array submission with a SEQUENTIAL dependency instead of N hand-chained submissions. Against this emulator that submission yields a parent that never terminates and children that never exist, so any poller waiting on the parent's statusSummary or on `<arrayJobId>:<i>` hangs until its own timeout, per-child log collection keyed on `container.logStreamName` finds nothing, and the serialisation guarantee is not merely wrong but unobservable.

Fix: the array-job expansion and child scheduling behind SubmitJob (expand `arrayProperties.size` into addressable `<jobId>:<index>` children, gate each index on its predecessor reaching a terminal state under a SEQUENTIAL array dependency, run one container per child), the job-state advance that carries each child to SUCCEEDED with `container.exitCode` 0, the parent's `arrayProperties.statusSummary` roll-up, and the awslogs integration that opens one stream per child container and delivers that container's own output into it.

Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 359/375 passed (95.7%); service heading `### batch__logs` 6/10 (60%), 4 failed — three OWNED by existing issues, this one marked neither ALREADY FILED nor OWNED.

  [mismatch] batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), from the check body (array size N on a FARGATE compute environment with maxvCpus=4 against 0.25-vCPU children, each child running `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep <s>; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`):
  - the parent reaches a terminal status and it is SUCCEEDED, with arrayProperties.statusSummary['SUCCEEDED'] == N;
  - ListJobs across every JobStatus enumerates exactly the N children `<arrayJobId>:0..N-1`;
  - each child: status SUCCEEDED, container.exitCode == 0, arrayProperties.index == i, container.logStreamName present and the N stream names distinct;
  - each child's stream holds exactly ['BEGIN=<i>', 'END=<i>'] — the container's own output with the index expanded, not the command echoed back and not an unexpanded $AWS_BATCH_JOB_ARRAY_INDEX;
  - the check-owned log group holds exactly those N streams;
  - for every i>0: timestamp(BEGIN=<i>) >= timestamp(END=<i-1>).

Actual: the check's process outlives its 60 s budget and is killed while still polling — the parent never reaches a terminal JobStatus and no child is ever expanded, so not one of those observables exists.

The 60 s figure is this run's harness budget and the array size / sleep / vCPU figures are the check's inputs; the requirement is that array children are expanded and dispatched at all, that each reports its own index, exit code and stream, and that a SEQUENTIAL dependency serialises them in ascending index order.

## Steps to Reproduce
1. Create a CloudWatch log group owned by the run and an IAM Fargate task execution role.
2. CreateComputeEnvironment MANAGED/FARGATE with computeResources.maxvCpus=4 and poll DescribeComputeEnvironments to VALID; CreateJobQueue ENABLED on it and poll DescribeJobQueues to VALID (4 vCPUs against 0.25-vCPU children means capacity is never what serialises them).
3. RegisterJobDefinition: type container, platformCapabilities ['FARGATE'], resourceRequirements VCPU 0.25 / MEMORY 512, awslogs logConfiguration into that group, command `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep <s>; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`.
4. SubmitJob once with arrayProperties={size: N} and dependsOn=[{type: 'SEQUENTIAL'}].
5. Poll DescribeJobs on the returned parent jobId until terminal. AWS reaches SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == N; against the emulator the parent never becomes terminal inside the run budget and the check process is killed.
6. ListJobs on the queue across every JobStatus: AWS enumerates exactly `<arrayJobId>:0..N-1`; the emulator enumerates no children.
7. DescribeJobs each child: AWS reports SUCCEEDED, container.exitCode 0, arrayProperties.index == i and a distinct container.logStreamName per child.
8. GetLogEvents each child's stream: exactly ['BEGIN=<i>', 'END=<i>']; DescribeLogStreams lists exactly the N streams.
9. Compare timestamps: for every i>0, BEGIN=<i> is not earlier than END=<i-1>. Against the emulator steps 6-9 cannot be run at all, because no child exists.
