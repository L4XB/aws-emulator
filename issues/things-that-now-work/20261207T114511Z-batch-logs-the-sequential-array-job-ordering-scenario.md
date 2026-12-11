Issue-Resolution: PARTIAL
Issue-Resolution-Note: Every FACT this check grades is served and pinned by tests, and the
 wall clock a SEQUENTIAL array of three children spends has been halved: a wait a container's
 program names is spent on this emulator's own compressed clock again rather than in the
 request's own seconds (the Amazon ECS crate's `state::wait_ceiling` floor stood at six work
 spans, 18 s, so every wait named between 7 s and 18 s — the band this scenario's `sleep 15`
 sits in — was handed back in full by the clamp; it is now the window a watching client
 actually samples a hold over, two spans). The chain of three children went from 54 s to 27 s,
 and `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/chained_named_waits_reach_their_verdicts.rs`
 plus `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/zz_timing_probe.rs`
 pin the reading and its per-child consequence.
 The replay key above still times out and that half is OPEN, for the reason
 20261130T122116Z-batch-logs-a-sequential-array-job-s-index.md recorded: of the 60 s per-check
 budget, about 48 s is polling fixed regardless of this emulator (compute environment VALID on
 a 5 s grid, job queue VALID on a 3 s grid, a 10 s grid on the array's terminal status and a
 log-group convergence gate of three identical reads 10 s apart, spent after everything is
 already final), so the chain would have to settle in under ~10 s — about 3 s per child.
 Measured here, a child costs about 2.5 s of placement (the dependency release, the placement
 and Amazon ECS's own task ladder) plus its container's run, and the run cannot go below Amazon
 ECS's container work span, so three children cannot settle in under ~18 s whatever the wait is
 compressed to: replaying this check with the named wait compressed to nothing still timed out
 at 60 s, and so did a run with the work span cut to a third. Reaching ~3 s per child means
 cutting this project's transient spans below the 2-5 s band it holds everywhere, which would
 make a running job unobservable to a client polling at AWS's own cadence and regress
 20261127T172359Z-batch-logs-a-container-job-s-running-window.md. That trade is not this
 issue's to make.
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
