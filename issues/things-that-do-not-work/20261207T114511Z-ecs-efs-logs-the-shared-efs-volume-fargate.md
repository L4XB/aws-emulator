Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied
Issue-Key: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied|_poll_until#5|Timeout|return last
Issue-Commit: 2dbbb32f7193fef6329ce9dbe7a4059b417f212d

# ecs__efs__logs: the shared-EFS-volume Fargate scenario reaches no verdict — the mounting tasks never run or log, so neither the cross-task read of written bytes nor the readOnly-mount write refusal is ever observable

> _Note: this issue was identified against the code base at commit `2dbbb32f7193fef6329ce9dbe7a4059b417f212d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: Fargate tasks that mount an EFS access point never execute to completion, so the EFS task-storage contract is never exercised and the check is killed by the runner cap.
AWS: a task definition with an `efsVolumeConfiguration` (file system id + accessPointId, transit encryption, IAM authorization) mounted into the container runs on Fargate, the container's writes land on the shared file system, and a LATER task using the same volume reads exactly the bytes an already-stopped task wrote (`A-SIZE=<len(marker)+1>`, mode `-rw...`, then `B-SAW=<marker>`). A third task whose mountPoint sets `readOnly: true` is refused the write by the kernel with `Read-only file system` while still reading the file, and leaves no trace on it. Each task exits 0 (except the deliberately denied write) and its stdout reaches the configured awslogs log group. Recorded behavior only for the exact log stream naming.
Emulator: the scenario never progresses — the check is killed with "Check timed out after 60.0s" before any task's log lines are available, so no exitCode, no shared-read and no read-only refusal is ever produced.
Why: a client that mounts EFS into a Fargate task gets a task that never does the work: nothing is written to or read from the file system, `readOnly` mounts are not enforced, and the task's output never reaches CloudWatch Logs — EFS-backed workloads cannot be modelled against the emulator at all.
Fix: the ECS RunTask execution path for tasks with EFS volumes (volume attach/mount and container run to a terminal exitCode) together with the awslogs log delivery for those tasks; the readOnly mountPoint flag must be enforced on the mount.
Traces: ecs__efs__logs.ecs-efs-volume-shared-across-two-fargate-tasks-and-readonly-mount-write-denied.

## Evidence
Expected: task A exits 0 with `A-SIZE=<marker length + 1>` and `A-MODE=-rw...`; task B, started after A stopped, logs `B-SAW=<marker>`; task C with `readOnly: true` fails its write with `Read-only file system` yet still reads the payload.
Actual: "Error: Check timed out after 60.0s" — no task reached a terminal state with log output, so none of those assertions was ever reachable.

## Steps to Reproduce
1. Create an ECS cluster, a CloudWatch Logs log group, an EFS file system with a mount target in the Fargate subnet and an access point; create task and execution roles (task role allowing elasticfilesystem:ClientMount/ClientWrite on the file system, conditioned on the access point ARN).
2. RegisterTaskDefinition twice with an `efsVolumeConfiguration` for that file system/access point mounted at /mnt/shared — once with `readOnly: false`, once with `readOnly: true` — using the awslogs driver.
3. RunTask (awsvpc, Fargate) A writing a marker to /mnt/shared/payload; wait for it to stop; RunTask B with the read-write definition reading it; RunTask C with the readOnly definition attempting a write.
4. Poll DescribeTasks and FilterLogEvents: no task produces an exitCode or any log event, so the shared read and the `Read-only file system` refusal never appear.
