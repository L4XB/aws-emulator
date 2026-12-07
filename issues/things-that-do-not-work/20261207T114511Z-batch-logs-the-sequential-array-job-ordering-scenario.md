Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Key: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order|_await_group_settled#6|Timeout|return view
Issue-Commit: 2dbbb32f7193fef6329ce9dbe7a4059b417f212d

# batch__logs: the SEQUENTIAL array-job ordering scenario reaches no verdict — the array children never run and log nothing, so the one-at-a-time, ascending-index ordering is never observable

> _Note: this issue was identified against the code base at commit `2dbbb32f7193fef6329ce9dbe7a4059b417f212d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a SEQUENTIAL array job's children are never executed, so the ordering contract cannot be observed and the check never reaches a verdict inside the runner cap.
AWS: SubmitJob with `arrayProperties.size=N` and a SEQUENTIAL array dependency runs the children strictly one after another in ascending index order, on capacity large enough to run them all at once (recorded setup: a Fargate compute environment with maxVcpus=4 against 3 x 0.25 vCPU children, so capacity is not what serialises them). Each child's container runs, writes its own lines to the configured awslogs log group/stream (`BEGIN=<index>` ... `END=<index>`), and child i's first line follows child i-1's last; DescribeJobs settles each child to SUCCEEDED. Recorded behavior only for the exact stream naming.
Emulator: the scenario never progresses — the check is killed by the runner cap with "Check timed out after 60.0s" having observed no child execution and no delivered log lines, so no terminal array state and no ordering is ever produced.
Why: a client that submits an array job and waits on its children (or reads their logs) waits forever: the array never completes, no child exit code is reported, and the SEQUENTIAL serialisation guarantee cannot be relied on at all.
Fix: the Batch job-placement/execution path for array jobs (SubmitJob array expansion plus the container runtime that drives a child to RUNNING/SUCCEEDED) and the awslogs delivery that writes a child's output to CloudWatch Logs. Sibling open issues record the same engine gap from other faces — 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md, 20261130T192916Z-batch-logs-a-sequential-array-job-s-failure.md, 20261202T015042Z-batch-logs-a-sequential-array-job-s-failing.md, 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md — none of them carries this check's replay key, so the ascending-index/one-at-a-time face is filed here.
Traces: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order.

## Evidence
Expected: three array children each log `BEGIN=<index>`/`END=<index>` to the job's awslogs group, with child i's BEGIN strictly after child i-1's END, and the array job settling terminal.
Actual: "Error: Check timed out after 60.0s" — the emulator produced no child execution and no log events, so the scenario never reached any assertion about ordering.

## Steps to Reproduce
1. Create a CloudWatch Logs log group and an ECS/Batch execution role; create a Fargate compute environment with maxVcpus=4 and a job queue attached to it.
2. RegisterJobDefinition with command `sh -c 'echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep 15; echo END=$AWS_BATCH_JOB_ARRAY_INDEX'`, 0.25 vCPU, awslogs driver pointed at the log group.
3. SubmitJob with arrayProperties.size=3 and a SEQUENTIAL array dependency on itself.
4. Poll DescribeJobs for the children and FilterLogEvents on the log group: no child ever runs, no BEGIN/END line is ever delivered, and the array job never reaches a terminal state.
