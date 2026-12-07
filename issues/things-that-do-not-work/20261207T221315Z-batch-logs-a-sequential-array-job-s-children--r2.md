Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Key: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order|_poll_until#6|Timeout|return last
Issue-Commit: 8199dbbde966bad278c8177556798345d74d9c96

# batch__logs: a SEQUENTIAL array job's children are never executed, so the one-at-a-time ascending-index ordering face reaches no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `8199dbbde966bad278c8177556798345d74d9c96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: SubmitJob with arrayProperties.size=N and a SEQUENTIAL array dependency never places or executes any array child, so the array job never reaches a terminal state, no child logs anything, and the SEQUENTIAL ordering contract is unobservable.

AWS: Smithy (com.amazonaws.batch) models SubmitJob.arrayProperties as ArrayProperties{size:Integer} and SubmitJob.dependsOn as a list of JobDependency{jobId:String, type:ArrayJobDependency}, where ArrayJobDependency enumerates exactly [N_TO_N, SEQUENTIAL]. A JobDependency that carries type=SEQUENTIAL and NO jobId is the documented self-referential sequential-array form: the dependency holds between the children of that same submission. AWS then runs the children strictly one after another in ascending index order even when capacity could run them all concurrently (recorded setup: a Fargate compute environment with maxVcpus=4 against three 0.25-vCPU children, so capacity is not what serialises them). Each child runs its own container, writes its own stdout to its own stream in the awslogs-configured log group, and child i's first line follows child i-1's last line; DescribeJobs settles each child <arrayJobId>:<i> to status SUCCEEDED with container.exitCode 0 and arrayProperties.index == i, ListJobs with --array-job-id enumerates exactly N children, and the array parent settles to SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == N. The per-child stream naming is recorded behavior only.

Emulator: the scenario never progresses at all. The replayed check is killed by the runner cap — "Error: Check timed out after 60.0s" — having observed no child execution, no delivered log events, and no terminal array state, so not one of the ordering/exit-code/statusSummary assertions is ever reached. No HTTP error code or error message is produced: the divergence is a never-settling job, not a refusal.

Why: a client that submits an array job and waits on it (DescribeJobs polling, or reading the children's awslogs streams) waits forever — the array never completes, no child exit code or statusSummary is ever reported, and the SEQUENTIAL serialisation guarantee cannot be relied on at all. Any pipeline whose next stage is gated on the array parent going terminal deadlocks.

Fix: the Batch job-placement/execution path for array jobs — SubmitJob's array expansion into <arrayJobId>:<i> children, the self-referential SEQUENTIAL dependency scheduler that must release child i only once child i-1 is terminal, the container runtime that drives a child RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED, and the awslogs delivery that writes each child's container output into the configured CloudWatch Logs group/stream, plus DescribeJobs/ListJobs state projection (arrayProperties.index, arrayProperties.statusSummary).

Related already-open issues record the same engine gap from other faces but none of them was reported as carrying this check's replay key in this replay, so this ordering face is filed here rather than skipped: 20261207T114511Z-batch-logs-the-sequential-array-job-ordering-scenario.md (same check id, replay key no longer matching), 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md, 20261130T192916Z-batch-logs-a-sequential-array-job-s-failure.md, 20261202T015042Z-batch-logs-a-sequential-array-job-s-failing.md, 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md, 20261104T041055Z-batch-logs-array-job-submission-is-unimplemented-and.md.

Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Expected (AWS): the array parent settles SUCCEEDED with arrayProperties.statusSummary.SUCCEEDED == 3; ListJobs enumerates exactly the three children <arrayJobId>:0..2; DescribeJobs reports each child SUCCEEDED with container.exitCode 0 and arrayProperties.index == i; each child writes its own awslogs stream containing BEGIN=<index> then END=<index>, and child i's BEGIN timestamp is strictly after child i-1's END timestamp.

Actual (emulator): "Error: Check timed out after 60.0s" — the array children are never executed, no log events are delivered, and the array job never reaches a terminal state, so the check never evaluates any ordering, exit-code or statusSummary assertion. No status code or error code is returned; the job simply never settles.

## Steps to Reproduce
1. CreateLogGroup for a CloudWatch Logs destination; create the Batch execution role (IAM) permitting logs:CreateLogStream/logs:PutLogEvents on it.
2. CreateComputeEnvironment (FARGATE, maxVcpus=4) and CreateJobQueue attached to it; wait for both VALID/ENABLED.
3. RegisterJobDefinition (container, 0.25 vCPU) with command ["sh","-c","echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX"] and logConfiguration logDriver=awslogs pointed at the log group.
4. SubmitJob to that queue with arrayProperties={"size":3} and dependsOn=[{"type":"SEQUENTIAL"}] (no jobId — the self-referential sequential-array form).
5. Poll DescribeJobs on the returned jobId until terminal, then ListJobs --array-job-id <jobId> across all statuses and DescribeJobs each <jobId>:<i>.
6. FilterLogEvents on the log group for the children's BEGIN=/END= lines and compare timestamps across indexes.
Observed: the parent never goes terminal, ListJobs enumerates no children, and no BEGIN/END event is ever delivered; the scenario is cut off by the runner cap at 60s.
