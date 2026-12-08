Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied
Issue-Key: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied|_poll_until#5|Timeout|return last
Issue-Commit: a101658d7f27c166b8c57edbb2772f897681d40f

# ecs__efs__logs: the shared-EFS-volume Fargate scenario reaches no verdict — the task/log/EFS state polls never converge inside the check budget (1 cause)

> _Note: this issue was identified against the code base at commit `a101658d7f27c166b8c57edbb2772f897681d40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a Fargate task that mounts an EFS access point never reaches an observable, settled state, so the whole cross-task shared-volume scenario is cut off at its 60 s budget with no assertion ever evaluated. Failing check: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied.

AWS: Smithy (com-amazonaws-ecs-amazonec2containerservicev20141113): RunTask takes taskDefinition (required), launchType=FARGATE, networkConfiguration (awsvpc) and overrides.containerOverrides[].command/environment, and returns tasks[] (plus failures[], which must be empty for an accepted launch); DescribeTasks (readonly) returns Task with lastStatus, stopCode, stoppedReason, startedAt/stoppedAt, containers[].exitCode and attachments[].details entries including networkInterfaceId. For the surrounding resources: EFS CreateFileSystem/CreateMountTarget/CreateAccessPoint each reach LifeCycleState "available", DescribeFileSystems reports SizeInBytes.Value (metered asynchronously), and the awslogs log driver delivers the container's stdout to the configured log group under the stream <awslogs-stream-prefix>/<container-name>/<task-id>, readable with GetLogEvents. Recorded behavior: against AWS the whole sequence completes — task A writes a marker file to the access-point mount and exits 0; a later task B, started only after A reached STOPPED, reads A's exact bytes and appends; task C, whose mountPoint sets readOnly:true, still reads the current content but has its append refused by the kernel with "Read-only file system" (EROFS) and never prints C-WROTE; task D confirms C's write left no trace; and each task gets its own awsvpc ENI (distinct networkInterfaceId). Every intermediate poll in the recording converges in seconds-to-minutes, well inside the check's own per-step deadlines (900 s per task, 420 s for log delivery, 600 s for mount-target/metering).

Emulator: the check produces no verdict at all — it is killed with "Check timed out after 60.0s" before any of the behavioral assertions above runs. Because the harness kills the check rather than the individual call, the exact stalling poll is not reported; the loops that can block are (a) DescribeTasks polled until lastStatus == "STOPPED" after RunTask, (b) GetLogEvents polled until the container's sentinel line (A-DONE/B-DONE/C-DONE/D-DONE) is delivered to <group>/efs/app/<task-id>, and (c) the EFS DescribeFileSystems/DescribeMountTargets/DescribeAccessPoints polls for LifeCycleState "available" and SizeInBytes.Value > 0. Hypothesis: the same two gaps already recorded separately for each half are what stalls this check — an ECS task whose container never executes and whose awslogs stream never receives events, and an EFS mount target with no NFS data plane, so no bytes are ever written or metered. Related OPEN issues describe those halves but do not cover this check (the suite report left it unowned): 20261111T030649Z-ecs-logs-6-net-new-causes-execution-role.md and 20261104T062603Z-ecs-logs-the-awslogs-driver-never-delivers-awsvpc.md (ECS container execution / awslogs delivery), 20261207T224736Z-efs-a-mount-target-has-no-nfsv4-1.md (EFS NFSv4.1 data plane).

Why: a client that shares one EFS volume across Fargate tasks gets nothing it can rely on. It cannot observe a task settling (DescribeTasks never reports STOPPED with an exitCode), cannot read the task's output through CloudWatch Logs, cannot see data written by one task from another, and gets no signal at all for the security-relevant negative control — a write through a readOnly:true mountPoint must be refused with EROFS "Read-only file system" and must leave the file unchanged. An over-permissive runtime that accepted that write would be indistinguishable from this stall, so the refusal is unverifiable too. Any CI or orchestration code that waits on these states hangs instead of failing or succeeding.

Fix: the ECS task-lifecycle state machine behind RunTask/DescribeTasks (a launched Fargate task must advance to RUNNING and then to STOPPED with stopCode/stoppedReason/containers[].exitCode populated, and must not stall), the container-execution path that runs overrides.containerOverrides[].command with an efsVolumeConfiguration mount honouring mountPoints[].readOnly, the awslogs log-driver delivery path into CloudWatch Logs (stream <prefix>/<container>/<task-id> plus its events), and the EFS mount/metering state that backs DescribeFileSystems.SizeInBytes. Each of those states must settle promptly so a poll converges rather than running to its deadline.

Traces: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied (mismatch, "Check timed out after 60.0s").

## Evidence
Suite report, ### ecs__efs__logs:
  [mismatch] ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied
  Error: Check timed out after 60.0s
Service pass rate: ecs__efs__logs 0/1 (0%), 1 failed.

Expected (recorded AWS behavior, from the check body):
  - RunTask(launchType=FARGATE, awsvpc, overrides.command=[...]) returns tasks[0].taskArn with no failures; DescribeTasks reaches lastStatus="STOPPED" with stopCode != "TaskFailedToStart" and containers[0].exitCode == 0.
  - GetLogEvents on <log-group>/efs/app/<task-id> yields the container's lines, including "A-SIZE=<len(marker)+1>", "A-MODE=-rw...", "B-SAW=<marker>", "C-READ=<marker>|B-APPEND|", "C-DENIED-ERR=... Read-only file system ...", "D-CONTENT=<marker>|B-APPEND|".
  - A.stoppedAt < B.startedAt, and A and B carry distinct attachments[].details networkInterfaceId values.
  - DescribeFileSystems(FileSystemId=fs-...).SizeInBytes.Value > 0; DescribeAccessPoints(FileSystemId) lists exactly the one access point created.

Actual (emulator): none of the above was ever evaluated — the check was killed at the 60 s cap while polling one of DescribeTasks-to-STOPPED, GetLogEvents-for-sentinel, or the EFS available/SizeInBytes polls. No status, error code or message diverged; the divergence is that no state ever settles.

## Steps to Reproduce
1. Boot the emulator and point botocore at it (ecs, efs, logs, iam, sts, ec2).
2. Create an ECS cluster, a CloudWatch Logs log group, an encrypted EFS file system, a mount target in the task subnet, and an access point rooted at /data with PosixUser 1000:1000; wait for each to report LifeCycleState "available".
3. RegisterTaskDefinition: networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, memory=512, volumes[0].efsVolumeConfiguration={fileSystemId, transitEncryption: ENABLED, authorizationConfig: {accessPointId, iam: ENABLED}}, one busybox container with mountPoints[0]={sourceVolume: shared, containerPath: /mnt/shared, readOnly: false} and logConfiguration logDriver=awslogs (awslogs-group=<group>, awslogs-stream-prefix=efs). Register a second, identical definition with readOnly: true.
4. RunTask(cluster, taskDefinition=<rw>, launchType=FARGATE, count=1, networkConfiguration={awsvpcConfiguration:{subnets:[s], securityGroups:[sg], assignPublicIp: ENABLED}}, overrides.containerOverrides[0].command=["sh","-c","echo $MARKER > /mnt/shared/payload; echo A-DONE"]).
5. Poll DescribeTasks for that task until lastStatus == "STOPPED" and then GetLogEvents on <group>/efs/app/<task-id> until a line containing "A-DONE" is delivered.
6. Observe that neither poll converges: the task never settles to STOPPED with an exitCode and/or no log events are ever delivered, so the run-and-wait loop runs until the harness kills the check at 60 s. Repeating with the readOnly:true definition never produces the EROFS "Read-only file system" refusal either.
